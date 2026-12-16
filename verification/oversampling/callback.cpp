// Probe.wave, via the exported public API. The command-line renderer always
// expands mono files to two channels. Exercise the real null-right path here.
#include "kernel.hpp"
#include <cstdio>

namespace {
constexpr int frames = 4637;
constexpr int taps = 8;
constexpr float sentinel = 17.0f;

struct Audio {
    std::vector<float> left, right, tapL, tapR;
    Audio() : left(frames), right(frames), tapL(frames, sentinel), tapR(tapL) {
        for (int i = 0; i < frames; ++i)
            left[i] = right[i] = float((i * 271) % 967 - 483) / 1024;
    }
};

Audio play(wave::Kernel& kernel, int tap, bool stereo, int block) {
    Audio a;
    for (int i = 0; i < frames;) {
        const float param[] = {i < 257 ? 0.125f : 0.875f, i < 1013 ? 0.0f : 1.0f};
        const int end = i < 257 ? 257 : (i < 1013 ? 1013 : frames);
        const int n = std::min(block, end - i);
        float* l = a.left.data() + i;
        float* r = stereo ? a.right.data() + i : nullptr;
        kernel.process(l, r, 0, param);
        kernel.process(l, r, n, param, a.tapL.data() + i, a.tapR.data() + i, tap);
        i += n;
    }
    return a;
}

bool close(float a, float b) {
    return std::isfinite(a) && std::isfinite(b) && std::abs(a - b) < 1.e-6f;
}
} // namespace

int main() {
    wave::Kernel k;
    for (int rate : {44100, 48000, 96000}) {
        k.prepare(rate);
        for (int tap = 0; tap < taps; ++tap) {
            wave::Kernel fresh;
            fresh.prepare(rate);
            auto both = play(fresh, tap, true, 512);
            auto mono = play(k, tap, false, 17);
            if (k.faults || fresh.faults) return 2;
            k.reset();
            auto again = play(k, tap, true, 1);
            if (k.faults) return 3;
            for (int i = 0; i < frames; ++i) {
                const auto l = both.left[i], v = both.tapL[i];
                if (mono.tapR[i] != sentinel || std::abs(v) > 2.0f ||
                    !close(l, both.right[i]) || !close(v, both.tapR[i]) ||
                    !close(l, mono.left[i]) || !close(v, mono.tapL[i]) ||
                    !close(l, again.left[i]) || !close(v, again.tapL[i]) ||
                    !close(l, again.right[i]) || !close(v, again.tapR[i]) ||
                    (tap < 2 && i < 1013 && !close(l, v))) {
                    std::fprintf(stderr, "callback mismatch rate=%d tap=%d frame=%d\n",
                                 rate, tap, i);
                    return 1;
                }
            }
            if (tap + 1 < taps) k.reset();  // Also test re-prepare with live history.
        }
    }
}
