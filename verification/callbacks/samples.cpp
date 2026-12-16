// Measure the wall and thread clocks around the same emitted stereo kernel.
// The thread interval brackets the wall interval, including both wall reads.
#include "kernel.hpp"
#include <algorithm>
#include <array>
#include <cmath>
#include <cstdio>
#include <cstdint>
#include <ctime>
#include <vector>
#include <mach/mach_time.h>

namespace {
constexpr int block = 256, rate = 96000, frames = 2 * rate, warmup = frames / block;
constexpr int n = 20000, count = WAVE_PARAMETER_COUNT;
struct Times { uint64_t wall, cpu; };

__attribute__((noinline)) void process(wave::Kernel& k, float* l, float* r, const float* p) {
    k.process(l, r, block, p);
}
}

int main() {
    std::vector<float> noise(2 * frames);
    std::array<float, count> base{}, hi{}, other{};
    if (std::fread(noise.data(), sizeof(float), noise.size(), stdin) != noise.size() ||
        std::fread(base.data(), sizeof(float), count, stdin) != count ||
        std::fread(hi.data(), sizeof(float), count, stdin) != count) return 2;
    for (int i = 0; i < count; ++i) {
        // Preserve the CLI's f32 rounding between these two operations.
        volatile float from = .75f * base[i];
        other[i] = from + .25f * hi[i];
    }
    mach_timebase_info_data_t tb;
    mach_timebase_info(&tb);
    const double ns = double(tb.numer) / tb.denom;
    std::array<float, block> l{}, r{};
    std::vector<Times> result(n);
    wave::Kernel dsp;
    dsp.prepare(rate);
    double checksum = 0;
    for (int i = 0; i < n + warmup; ++i) {
        const int offset = i * block % (frames - block + 1);
        for (int j = 0; j < block; ++j) {
            l[j] = noise[2 * (offset + j)];
            r[j] = noise[2 * (frames - offset - block + j) + 1];
        }
        const auto* controls = (i & 1) ? other.data() : base.data();
        const auto cpu = clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID);
        const auto start = mach_absolute_time();
        process(dsp, l.data(), r.data(), controls);
        const auto stop = mach_absolute_time();
        const auto end = clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID);
        checksum += l[i % block];
        if (i >= warmup) result[i - warmup] = {uint64_t(std::llround((stop - start) * ns)), end - cpu};
    }
    if (dsp.faults || !std::isfinite(checksum)) return 3;
    if (std::fwrite(&checksum, sizeof(checksum), 1, stdout) != 1) return 4;
    if (std::fwrite(result.data(), sizeof(Times), n, stdout) != n) return 5;
}
