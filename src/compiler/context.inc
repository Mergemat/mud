    std::uint64_t faults = 0;

    // Host values are sampled once per block. An absent or out-of-range
    // tempo has a deterministic fallback for offline playback.
    void setTempo(double bpm, bool fromHost) noexcept {
        if (transport.elapsed) transport=position();
        hasHostTempo = fromHost && std::isfinite(bpm) && bpm >= 1.0 && bpm <= 1000.0;
        tempoBpm = hasHostTempo ? static_cast<float>(bpm) : 120.0f;
    }

    struct Transport {
        std::uint64_t elapsed=0;
        double ppq=0, bar=0, start=0, end=0;
        int top=4, bottom=4;
        bool playing=true, valid=true, looping=false;
        double beatAt(int frame,float bpm,float rate) const noexcept {
            if (!valid) return 0.;
            const double beat=ppq+(playing ? (elapsed+frame)*(double(bpm)/(60.*rate)) : 0.);
            if (looping && end>start && beat>=end-1.e-10) {
                const auto cycles=std::floor((beat-start+1.e-10)/(end-start));
                return std::max(start,beat-cycles*(end-start));
            }
            return beat;
        }
        double barAt(int frame,float bpm,float rate) const noexcept {
            const double length=4.*top/bottom;
            const double position=beatAt(frame,bpm,rate);
            return bar+length*std::floor((position-bar)/length+1.e-10);
        }
    } transport;
    void setTransport(Transport t) noexcept { transport=t; }
    Transport position() const noexcept {
        auto t=transport;
        t.ppq=t.beatAt(0,tempoBpm,sampleRate);
        t.elapsed=0;
        return t;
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
