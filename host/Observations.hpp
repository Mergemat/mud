#pragma once
#include <array>
#include <atomic>
#include <cmath>

namespace mud::host {
// Scalar display values are independent of the history queue. The consumer
// samples an individual value, never a pointer into mutable processor state.
class Observations final {
#ifdef MUD_OBSERVATIONS
    static_assert(std::atomic<float>::is_always_lock_free);
    std::array<std::atomic<float>, MUD_OBSERVATIONS> values {};
#endif
public:
    void publish([[maybe_unused]] const Kernel& kernel, [[maybe_unused]] bool bypassed) noexcept {
#ifdef MUD_OBSERVATIONS
        for (int i=0; i<MUD_OBSERVATIONS; ++i) {
            const float value = bypassed ? 0.f : kernel.observation(i);
            values[i].store(std::isfinite(value) ? value : 0.f, std::memory_order_relaxed);
        }
#endif
    }
    float read([[maybe_unused]] int index) const noexcept {
#ifdef MUD_OBSERVATIONS
        if (index >= 0 && index < MUD_OBSERVATIONS)
            return values[index].load(std::memory_order_relaxed);
#endif
        return 0.f;
    }
};
}
