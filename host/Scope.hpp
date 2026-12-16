#pragma once
#include <juce_core/juce_core.h>
#include <algorithm>
#include <array>
#include <atomic>
#include <cmath>

namespace wave::host {

// One producer (audio), one consumer (the editor timer). All slots exist before
// playback. A slow or absent view can only lose visual frames, never block DSP.
class Scope final {
public:
    struct Frame {
        std::array<float, 256> samples {};
        float left = 0, right = 0;
    };

    void setActive(bool active) noexcept {
        enabled.store(active, std::memory_order_relaxed);
    }

    void prepare(double rate) noexcept {
        stride = std::max(1, static_cast<int>(std::round(rate / 24000.0)));
        countdown = cursor = 0;
        partial = {};
    }

    void push(const float* left, const float* right, int count) noexcept {
        if (!enabled.load(std::memory_order_relaxed)) return;
        for (int i = 0; i < count; ++i) {
            partial.left = std::max(partial.left, std::abs(left[i]));
            partial.right = std::max(partial.right, std::abs(right[i]));
            if (countdown-- > 0) continue;
            countdown = stride - 1;
            partial.samples[cursor++] = left[i] * 0.5f + right[i] * 0.5f;
            if (cursor == partial.samples.size()) {
                // The write becomes visible to the consumer at scope exit.
                const auto slot = fifo.write(1);
                slot.forEach([this](int index) noexcept { frames[index] = partial; });
                cursor = 0;
                partial.left = partial.right = 0;
            }
        }
    }

    // Draw the most recent trace and both peaks over the entire refresh interval.
    bool drain(Frame& output) noexcept {
        if (fifo.getNumReady() == 0) return false;
        Frame result;
        auto batch = fifo.read(fifo.getNumReady());
        batch.forEach([&](int index) noexcept {
            const auto& frame = frames[index];
            result.samples = frame.samples;
            result.left = std::max(result.left, frame.left);
            result.right = std::max(result.right, frame.right);
        });
        output = result;
        return true;
    }
private:
    std::array<Frame, 16> frames {};
    juce::AbstractFifo fifo { static_cast<int>(frames.size()) };
    std::atomic<bool> enabled { false };
    Frame partial;
    size_t cursor = 0;
    int stride = 1, countdown = 0;
};
} // namespace wave::host
