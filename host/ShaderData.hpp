#pragma once
#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <cstddef>
#include <utility>

namespace mud::host::shader {

// MSL float2 has eight-byte alignment. Every subsequent field is scalar.
struct alignas(8) Uniforms {
    float width, height, time, rate;
    std::uint32_t paramCount, live;
    float rms, peak, correlation, monoLoss, peakHz;
    float params[256];
    std::array<float, 2049> input, output, delta;
};
static_assert(offsetof(Uniforms, params) == 44 && sizeof(Uniforms) == 25656);

inline std::pair<unsigned, unsigned> extent(double width, double height) {
    const double scale = std::min({1.0, 2048.0 / std::max(width, height),
                                   std::sqrt(524288.0 / (width * height))});
    return {unsigned(std::max(1., std::floor(width * scale))),
            unsigned(std::max(1., std::floor(height * scale)))};
}

template <class Controls, class Frame>
inline void pack(Uniforms& u, unsigned w, unsigned h, double time,
                 const Controls& controls, const Frame& frame) {
    u.width = float(w);
    u.height = float(h);
    u.time = float(time);
    u.rate = float(frame.rate);
    u.live = frame.live;
    u.paramCount = std::min<std::size_t>(controls.size(), 256);
    for (std::size_t i = 0; i < u.paramCount; ++i) u.params[i] = controls[i]->getValue();
    u.rms = frame.outputLevels.rms;
    u.peak = frame.outputLevels.peak;
    u.correlation = frame.outputLevels.correlation;
    u.monoLoss = frame.outputLevels.monoLoss;
    u.peakHz = frame.outputLevels.peakHz;
    u.input = frame.input;
    u.output = frame.output;
    u.delta = frame.delta;
}

} // namespace mud::host::shader
