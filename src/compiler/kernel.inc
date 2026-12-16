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

private:
    float sampleRate = 48000.0f;
    bool ready = false;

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
        double current = 0.0, step = 0.0;
        float goal = 0.0f;
        int length = 1, remaining = 0;
        bool initialized = false;

        void reset(double milliseconds, double rate) noexcept {
            initialized = false;
            remaining = 0;
            length = std::max(1, static_cast<int>(milliseconds * rate * 0.001 + 0.5));
        }
        void target(float x) noexcept {
            if (!initialized) { current = goal = x; initialized = true; }
            else if (x != goal) {
                remaining = length;
                goal = x;
                step = (double(goal) - current) / double(length);
            }
        }
        inline float advance() noexcept {
            if (remaining != 0) {
                if (--remaining == 0) current = goal;
                else current += step;
            }
            return static_cast<float>(current);
        }
    };

    struct Delay {
        std::vector<float> data;
        std::size_t pos = 0;
        double capacity = 1.0;

        void prepare(double milliseconds, double rate) {
            capacity = std::max(1.0, milliseconds * rate * 0.001);
            data.resize(static_cast<std::size_t>(std::ceil(capacity)) + 1);
        }
        void reset() noexcept {
            std::fill(data.begin(), data.end(), 0.0f);
            pos = 0;
        }
        // The current slot has not been written yet. The newest legal tap is
        // always the preceding sample, even during a zero-delay modulation.
        inline float read(double frames) const noexcept {
            const auto age = std::clamp(frames, 1.0, capacity);
            const auto n = static_cast<std::size_t>(age);
            const auto i = (pos >= n ? pos : pos + data.size()) - n;
            const auto j = (i == 0 ? data.size() : i) - 1;
            const float a = data[i], b = data[j];
            return a + (b - a) * static_cast<float>(age - double(n));
        }
        inline void write(float sample) noexcept {
            data[pos] = sample;
            if (++pos == data.size()) pos = 0;
        }
    };

    inline float phase(double& p, float hz) noexcept {
        const auto x = std::min(0x1.fffffep-1f, static_cast<float>(p));
        const double next = p + double(clean(hz)) / double(sampleRate);
        p = next - std::floor(next);
        return x;
    }
