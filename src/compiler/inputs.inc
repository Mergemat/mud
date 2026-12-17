public:
#ifdef WAVE_AUX_INPUT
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
#ifdef WAVE_MIDI_INPUT
    float midi[256] {};
    void setMidi(int index, float value) noexcept {
        if (index < 0 || index >= 256 || !std::isfinite(value)) return;
        // MIDI All Sound Off / All Notes Off apply to the merged note bank.
        if (index == 128 + 120 || index == 128 + 123)
            std::fill_n(midi, 128, 0.f);
        midi[index] = std::clamp(value, 0.f, 1.f);
    }
#endif
private:
