#pragma once
#include <juce_audio_formats/juce_audio_formats.h>
#include <juce_events/juce_events.h>
#include "SampleStream.hpp"

namespace mud::host {
// One immutable stereo sample per processor. Only the publisher owns clips.
// The audio thread borrows the same clip for every MIDI span in a block.
class SampleSlot final {
    using String = juce::String;
public:
    struct Preview {
        static constexpr size_t bins=2048;
        std::array<float,bins> high{}, low{}, rms{};
        double duration=0;
        Preview()=default;
        Preview(const float* l,const float* r,int n,double rate) : duration(1000.*n/rate) {
            for (size_t j=0;j<bins;++j) {
                const auto begin=j*n/bins, end=std::max(begin+1,(j+1)*n/bins);
                double energy=0;
                for (size_t i=begin;i<end;++i) {
                    high[j]=std::max({high[j],l[i],r[i]});
                    low[j]=std::min({low[j],l[i],r[i]});
                    energy+=double(l[i])*l[i]+double(r[i])*r[i];
                }
                rms[j]=float(std::sqrt(energy/(2*(end-begin))));
            }
        }
    };
private:
    static std::shared_ptr<const Preview> factory() {
#ifdef MUD_FACTORY_SAMPLE
        static const auto view=std::make_shared<const Preview>(factoryLeft,factoryRight,factoryFrames,factoryRate);
#else
        static const auto view=std::make_shared<const Preview>();
#endif
        return view;
    }
    struct Clip {
        std::shared_ptr<const Preview> preview;
        juce::AudioBuffer<float> pcm;
        double rate{};
        std::unique_ptr<SampleStream> stream;
    };
    std::unique_ptr<Clip> owned;
    std::atomic<const Clip*> active{};
    std::atomic<unsigned> readers{};
    static constexpr unsigned waiting = 1u << 31;
    SampleSignal drained;
    juce::WaitableEvent restored{true};
    std::atomic<bool> restoring{};
    static_assert(decltype(active)::is_always_lock_free && decltype(readers)::is_always_lock_free);
    mutable juce::CriticalSection lock;
    String path, label;
    unsigned revision{};
    juce::ThreadPool pool{1};
    static std::unique_ptr<Clip> decode(const String& file) {
        if (!juce::File::isAbsolutePath(file)) return {};
        const juce::File f(file);
        if (!f.hasFileExtension("wav;aif;aiff") || !f.existsAsFile()) return {};
        juce::AudioFormatManager formats;
        formats.registerFormat(new juce::WavAudioFormat(), true);
        formats.registerFormat(new juce::AiffAudioFormat(), false);
        std::unique_ptr<juce::AudioFormatReader> reader(formats.createReaderFor(f));
        if (!reader || reader->numChannels < 1 || reader->numChannels > 2 ||
            !(reader->sampleRate >= 8000 && reader->sampleRate <= 192000) ||
            reader->lengthInSamples <= 0 || reader->lengthInSamples > 2147483647) return {};
        auto clip = std::make_unique<Clip>();
        clip->rate = reader->sampleRate;
        if (reader->lengthInSamples>24000000) {
            // Sample the waveform for navigation without loading the whole
            // source. All reads happen before publication on the loader.
            auto preview=std::make_shared<Preview>();
            preview->duration=1000.*reader->lengthInSamples/clip->rate;
            juce::AudioBuffer<float> chunk(2,256);
            for (int j=0;j<int(Preview::bins);++j) {
                const auto pos=j*reader->lengthInSamples/juce::int64(Preview::bins);
                if (!reader->read(&chunk,0,256,pos,true,true)) return {};
                const auto range=chunk.findMinMax(0,0,256);
                preview->high[j]=range.getEnd();
                preview->low[j]=range.getStart();
                preview->rms[j]=chunk.getRMSLevel(0,0,256);
            }
            clip->preview=std::move(preview);
            clip->stream=std::make_unique<SampleStream>(std::move(reader));
            if (!clip->stream->start()) return {};
            return clip;
        }
        auto& pcm = clip->pcm;
        pcm.setSize(2, int(reader->lengthInSamples));
        if (!reader->read(&pcm, 0, pcm.getNumSamples(), 0, true, true)) return {};
        if (reader->numChannels == 1) pcm.copyFrom(1,0,pcm,0,0,pcm.getNumSamples());
        for (int c=0; c<2; ++c) {
            const auto* samples=pcm.getReadPointer(c);
            if (!std::all_of(samples, samples+pcm.getNumSamples(), [](float v){return std::isfinite(v);})) return {};
        }
        clip->preview=std::make_shared<const Preview>(pcm.getReadPointer(0),pcm.getReadPointer(1),pcm.getNumSamples(),clip->rate);
        return clip;
    }
    void load(const String& file, unsigned id, bool restore) {
        { const juce::ScopedLock l(lock); if (id != revision) return; }
        std::unique_ptr<Clip> next;
        try { if (file.isNotEmpty()) next = decode(file); }
        catch (const std::exception&) {}
        std::unique_ptr<Clip> previous;
        {
            const juce::ScopedLock l(lock);
            if (id != revision) return;
            const auto name = file.fromLastOccurrenceOf(juce::File::getSeparatorString(),false,false);
            if (!next && file.isNotEmpty() && !restore && !restoring.load()) {
                label = "Load failed" + (path.isEmpty() ? String{} : " - keeping " + juce::File(path).getFileName());
                return;
            }
            path = file;
            label = next || file.isEmpty() ? name : "Missing: " + name;
            previous = std::move(owned);
            owned = std::move(next);
            active.store(owned.get());
            ++published;
            if (restoring.exchange(false)) restored.signal();
        }
        // The single loader owns the retired clip until the last reader
        // leaves. Never join a decoder on the audio thread or under lock.
        if (!previous) return;
        auto count = readers.load();
        while (count) {
            if (readers.compare_exchange_weak(count, count | waiting)) {
                drained.wait();
                break;
            }
        }
    }
    std::atomic<unsigned> published{1};
public:
    bool snapshot(unsigned& received, std::shared_ptr<const Preview>& out) const {
        if (received==published.load(std::memory_order_acquire)) return false;
        const juce::ScopedLock l(lock);
        if (received==published) return false;
        out=owned ? owned->preview : factory();
        received=published;
        return true;
    }
    ~SampleSlot() { pool.removeAllJobs(true,-1); }
    String description() const { const juce::ScopedLock l(lock); return label; }
    String reference() const { const juce::ScopedLock l(lock); return path; }
    void open(const String& file, std::function<void()> ready) {
        unsigned id;
        { const juce::ScopedLock l(lock); id=++revision; label="Loading..."; }
        pool.addJob([this,file,id,ready] {
            load(file,id,false);
            juce::MessageManager::callAsync(ready);
        });
    }
    void restore(const String& file) {
        unsigned id;
        {
            const juce::ScopedLock l(lock);
            id=++revision;
            path=file;
            label=file.isEmpty() ? String{} : "Loading...";
            restored.reset();
            restoring.store(true);
            active.store(nullptr);
        }
        pool.addJob([this,file,id] { load(file,id,true); });
    }
    struct Block {
        SampleSlot& owner;
        Block(SampleSlot& slot,Kernel& kernel,bool offline) noexcept : owner(slot) {
            // A bounce must include the recalled media from frame zero.
            // A live block sees silence until the loader publishes the clip.
            if (offline && owner.restoring.load()) owner.restored.wait();
            ++owner.readers;
            if (const auto* clip=owner.active.load()) {
                if (auto* stream=clip->stream.get()) {
                    stream->offline=offline;
                    Kernel::SampleStream source{stream,SampleStream::acquire,SampleStream::release};
                    if (!offline) {
                        source.base[0]=stream->lowBand(0);
                        source.base[1]=stream->lowBand(1);
                        source.stride=stream->decimation();
                    }
                    kernel.setStream(source,stream->frames,clip->rate);
                    return;
                }
                const auto& data=clip->pcm;
                kernel.setSample(data.getReadPointer(0),data.getReadPointer(1),data.getNumSamples(),clip->rate);
            } else kernel.setSample(nullptr,nullptr,0,0);
        }
        Block(const Block&) = delete;
        ~Block() {
            if (owner.readers.fetch_sub(1) == (waiting | 1u) && (owner.readers.fetch_and(~waiting) & waiting))
                owner.drained.post();
        }
    };
};
}
