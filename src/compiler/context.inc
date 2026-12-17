    std::uint64_t faults = 0;

    // Host values are sampled once per block. An absent or out-of-range
    // tempo has a deterministic fallback for offline playback.
    void setTempo(double bpm, bool fromHost) noexcept {
        hasHostTempo = fromHost && std::isfinite(bpm) && bpm >= 1.0 && bpm <= 1000.0;
        tempoBpm = hasHostTempo ? static_cast<float>(bpm) : 120.0f;
    }

private:
    float sampleRate = 48000.0f;
    float tempoBpm = 120.0f;
    bool hasHostTempo = false;

    // Inspect the exponent bits so finite checks survive fast-math settings on
    // a host. Denormals at persistent boundaries quietly flush to zero.
    inline float clean(float x) noexcept {
        std::uint32_t bits;
        static_assert(sizeof(x) == sizeof(bits), "MUD needs 32-bit floats");
        std::memcpy(&bits, &x, sizeof(x));
        const auto exponent = bits & 0x7f800000u;
        if (exponent == 0x7f800000u) { ++faults; return 0.0f; }
        return exponent == 0 ? 0.0f : x;
    }
