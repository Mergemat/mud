#pragma once
#include <atomic>
#include <cerrno>
#include <thread>
#if JUCE_MAC
 #include <dispatch/dispatch.h>
#elif JUCE_WINDOWS
 #include <juce_core/native/juce_BasicNativeHeaders.h>
#else
 #include <semaphore.h>
#endif

namespace mud::host {
// The live reader only posts. WaitableEvent::signal takes a mutex, so
// use an OS semaphore on paths that can wake a worker from processBlock.
class SampleSignal {
public:
    SampleSignal(const SampleSignal&) = delete;
    SampleSignal& operator=(const SampleSignal&) = delete;
   #if JUCE_MAC
    SampleSignal() : handle(dispatch_semaphore_create(0)) {
        if (!handle) throw std::bad_alloc();
    }
    ~SampleSignal() {
       #if !OS_OBJECT_USE_OBJC || !__has_feature(objc_arc)
        if (handle) dispatch_release(handle);
       #endif
    }
    void post() noexcept { dispatch_semaphore_signal(handle); }
    void wait() { dispatch_semaphore_wait(handle, DISPATCH_TIME_FOREVER); }
private:
    dispatch_semaphore_t handle;
   #elif JUCE_WINDOWS
    SampleSignal() : handle(CreateSemaphoreW(nullptr,0,LONG_MAX,nullptr)) {
        if (!handle) throw std::bad_alloc();
    }
    ~SampleSignal() { CloseHandle(handle); }
    void post() noexcept { ReleaseSemaphore(handle,1,nullptr); }
    void wait() { WaitForSingleObject(handle,INFINITE); }
private:
    HANDLE handle;
   #else
    SampleSignal() { if (sem_init(&handle,0,0)) throw std::bad_alloc(); }
    ~SampleSignal() { sem_destroy(&handle); }
    void post() noexcept { sem_post(&handle); }
    void wait() { while (sem_wait(&handle) && errno == EINTR) {} }
private:
    sem_t handle;
   #endif
};

// One decoder on a background thread, one audio reader. Every page includes
// both sinc wings. Readers lease a page through the end of interpolation.
class SampleStream {
    static constexpr int size=32768, wing=192, slots=16, capacity=64;
    static constexpr int empty=-1, reading=-2, writing=-3, pending=-4, failed=-5;
    struct Page {
        juce::AudioBuffer<float> pcm{2,size+2*wing};
        std::atomic<int> tag{empty};
        std::atomic<unsigned> used{};
    } pages[slots];
    std::unique_ptr<juce::AudioFormatReader> decoder;
    std::atomic<bool> stopping{false};
    std::thread worker;
    SampleSignal work;
    juce::WaitableEvent decoded;
    // Source page -> slot, or a loading state. Arbitrary grain heads can
    // coexist even if their positions differ by an exact cache length.
    std::unique_ptr<std::atomic<int>[]> location;
    int requests[capacity]{};
    std::atomic<unsigned> put{},take{},clock{};
    int leased=empty,position=empty;
    static_assert(std::atomic<int>::is_always_lock_free && std::atomic<unsigned>::is_always_lock_free);

