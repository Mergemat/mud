#pragma once
#include <array>
#include <cmath>
#include <cstdint>

namespace mud::host {

// Largest supported FFT plus eight 32-sample intervals in spread mode.
inline constexpr int maxLatencySamples = 8192 + 8 * 32;

// Consumer-owned in both editor backends. After a gap the first wet samples
// have no matching input. Omit them, even when Delay isn't a packet multiple.
template <int Delay>
struct AnalysisHistory {
    static_assert(Delay >= 0 && Delay <= maxLatencySamples);
    static constexpr int size = 4096;
    using Samples = std::array<std::array<float, size>, 4>;
    Samples history {};
    std::uint64_t endFrame = 0;
    int head = 0, audible = 0, filled = 0;

    void clear() noexcept {
        for (auto& lane : history) lane.fill(0);
        head = audible = delayHead = filled = 0;
        endFrame = 0;
    }

    bool append(float dryL, float dryR, float wetL, float wetR) noexcept {
        if constexpr (Delay > 0) {
            const auto prevL = delay[0][delayHead], prevR = delay[1][delayHead];
            delay[0][delayHead] = dryL;
            delay[1][delayHead] = dryR;
            if (++delayHead == Delay) delayHead = 0;
            if (filled < Delay) { ++filled; return false; }
            dryL = prevL;
            dryR = prevR;
        }
        const auto finite = [](float v) { return std::isfinite(v) ? v : 0.0f; };
        history[0][head] = finite(dryL);
        history[1][head] = finite(dryR);
        history[2][head] = finite(wetL);
        history[3][head] = finite(wetR);
        if (history[0][head] != 0 || history[1][head] != 0
            || history[2][head] != 0 || history[3][head] != 0)
            audible = size;
        else if (audible > 0)
            --audible;
        if (++head == size) head = 0;
        ++endFrame;
        return true;
    }

private:
    std::array<std::array<float, Delay>, 2> delay {};
    int delayHead = 0;
};

} // namespace mud::host
