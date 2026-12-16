// Generated headers retain their original API in distinct namespaces.
#include <algorithm>
#include <array>
#include <chrono>
#include <cmath>
#include <cstddef>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <vector>
using std::size_t;
#include "settings.hpp"
#define wave original
#include "baseline/kernel.hpp"
#undef wave
#define wave revised
#include "candidate/kernel.hpp"
#undef wave

static_assert(original::Kernel::latencySamples == revised::Kernel::latencySamples);
using Clock = std::chrono::steady_clock;
struct Audio {
    float left[512], right[512];
    void fill(int n, unsigned& seed, float scale) {
        auto next = [&]() {
            seed = seed * 1664525u + 1013904223u;
            return scale * (float(seed) / 2147483648.f - 1.f);
        };
        for (int i = 0; i < n; ++i) {
            left[i] = next();
            right[i] = next();
        }
    }
    bool equal(const Audio& other, int n) const {
        return !std::memcmp(left, other.left, n * sizeof(float))
            && !std::memcmp(right, other.right, n * sizeof(float));
    }
};

static void fail(const char* phase, int block) {
    std::fprintf(stderr, "%s mismatch or fault on block %d\n", phase, block);
    std::exit(1);
}

static void settings(Params& params, size_t i, int step) {
    params[i] = 0.75f * initial[i] + 0.25f * ((step & 1) ? high[i] : low[i]);
}

// Re-prepare and reset while ramps, delay history or a spread hop are pending.
// Probe resets, mono, tempo changes and deliberately uneven block partitions.
static void parity() {
    original::Kernel a;
    revised::Kernel b;
    unsigned seed = 53;
    constexpr int blocks[] = {1, 31, 32, 33, 3, 127, 128, 129, 257, 511};
    for (const int rate : {44100, 48000, 192000}) {
        a.prepare(rate);
        b.prepare(rate);
        Params params = initial;
        for (int j = 0; j < 241; ++j) {
            if (j % 47 == 4) {
                a.reset();
                b.reset();
            }
            const int n = blocks[j % 10];
            const double bpm = (j & 1) ? 93.75 : 140.;
            a.setTempo(bpm, j % 3 != 0);
            b.setTempo(bpm, j % 3 != 0);
            settings(params, (j / 2) % params.size(), j);
            const auto* controls = j % 29 ? params.data() : nullptr;
            Audio x{}, y{};
            x.fill(n, seed, 0.4f);
            y = x;
            a.process(x.left, j % 7 ? x.right : nullptr, n, controls);
            b.process(y.left, j % 7 ? y.right : nullptr, n, controls);
            if (!x.equal(y, n) || a.faults || b.faults) fail("reset", j);
        }
    }
}

template <typename Kernel>
static double timed(Kernel& kernel, Audio& audio, int n, const Params& params) {
    const auto start = Clock::now();
    kernel.process(audio.left, audio.right, n, params.data());
    return std::chrono::duration<double, std::nano>(Clock::now() - start).count();
}

static void statistics(std::vector<double>& times, double deadline) {
    std::sort(times.begin(), times.end());
    size_t over = 0;
    double sum = 0;
    for (double t : times) {
        sum += t;
        over += t >= deadline;
    }
    std::printf("{\"p50\":%.1f,\"p99\":%.1f,\"max\":%.1f,\"mean\":%.1f,\"over\":%zu}",
        times[times.size()/2], times[times.size()*99/100], times.back(), sum/times.size(), over);
}

enum Mode { Steady, Mix, Coefficient, All, Tail };
static void trial(int rate, int block, int count, int run, Mode mode) {
    constexpr const char* names[] = {"steady", "mix", "one_band", "all", "tail"};
    original::Kernel a;
    revised::Kernel b;
    a.prepare(rate);
    b.prepare(rate);
    unsigned seed = 29;
    Params params = initial;
    std::vector<double> before(count), after(count);
    Audio x{}, y{};
    for (int j = -128; j < count; ++j) {
        if (mode == Mix || mode == Tail) settings(params, mixIndex, j);
        if (mode == Coefficient) settings(params, bandIndex, j);
        if (mode == All)
            for (size_t i = 0; i < params.size(); ++i) settings(params, i, j);
        if (mode == Tail) params[releaseIndex] = low[releaseIndex];
        x.fill(block, seed, mode == Tail ? (j < 0 ? 4e-35f : 0.f) : 0.4f);
        y = x;
        double t1, t2;
        if ((j + run) & 1) {
            t1 = timed(a, x, block, params);
            t2 = timed(b, y, block, params);
        } else {
            t2 = timed(b, y, block, params);
            t1 = timed(a, x, block, params);
        }
        if (!x.equal(y, block) || a.faults || b.faults) fail(names[mode], j);
        if (j >= 0) {
            before[j] = t1;
            after[j] = t2;
        }
    }
    const double deadline = block * 1e9 / rate;
    std::printf("{\"mode\":\"%s\",\"rate\":%d,\"block\":%d,\"count\":%d,\"baseline\":",
        names[mode], rate, block, count);
    statistics(before, deadline);
    std::printf(",\"candidate\":");
    statistics(after, deadline);
    std::puts("}");
}

int main(int argc, char** argv) {
    if (argc != 3) return 2;
    const int repeat = std::atoi(argv[1]), count = std::atoi(argv[2]);
    parity();
    for (int j = 0; j < repeat; ++j) {
        const int modes = hasRelease ? 5 : 4;
        for (int i = 0; i < modes; ++i)
            trial(192000, 32, count, j, Mode((i + j) % modes));
        trial(48000, 128, count / 4, j, Mix);
    }
}