    // Keep a time-aligned, low-band copy resident for arbitrary cold seeks.
    // Decimate by powers of two on the loader. Each half-band stage uses
    // symmetric samples and drops its group delay. The extra source on either
    // side covers the entire cascade, including the joins between chunks.
    juce::AudioBuffer<float> base;
    int stride=2;
    bool prepareBase() {
        constexpr int budget=16*1024*1024; // 64 MiB of PCM per stream
        const int channels=int(decoder->numChannels);
        while (1+(frames-1)/stride>budget/channels) stride*=2;
        base.setSize(channels,1+(frames-1)/stride);
        constexpr int radius=16;
        double taps[radius/2]{}, total=.5;
        for (int j=1;j<radius;j+=2) {
            const double x=juce::MathConstants<double>::pi*j;
            const double w=.42+.5*std::cos(x/radius)+.08*std::cos(2*x/radius);
            taps[j/2]=std::sin(x*.5)*w/x;
            total+=2*taps[j/2];
        }
        const int margin=radius*stride, span=size+2*margin;
        juce::AudioBuffer<float> block(channels,span);
        std::vector<float> temp(span/2);
        for (juce::int64 offset=0;offset<frames;offset+=size) {
            const int count=std::min(size,frames-int(offset));
            block.clear();
            const int pad=offset==0 ? margin : 0;
            const int start=std::max(0,int(offset)-margin);
            if (!decoder->read(&block,pad,std::min(frames-start,span-pad),start,true,true)) return false;
            for (int c=0;c<channels;++c) {
                float* src=block.getWritePointer(c);
                float* dst=temp.data();
                for (int scale=1;scale<stride;scale*=2) {
                    // Only the interior survives the next stage.
                    for (int i=radius;i<span/scale-radius;i+=2) {
                        double sum=.5*src[i];
                        for (int j=1;j<radius;j+=2) sum+=taps[j/2]*(src[i-j]+src[i+j]);
                        dst[i/2]=float(sum/total);
                    }
                    std::swap(src,dst);
                }
                base.copyFrom(c,int(offset/stride),src+radius,1+(count-1)/stride);
            }
        }
        return true;
    }
    bool fill(int index) {
        int slot=0;
        for (;;) {
            unsigned oldest=0;
            for (int i=0;i<slots;++i) {
                const int tag=pages[i].tag.load();
                if (tag==reading) continue;
                if (tag==empty) { slot=i; break; }
                const auto age=clock.load()-pages[i].used.load();
                if (age>=oldest) { oldest=age; slot=i; }
            }
            auto& tag=pages[slot].tag;
            int old=tag.load();
            if (old==reading || !tag.compare_exchange_strong(old,writing)) continue;
            if (old>=0) location[old].store(empty);
            break;
        }
        auto& page=pages[slot];
        const int first=std::max(0,index*size-wing);
        const int n=std::min(frames-first,size+wing+(index ? wing : 0));
        bool ok=false;
        try { ok=decoder->read(&page.pcm,0,n,first,true,true); }
        catch (...) { ok=false; }
        if (ok && decoder->numChannels==1) page.pcm.copyFrom(1,0,page.pcm,0,0,n);
        page.used.store(clock.load());
        page.tag.store(ok ? index : empty);
        location[index].store(ok ? slot : failed);
        return ok;
    }
    void run() {
        for (;;) {
            work.wait();
            if (stopping.load()) return;
            const auto head=take.load();
            const int index=requests[head%capacity];
            take.store(head+1);
            fill(index);
            decoded.signal();
        }
    }
    void request(int index) noexcept {
        if (index<0 || index>(frames-1)/size || location[index].load()!=empty) return;
        const auto tail=put.load();
        if (tail-take.load()>=capacity) return;
        location[index].store(pending);
        requests[tail%capacity]=index;
        put.store(tail+1);
        work.post();
    }
public:
    const int frames;
    bool offline=false;
    explicit SampleStream(std::unique_ptr<juce::AudioFormatReader> reader)
        : decoder(std::move(reader)), frames(int(decoder->lengthInSamples)) {
        const int count=1+(frames-1)/size;
        location=std::make_unique<std::atomic<int>[]>(count);
        for (int i=0;i<count;++i) location[i].store(empty);
    }
    const float* lowBand(int channel) const noexcept {
        return base.getReadPointer(base.getNumChannels()==1 ? 0 : channel);
    }
    int decimation() const noexcept { return stride; }
    bool start() {
        if (!prepareBase()) return false;
        for (int i=0;i<4 && i*size<frames;++i) if (!fill(i)) return false;
        worker=std::thread([this]{run();});
        return true;
    }
    ~SampleStream() {
        stopping.store(true);
        if (worker.joinable()) { work.post(); worker.join(); }
    }
    static const float* acquire(void* ptr,int c,int centre,int& begin,int& length) noexcept {
        auto& s=*static_cast<SampleStream*>(ptr);
        const int index=centre/size;
        for (;;) {
            int expected=index;
            const int slot=s.location[index].load();
            if (slot>=0 && s.pages[slot].tag.compare_exchange_strong(expected,reading)) {
                s.leased=slot;
                s.position=index;
                break;
            }
            if (slot==failed) return nullptr;
            s.request(index);
            // Never wait in a live callback, even on an uncached random seek.
            if (!s.offline || !s.decoded.wait(1000)) return nullptr;
        }
        auto& page=s.pages[s.leased];
        page.used.store(++s.clock);
        begin=std::max(0,index*size-wing);
        length=std::min(s.frames-begin,size+wing+(index ? wing : 0));
        if (centre%size<size/3) s.request(index-1);
        if (centre%size>size/2) s.request(index+1);
        return page.pcm.getReadPointer(c);
    }
    static void release(void* ptr) noexcept {
        auto& s=*static_cast<SampleStream*>(ptr);
        s.pages[s.leased].tag.store(s.position);
    }
};
}
