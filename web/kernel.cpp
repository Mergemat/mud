// One reactor instance per audio processor. The WebAssembly memory owns both
// the kernel and the staging buffers. Only prepare() may grow the memory.
// Trap on allocation failure instead of linking libc++'s stderr diagnostics.
// The worklet reports a setup failure to the transport. No WASI imports remain.
#define _LIBCPP_VERBOSE_ABORT(...) __builtin_trap()
#include "kernel.hpp"
#include <cstdlib>

void* operator new(std::size_t bytes) {
    if (auto* p = std::malloc(bytes ? bytes : 1)) return p;
    __builtin_trap();
}
void operator delete(void* p) noexcept { std::free(p); }
void operator delete(void* p, std::size_t) noexcept { std::free(p); }

namespace {
[[clang::no_destroy]] mud::Kernel kernel;
constexpr int capacity = 2048;
float left[capacity], right[capacity];
float parameters[MUD_PARAMS ? MUD_PARAMS : 1];

// Preserve support for previously emitted sample processors.
template <typename T>
constexpr auto latency(int) -> decltype(T::latencySamples) { return T::latencySamples; }
template <typename T>
constexpr int latency(...) { return 0; }
template <typename T>
auto sendTempo(T& impl, double bpm, int) -> decltype(impl.setTempo(bpm, true)) {
    impl.setTempo(bpm, bpm > 0);
}
template <typename T>
void sendTempo(T&, double, ...) {}
}

#define EXPORT(name) extern "C" __attribute__((export_name(#name)))
EXPORT(prepare) void prepare(double rate) { kernel.prepare(rate); }
EXPORT(setTempo) void setTempo(double bpm) { sendTempo(kernel, bpm, 0); }
EXPORT(reset) void reset() { kernel.reset(); }
EXPORT(blockSize) int blockSize() { return capacity; }
EXPORT(latencySamples) int latencySamples() { return latency<mud::Kernel>(0); }
EXPORT(left) float* leftBuffer() { return left; }
EXPORT(right) float* rightBuffer() { return right; }
#ifdef MUD_OFFLINE_QUALITY
EXPORT(applyOffline) void applyOffline() { mud::Kernel::applyOffline(parameters); }
#endif
EXPORT(parameters) float* parameterBuffer() { return parameters; }
EXPORT(faults) double faults() { return static_cast<double>(kernel.faults); }
#ifdef MUD_OBSERVATIONS
EXPORT(observationCount) int observationCount() { return MUD_OBSERVATIONS; }
EXPORT(observation) float observation(int i) {
    return i >= 0 && i < MUD_OBSERVATIONS ? kernel.observation(i) : 0.f;
}
#endif
EXPORT(process) void process(int frames) {
    if (frames > 0 && frames <= capacity)
        kernel.process(left, right, frames, MUD_PARAMS ? parameters : nullptr);
}
