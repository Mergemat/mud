// Exercise the optional sample reader without a plugin or an audio device.
#include <juce_audio_formats/juce_audio_formats.h>
#include <array>
namespace mud::host {
struct Kernel {
    struct SampleStream {
        void* data;
        const float* (*acquire)(void*,int,int,int&,int&);
        void (*release)(void*);
        const float* base[2]{};
        int stride{};
    };
    int size = -1;
    const float* left = nullptr;
    void setStream(SampleStream,int frames,double) { size = frames; }
    void setSample(const float* data,const float*,int frames,double) { left = data; size = frames; }
};
}
#include "SampleSlot.hpp"

struct Reader final : juce::AudioFormatReader {
    Reader() : AudioFormatReader(nullptr, "test") {
        numChannels = 1;
        usesFloatingPointData = true;
        sampleRate = 48000;
        lengthInSamples = 24 * 32768;
    }
    bool readSamples(int* const* dest, int channels, int offset, juce::int64, int count) override {
        for (int i = 0; i < channels; ++i)
            if (dest[i]) std::fill_n(dest[i] + offset, count, 0);
        return true;
    }
};

int main() {
    using namespace mud::host;
    auto stream = std::make_unique<SampleStream>(std::make_unique<Reader>());
    if (!stream->start()) return 1;
    int begin = 0, length = 0;
    // A cold live seek enqueues work and returns immediately. Offline
    // reads wait for the requested page, including after eviction.
    if (SampleStream::acquire(stream.get(),0,20*32768,begin,length)) return 2;
    stream->offline = true;
    for (int i=0; i<100; ++i) {
        const int centre = ((20+i*7)%24)*32768;
        if (!SampleStream::acquire(stream.get(),1,centre,begin,length)
            || centre < begin || centre >= begin+length) return 3;
        SampleStream::release(stream.get());
    }

    SampleSlot slot;
    Kernel kernel;
    for (int i=0; i<32; ++i) slot.restore("missing.wav");
    slot.restore({});
    {
        SampleSlot::Block empty(slot,kernel,true);
        if (kernel.size != 0 || slot.reference().isNotEmpty()) return 4;
    }

    // A single silent PCM frame exercises real clip ownership and retirement.
    const unsigned char wav[] = {
        'R','I','F','F',38,0,0,0,'W','A','V','E','f','m','t',' ',16,0,0,0,
        1,0,1,0,128,187,0,0,0,119,1,0,2,0,16,0,'d','a','t','a',2,0,0,0,0,0
    };
    juce::TemporaryFile file(".wav");
    if (!file.getFile().replaceWithData(wav,sizeof(wav))) return 5;
    for (int i=0; i<32; ++i) {
        slot.restore(file.getFile().getFullPathName());
        SampleSlot::Block held(slot,kernel,true);
        if (kernel.size != 1 || !kernel.left) return 6;
        slot.restore({});
        Kernel next;
        SampleSlot::Block cleared(slot,next,true);
        if (next.size || kernel.left[0] != 0.0f) return 7;
    }
    return 0;
}
