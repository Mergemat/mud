// Generated headers contain all processing logic. The driver controls callback
// order, creates aligned and unaligned blocks, and checks every delivered sample.
#define wave Original
#include "old/kernel.hpp"
#undef wave
#define wave Updated
#include "new/kernel.hpp"
#undef wave
#include <array>
#include <cstdio>
#include <cstdlib>
#include <chrono>
#include <limits>

using Old = Original::Kernel;
using New = Updated::Kernel;
static_assert(Old::latencySamples == New::latencySamples);
static_assert(sizeof(Old) == sizeof(New));
using Clock = std::chrono::steady_clock;
constexpr int cap = 2048;
struct Samples {
    alignas(16) float l[cap + 4]{}, r[cap + 4]{}, tl[cap + 4]{}, tr[cap + 4]{};
};
static int call = 0;
static unsigned seed = 41;
static unsigned randomBits() {
    seed = 1664525u * seed + 1013904223u;
    return seed;
}
static float sample() { return float(randomBits() >> 8) * (1.0f / 8388608.0f) - 1.0f; }
static float edge(int i) {
    static constexpr unsigned bits[] = {
        0,          0x80000000, 1,          0x80000001, 0x007fffff, 0x00800000, 0x00800001, 0x80800000,
        0x7f7fffff, 0xff7fffff, 0x7f800000, 0xff800000, 0x7fc00000, 0x7f800001, 0xffc00001, 0x7e123456};
    unsigned u = (i & 16) ? randomBits() : bits[i & 15];
    float x;
    std::memcpy(&x, &u, sizeof(x));
    return x;
}
static unsigned long long exact = 0;
static void compare(const float *a, const float *b, int n, const char *channel) {
    if (!a || !b)
        return;
    for (int i = 0; i < n; ++i) {
        if (std::memcmp(a + i, b + i, 4) || !std::isfinite(a[i])) {
            std::fprintf(stderr, "Mismatch or non-finite %s at callback %d + %d: %a %a\n", channel, call,
                         i, double(a[i]), double(b[i]));
            std::exit(3);
        }
    }
    exact += n;
}
template <class K> static void process(K &k, float *l, float *r, int n, const float *p) {
    k.process(l, r, n, p);
}
template <class K> static unsigned long long timed(K &k, Samples &s, int n, const float *p) {
    auto *volatile callback = &process<K>;
    auto begin = Clock::now();
    callback(k, s.l, s.r, n, p);
    auto end = Clock::now();
    return std::chrono::duration_cast<std::chrono::nanoseconds>(end - begin).count();
}
int main(int argc, char **argv) {
    if (argc < 6)
        return 2;
    int rate = std::atoi(argv[1]), n = std::atoi(argv[2]), count = std::atoi(argv[3]),
        autoMode = std::atoi(argv[4]), taps = std::atoi(argv[5]);
    if (n > cap || n < 1 || count < 0)
        return 2;
    std::vector<float> base, alt;
    for (int i = 6; i + 1 < argc; i += 2) {
        base.push_back(std::strtof(argv[i], nullptr));
        alt.push_back(0.5f * (base.back() + std::strtof(argv[i + 1], nullptr)));
    }
    Old a;
    New b;
    Samples x, y;
    unsigned long long recovered = 0;
    if (!count) {
        constexpr int blocks[] = {0,  1,  2,   3,   7,   15,  16,  23,  31, 32,
                                  63, 64, 127, 128, 129, 249, 256, 257, 511};
        for (int sr : {8000, 44100, 48000, 192000}) {
            a.prepare(sr);
            b.prepare(sr);
            for (int c = 0; c < 400; c++, ++call) {
                if (c == 127 || c == 277) {
                    recovered += a.faults;
                    a.reset();
                    b.reset();
                }
                const int m = blocks[c % 19], i = c % 4, j = (c + 1) % 4;
                const bool stereo = c % 5 != 0;
                const int t = taps ? ((c / 3) % (taps + 1)) - 1 : -1;
                const bool trace = t >= 0;
                const bool left = trace && (!stereo || c % 7 != 0),
                           right = trace && stereo && c % 11 != 0;
                for (int h = 0; h < m; h++) {
                    const bool extreme = c % 9 == 1;
                    x.l[h + i] = y.l[h + j] = extreme ? edge(h) : sample();
                    x.r[h + j] = y.r[h + i] = extreme ? edge(h + 3) : sample();
                    x.tl[h + i] = y.tl[h + j] = x.tr[h + j] = y.tr[h + i] =
                        std::numeric_limits<float>::quiet_NaN();
                }
                const auto *p = c % 13 == 4 ? nullptr : c % 11 ? base.data() : alt.data();
                a.process(x.l + i, stereo ? x.r + j : nullptr, m, p, left ? x.tl + i : nullptr,
                          right ? x.tr + j : nullptr, t);
                b.process(y.l + j, stereo ? y.r + i : nullptr, m, p, left ? y.tl + j : nullptr,
                          right ? y.tr + i : nullptr, t);
                compare(x.l + i, y.l + j, m, "L");
                if (stereo)
                    compare(x.r + j, y.r + i, m, "R");
                if (left)
                    compare(x.tl + i, y.tl + j, m, "tap L");
                if (right)
                    compare(x.tr + j, y.tr + i, m, "tap R");
                if (a.faults != b.faults) {
                    std::fprintf(stderr, "Fault mismatch callback %d\n", call);
                    return 3;
                }
            }
            recovered += a.faults;
        }
        if (recovered == 0)
            return 4;
        std::printf("{\"callbacks\":%d,\"exact_samples\":%llu,\"recoveries\":%llu,\"kernel_bytes\":%zu}",
                    call, exact, recovered, sizeof(a));
        return 0;
    }
    std::vector<unsigned long long> elapsed(2 * count);
    a.prepare(rate);
    b.prepare(rate);
    const int warmup = 256;
    for (int k = 0; k < warmup + count; ++k, ++call) {
        for (int i = 0; i < n; ++i) {
            x.l[i] = y.l[i] = sample() * .6f;
            x.r[i] = y.r[i] = sample() * .8f;
        }
        const auto *p = (autoMode && (k & 1)) ? alt.data() : base.data();
        unsigned long long ta, tb;
        if (k & 1) {
            ta = timed(a, x, n, p);
            tb = timed(b, y, n, p);
        } else {
            tb = timed(b, y, n, p);
            ta = timed(a, x, n, p);
        }
        compare(x.l, y.l, n, "L");
        compare(x.r, y.r, n, "R");
        if (k >= warmup) {
            elapsed[2 * (k - warmup)] = ta;
            elapsed[2 * (k - warmup) + 1] = tb;
        }
    }
    if (a.faults || b.faults)
        return 5;
    return std::fwrite(elapsed.data(), sizeof(elapsed[0]), elapsed.size(), stdout) == elapsed.size() ? 0
                                                                                                     : 6;
}
