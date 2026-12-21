    // Polynomial correction on both sides of each discontinuity. Evaluate
    // the same phase-domain waveform for forward and reverse playback.
    static float blep(float t, float step) noexcept {
        if (t < step) {
            const float x = t / step - 1.f;
            return -x * x;
        }
        if (t > 1.f - step) {
            const float x = (t - 1.f) / step + 1.f;
            return x * x;
        }
        return 0.f;
    }
    float blepOsc(float t, float hz, bool square) const noexcept {
        const float step = std::abs(hz) / sampleRate;
        if (step >= .5f || step == 0.f) return 0.f;
        if (!square) return 2.f*t - 1.f - blep(t,step);
        const float other = t < .5f ? t + .5f : t - .5f;
        return (t < .5f ? 1.f : -1.f) + blep(t,step) - blep(other,step);
    }

    // Trapezoidal state-variable filter. Two history values per site and
    // channel, kept across coefficient changes. Normalize bandpass at Fc.
    struct Svf { double band = 0, low = 0; };
    float svfG(float hz) const noexcept {
        return std::tan(3.14159265f * std::clamp(hz / sampleRate, 1.e-7f, .499f));
    }
    static float svfK(float q) noexcept { return 1.f / std::clamp(q, .05f, 100.f); }
    float svf(Svf& s, float x, double g, double k, int mode) noexcept {
        const double high = (x - (k + g)*s.band - s.low) / (1.0 + g*(k + g));
        const double band = g * high + s.band;
        const double low = g * band + s.low;
        s.band = 2.0 * band - s.band;
        s.low = 2.0 * low - s.low;
        if (std::abs(s.band) < 1.e-30) s.band = 0;
        if (std::abs(s.low) < 1.e-30) s.low = 0;
        return clean(float(mode == 0 ? low : mode == 1 ? high : band*k));
    }

    float timeCoefficient(float ms) const noexcept {
        return ms <= 0.f ? 1.f : float(-std::expm1(-1000.0 / (double(ms)*sampleRate)));
    }
    float envelope(float& level, float sample, float attack, float release) noexcept {
        const float peak = std::abs(sample);
        level = clean(level + (peak - level) * (peak > level ? attack : release));
        return level;
    }
    static float compressorGain(float level, float threshold, float ratio) noexcept {
        if (level <= 0.f || ratio <= 1.f) return 1.f;
        const float over = 20.f * std::log10(level) - threshold;
        return over <= 0.f ? 1.f : std::pow(10.f, -.05f*over*(1.f - 1.f/ratio));
    }
