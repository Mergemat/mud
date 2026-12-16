// Wave native DSP ABI 1. This file is generated. Source text never enters C++.
#pragma once
#include <algorithm>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <vector>

namespace wave {
struct Kernel final {
    std::uint64_t faults = 0;

    // Host values are sampled once per block. An absent or out-of-range
    // tempo has a deterministic fallback for offline playback.
    void setTempo(double bpm, bool fromHost) noexcept {
        hasHostTempo = fromHost && std::isfinite(bpm) && bpm >= 1.0 && bpm <= 1000.0;
        tempoBpm = hasHostTempo ? static_cast<float>(bpm) : 120.0f;
    }

private:
    float sampleRate = 48000.0f;
    bool ready = false;
    float tempoBpm = 120.0f;
    bool hasHostTempo = false;

    // Inspect the exponent bits so finite checks survive fast-math settings on
    // a host. Denormals at persistent boundaries quietly flush to zero.
    inline float clean(float x) noexcept {
        std::uint32_t bits;
        static_assert(sizeof(x) == sizeof(bits), "Wave needs 32-bit floats");
        std::memcpy(&bits, &x, sizeof(x));
        const auto exponent = bits & 0x7f800000u;
        if (exponent == 0x7f800000u) { ++faults; return 0.0f; }
        return exponent == 0 ? 0.0f : x;
    }

    inline float parameter(float x, float lo, float hi, float initial) noexcept {
        if (!std::isfinite(x)) { ++faults; return initial; }
        return std::clamp(x, lo, hi);
    }

    struct Ramp {
        double current = 0.0, start = 0.0, inverseLength = 1.0;
        float goal = 0.0f;
        int length = 1, remaining = 0;
        bool initialized = false;

        void reset(double milliseconds, double rate) noexcept {
            initialized = false;
            remaining = 0;
            length = std::max(1, static_cast<int>(milliseconds * rate * 0.001 + 0.5));
            inverseLength = 1.0 / length;
        }
        void target(float x) noexcept {
            if (!initialized) { current = goal = x; initialized = true; }
            else if (x != goal) {
                start = current;
                remaining = length;
                goal = x;
            }
        }
        inline float advance(int count = 1) noexcept {
            if (remaining > 0) {
                // Opposite endpoints cancel exactly at the zero crossing.
                // Even the longest ramp takes < 2^28 steps, so a Float times
                // either integer weight fits in a double. Keep the unrounded
                // position for a possible retarget on the next sample.
                remaining = std::max(0, remaining - count);
                if (remaining == 0) current = goal;
                else current = (start * remaining + double(goal) * (length - remaining)) * inverseLength;
            }
            return static_cast<float>(current);
        }
    };

    struct Delay {
        std::vector<float> data;
        std::size_t pos = 0;
        bool wrapped = false;
        double capacity = 1.0;

        void prepare(double milliseconds, double rate) {
            capacity = std::max(1.0, milliseconds * rate * 0.001);
            data.resize(static_cast<std::size_t>(std::ceil(capacity)) + 1);
        }
        void reset() noexcept {
            // Invalidate old history in O(1), even for multi-minute delays.
            pos = 0;
            wrapped = false;
        }
        // Age 1 is the last write, whether it occurred on this frame or the
        // previous frame. A fractional tap can straddle the reset boundary.
        inline float read(double frames) const noexcept {
            const auto age = std::clamp(frames, 1.0, capacity);
            const auto n = static_cast<std::size_t>(age);
            if (!wrapped && n >= pos) {
                // At the first valid sample interpolate from it to implicit silence.
                const float first = (n == pos ? data[0] : 0.0f);
                return first + (0.0f - first) * static_cast<float>(age - double(n));
            }
            const auto i = (pos >= n ? pos : pos + data.size()) - n;
            const auto j = (i == 0 ? data.size() : i) - 1;
            const float a = data[i], b = data[j];
            return a + (b - a) * static_cast<float>(age - double(n));
        }
        inline void write(float sample) noexcept {
            data[pos] = sample;
            if (++pos == data.size()) { pos = 0; wrapped = true; }
        }
    };

    inline float phase(double& p, float hz) noexcept {
        // Store phase in units of 1/rate cycles. Adding Hz directly preserves
        // exact integer periods, even for a one-sample gate at the wrap.
        // Center at zero so tiny reverse steps accumulate there too.
        const double rate = sampleRate;
        const double x = (p < 0.0 ? p + rate : p) / rate;
        double step = clean(hz);
        // Reduce large increments before adding to avoid losing prior phase.
        if (std::abs(step) >= rate) step = std::fmod(step, rate);
        p += step;
        if (p < -0.5 * rate) p += rate;
        if (p >= 0.5 * rate) p -= rate;
        return std::min(0x1.fffffep-1f, static_cast<float>(x));
    }
