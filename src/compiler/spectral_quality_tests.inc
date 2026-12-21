#include <cassert>
#include <cstdio>
#include <new>
#include <cstdlib>
static unsigned allocations = 0;
void* operator new(std::size_t n) {
    ++allocations;
    if (auto p = std::malloc(n ? n : 1)) return p;
    throw std::bad_alloc{};
}
void operator delete(void* p) noexcept { std::free(p); }
void* operator new[](std::size_t n) { return ::operator new(n); }
void operator delete[](void* p) noexcept { ::operator delete(p); }

// The impulse and sine oracles are independent of the window or FIR code.
template<class K>
void check(int hz) {
    K k;
    k.prepare(hz);
    const unsigned before = allocations;
    const int d = K::latencyAt(hz);
    assert(d==512*(hz/48000)+72);
    constexpr int length=22000;
    float left[length], right[length], reference[length];
    for(float rate : {1.f,2.f,4.f}) for(float size : {256.f,1024.f}) for(float density : {4.f,8.f,16.f}){
        k.reset();
        std::fill_n(left,length,0.f);
        left[0]=1.f;
        const float params[] = {rate,size,density,1024};
        k.process(left,nullptr,2*d,params);
        const int peak=int(std::max_element(left,left+2*d)-left);
        if(peak!=d)std::fprintf(stderr,"d=%d peak=%d value %f wanted %f rate=%g size=%g density=%g\n",d,peak,left[peak],left[d],rate,size,density);
        assert(peak==d);
        if(rate==1) assert(std::abs(left[d]-1.f)<2e-6f);
        assert(k.faults==0);
    }
    for(int block:{1,31,128,1027}){
        k.reset();
        for(int i=0;i<length;++i) {
            left[i] = float(std::sin(i*0.093));
            right[i] = 0.25f;
        }
        for(int at=0;at<length;) {
            const int edit=at/379;
            float values[]={float(1<<(edit%3)),edit%2?1024.f:256.f,float(4<<((edit/2)%3)),1024};
            const int count=std::min({block,length-at,(edit+1)*379-at});
            k.process(left+at,right+at,count,values);
            at+=count;
        }
        for(int i=d+100;i<length;++i) {
            assert(std::abs(left[i]-std::sin((i-d)*0.093))<0.0001);
            assert(std::abs(right[i]-0.25f)<0.00002f);
        }
        if(block==1)std::memcpy(reference,left,sizeof(left));
        else assert(std::memcmp(reference,left,sizeof(left))==0);
        assert(k.faults==0);
    }
    assert(allocations==before);
}
int main() {
    static_assert(uniform::Kernel::latencySamples==512+72);
    static_assert(mixed::Kernel::latencySamples==512+72);
    for (int hz : {48000,96000,192000}) {
        check<uniform::Kernel>(hz);
        check<mixed::Kernel>(hz);
    }
    float settings[]={1,256,4,1024};
    uniform::Kernel::applyOffline(settings);
    assert(settings[0]==4 && settings[1]==1024 && settings[2]==16 && settings[3]==1024);
    onlyfft::Kernel simple;
    simple.prepare(44100);
    float mono[8192]{1};
    simple.process(mono,nullptr,8192,nullptr);
    assert(std::abs(mono[512]-1.f)<2e-6f);
    clocked::Kernel k;
    k.prepare(48000);
    for(float rate:{1.f,2.f,4.f})for(float size:{256.f,1024.f})for(float density:{4.f,8.f,16.f}){
        const float params[]={rate,size,density,256};
        k.reset();
        std::fill_n(mono,8192,1.f);
        k.process(mono,nullptr,8192,params);
        const float expected = 48.f/size + size/(density*4800.f);
        assert(std::abs(mono[6000]-expected)<1.e-5f);
    }
}
