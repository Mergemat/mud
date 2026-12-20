public:
#ifdef MUD_SAMPLE_INPUT
    // The caller retains immutable channel memory for the duration of process().
    void setSample(const float* l, const float* r, int frames, double hz) noexcept {
#ifdef MUD_FACTORY_SAMPLE
        if (!l) { l=factoryLeft; r=factoryRight; frames=factoryFrames; hz=factoryRate; }
#endif
        sampleData[0]=l;
        sampleData[1]=r ? r : l;
        sampleFrames=l && hz>0 && std::isfinite(hz) ? std::max(0,frames) : 0;
        samplesPerMs=sampleFrames ? hz*.001 : 1.;
        sampleDurationMs=float(sampleFrames/samplesPerMs);
    }
private:
#ifdef MUD_FACTORY_SAMPLE
    const float* sampleData[2] {factoryLeft,factoryRight};
    int sampleFrames=factoryFrames;
    double samplesPerMs=factoryRate*.001;
    float sampleDurationMs=float(factoryFrames/(factoryRate*.001));
#else
    const float* sampleData[2] {};
    int sampleFrames=0;
    double samplesPerMs=1.;
    float sampleDurationMs=0;
#endif
    float sampleAt(int channel, float ms) noexcept {
        const double frame=ms*samplesPerMs;
        if (!(frame>=0 && frame<sampleFrames)) return 0;
        const auto i=int(frame);
        const float* in=sampleData[channel];
        return clean(in[i]+float(frame-i)*(in[std::min(i+1,sampleFrames-1)]-in[i]));
    }
public:
#endif
#ifdef MUD_AUX_INPUT
    const float* side[2] {};
    void advanceSidechain(int frames) noexcept {
        for (auto& ptr : side) if (ptr) ptr += frames;
    }
    void setSidechain(const float* l, const float* r) noexcept {
        side[0] = l;
        side[1] = r ? r : l;
    }
    float aux(int c, int frame) noexcept {
        return side[c] ? clean(side[c][frame]) : 0.f;
    }
#endif
#ifdef MUD_MIDI_INPUT
    float midi[256] {};
    void setMidi(int index, float value) noexcept {
        if (index < 0 || index >= 256 || !std::isfinite(value)) return;
#ifdef MUD_VOICE_COUNT
        notes.update(index,std::clamp(value,0.f,1.f),midi);
#endif
        // MIDI All Sound Off / All Notes Off apply to the merged note bank.
        if (index == 128 + 120 || index == 128 + 123)
            std::fill_n(midi, 128, 0.f);
        midi[index] = std::clamp(value, 0.f, 1.f);
    }
#endif
private:
