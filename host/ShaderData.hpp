#pragma once
#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <cstddef>
#include <utility>

namespace mud::host::shader {

// Reflected by mud-naga. Delta needs both FFTs but only one output array.
enum Spectra : unsigned { Input = 1, Output = 2, Delta = 4, PeakHz = 8, All = 7 };

// MSL float2 has eight-byte alignment. Every subsequent field is scalar.
struct alignas(8) Uniforms {
    float width, height, time, rate;
    std::uint32_t paramCount, live;
    float rms, peak, correlation, monoLoss, peakHz;
    float params[256];
    std::array<float, 2049> input, output, delta;
    std::array<float, 64> custom;
};
static_assert(offsetof(Uniforms, params) == 44 && offsetof(Uniforms, custom) == 25656
              && sizeof(Uniforms) == 25912);

struct PassInfo {
    std::uint32_t index, count, frame;
    float dt;
};
static_assert(sizeof(PassInfo) == 16);

inline constexpr unsigned maxAxis = 4096, maxPixels = 2359296;

inline std::pair<unsigned, unsigned> extent(double width, double height) {
    const double scale = std::min({1.0, double(maxAxis) / std::max(width, height),
                                   std::sqrt(double(maxPixels) / (width * height))});
    return {unsigned(std::max(1., std::floor(width * scale))),
            unsigned(std::max(1., std::floor(height * scale)))};
}

template <class Controls, class Frame>
inline void pack(Uniforms& u, unsigned w, unsigned h, double time,
                 const Controls& controls, const Frame& frame,
                 const std::array<float, 64>& custom = {}, unsigned spectra = All) {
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
    if (spectra & Input) u.input = frame.input;
    if (spectra & Output) u.output = frame.output;
    if (spectra & Delta) u.delta = frame.delta;
    u.custom = custom;
}

} // namespace mud::host::shader
