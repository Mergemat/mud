"""Compare ordinary and spread spectral kernels. Only Python 3, MUD and C++17 are needed.

    python3 verification/spectral/spread.py --mud target/release/mud --json

Each run compiles the public ABI in a temporary directory. The reference mask
is computed directly in the time domain, independently of MUD's FFT and ramps.
"""

import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[2]
SIZES = (64, 128, 256, 512, 1024, 2048, 4096, 8192)
PARAMS = """
param amount: Float = 1 in 0..1 smooth 3ms;
param sign: Float = 1 in -1..1;
"""
MASK = PARAMS + """
spectral @ {
    let clock = select(hasTempo, bpm / 240 + beat / 4000ms, 1);
    mask = sign * amount * clock;
}
"""
COMPLEX = PARAMS + """
state odd: Bool = false;
state history: Float = 0;
state lag: ms = 0ms;
state center: Hz = 100Hz;
state depth: dB = -3dB;
fn timed(x: Float) -> Float {
    return select(hasTempo, x * bpm / 240, x * (beat / 1s));
}
fn nearby(k: Float) -> Float {
    // Helper calls must see the same captured clock as the main expression.
    let clock = timed(0.5) + select(hasTempo, beat / 2s, 0.25);
    return (binReal(k) + otherBinImag(k + 1.25)) * (clock + channel);
}
spectral @ {
    let previous = history;
    history = lerp(history, real + 0.5 * otherImag, 0.375);
    lag = lerp(lag, beat, 0.25);
    center = lerp(center, frequency, 0.5);
    odd = !odd;
    depth = select(odd, -2dB, -4dB);
    let weight = gain(depth) * amount * sign;
    let offset = bin + 0.625 * sign;
    let tilt = 0.3 + lag / 4s + center / samplerate;
    realOut = weight * (tilt * real + previous + nearby(offset) * 0.125);
    imagOut = weight * (otherBinImag(offset) + history * 0.25 - 0.1 * binMag(bin - 2.75));
}
"""
# Exactly one invalid index at DC per channel on every hop. The count must
# reflect the channel layout at capture, even if it changes during bin work.
FAULTS = PARAMS + """
spectral @ {
    let offset = select(bin == 0, 0 / bin, bin + 0.125);
    realOut = otherBinReal(offset);
    imagOut = binImag(bin);
}
"""


def emit(mud, folder, name, body, n, spread):
    spec = f"{n} spread" if spread else str(n)
    tag = name + ("Spread" if spread else "Direct")
    source = folder / f"{tag}.mud"
    source.write_text('plugin Probe "Qspr" {\n' + body.replace("@", spec) + "}\n")
    dest = folder / tag
    subprocess.run([mud, "-q", "emit", source, "--out", dest], check=True)
    meta = json.loads((dest / "metadata.json").read_text())
    delay = n // 2
    expected = (n, delay, ["amount", "sign"])
    actual = (meta["fft_size"], meta["latency_samples"], [p["id"] for p in meta["params"]])
    if actual != expected:
        raise ValueError(f"{tag} metadata {actual} should be {expected}")
    return f'#define mud {tag}\n#include "{tag}/kernel.hpp"\n#undef mud\n'


DRIVER = r"""
#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <iterator>
#include <new>
#include <vector>

// Count both allocations and frees, including aligned arrays. Preparation,
// constructing test inputs and storing results run outside these checks.
static volatile std::size_t heap = 0;
void* operator new(std::size_t n) {
    ++heap;
    if (auto p = std::malloc(n ? n : 1)) return p;
    throw std::bad_alloc{};
}
void* operator new[](std::size_t n) { return ::operator new(n); }
void operator delete(void* p) noexcept { ++heap; std::free(p); }
void operator delete[](void* p) noexcept { ::operator delete(p); }
void operator delete(void* p, std::size_t) noexcept { ::operator delete(p); }
void operator delete[](void* p, std::size_t) noexcept { ::operator delete(p); }
void* operator new(std::size_t n, std::align_val_t align) {
    ++heap;
    const auto a = std::size_t(align);
    if (auto p = std::aligned_alloc(a, ((n ? n : 1) + a - 1) / a * a)) return p;
    throw std::bad_alloc{};
}
void* operator new[](std::size_t n, std::align_val_t a) { return ::operator new(n, a); }
void operator delete(void* p, std::align_val_t) noexcept { ::operator delete(p); }
void operator delete[](void* p, std::align_val_t) noexcept { ::operator delete(p); }
void operator delete(void* p, std::size_t, std::align_val_t) noexcept { ::operator delete(p); }
void operator delete[](void* p, std::size_t, std::align_val_t) noexcept { ::operator delete(p); }

static const char* fixture;
static int rate, mode, partition;
static std::size_t calls, comparisons, resets, scenarios, analytic;
static double error;
[[noreturn]] static void fail(const char* reason, int frame, double got, double want) {
    std::fprintf(stderr, "%s %d Hz mode=%d partition=%d frame=%d, %s %.12g expected %.12g\n",
                 fixture, rate, mode, partition, frame, reason, got, want);
    std::exit(1);
}

struct Controls {
    float amount = 1, sign = 1;
    double bpm = 120;
    bool host = false, stereo = true;
};
struct Tape {
    std::vector<float> left, right;
    std::vector<Controls> controls;
    std::vector<int> events;
    std::vector<double> gains;
    int channelHops = 0;

    Tape(int n, int frames) : left(frames), right(frames), controls(frames), gains(frames) {
        const int hop = n / 4, step = std::max(1, n / (n >= 8192 ? 256 : 128));
        const int ramp = int(std::round(rate * 0.003));
        std::uint32_t seed = 51;
        auto noise = [&] {
            seed = seed * 1664525u + 1013904223u;
            return (float(seed >> 8) - 8388608.f) * 5.e-8f;
        };
        Controls c;
        double start = 1, value = 1;
        int event = 0, begin = 0;
        for (int i = 0; i < frames; ++i) {
            const int pos = i % hop;
            if (i < 4*n + 13) {
                left[i] = i == 0 ? 0.875f : noise();
                right[i] = pos == hop - 1 ? -0.75f : noise();
            }
            // Mode 0 is static mono, 1 static stereo, 2 automated mono,
            // 3 automated stereo, 4 changes layout during pending work.
            bool change = mode >= 2 && i > 0 && i < 5*n &&
                (pos == hop-1 || pos == hop-3 || pos == n/16-1 ||
                 (pos <= n/16 && pos % step == 0));
            if (change) {
                ++event;
                start = value;
                begin = i;
                c.amount = float((event * 7) % 13) / 12.f;
                c.sign = event % 2 ? -0.75f : 0.625f;
                c.host = event % 4 != 0;
                c.bpm = event % 7 ? 71 + (event * 53) % 160 : 0;
            }
            const bool stereo = mode == 4 ? (event % 3 != 1) : (mode % 2 != 0);
            if (i == 0 || change) events.push_back(i);
            c.stereo = stereo;
            controls[i] = c;
            value = start + (c.amount - start) * std::min(1., double(i - begin + 1) / ramp);
            const double clock = c.host && c.bpm > 0 ? c.bpm / 240 + 15 / c.bpm : 1;
            gains[i] = value * c.sign * clock;
            if (pos == hop-1) channelHops += stereo ? 2 : 1;
        }
        events.push_back(frames);
    }
};

struct Audio {
    std::vector<float> l, r;
    std::uint64_t faults;
};

template<class K>
static Audio run(K& k, const Tape& t, int n, int frames) {
    Audio out{t.left, t.right, 0};
    const int hop = n/4, step = std::max(1, n/256);
    const int chunks[] = {hop-1, 1, step+1, 7, 2*hop+3, hop+1, 3, 137, 1023, 31};
    int next = 1, block = 0;
    for (int i = 0; i < frames;) {
        if (i == t.events[next]) ++next;
        const int limit = partition == 0 ? 1 : partition == 1 ? 8192 :
                          chunks[(block++) % std::size(chunks)];
        const int count = std::min({limit, frames-i, t.events[next]-i});
        const auto c = t.controls[i];
        float p[] = {c.amount, c.sign};
        const auto before = heap;
        k.setTempo(c.bpm, c.host);
        k.process(out.l.data()+i, c.stereo ? out.r.data()+i : nullptr, count, p);
        if (heap != before) fail("C++ heap operations", i, heap-before, 0);
        ++calls;
        i += count;
    }
    out.faults = k.faults;
    return out;
}

template<class K> static void reset(K& k) {
    const auto before = heap;
    k.reset();
    if (heap != before) fail("C++ heap operations in reset", 0, heap-before, 0);
    if (k.faults != 0) fail("fault count after reset", 0, double(k.faults), 0);
}

// A uniform gain multiplies each captured frame. Dual-window weights
// reconstruct the time-domain result. No transform or waveform fit is used.
static void checkMask(const Tape& t, const Audio& a, int n, int frames) {
    const int hop = n / 4;
    std::vector<double> window(n);
    for (int i = 0; i < n; ++i) {
        const auto sine = std::sin(3.141592653589793 * (i+0.5) / n);
        const auto w = std::pow(sine, 1.25) * (1.14 - 0.28*sine*sine);
        const int length = n*7/16;
        const double edge = std::min(i - (n-length), n-1-i) + 0.5;
        const double phase = std::clamp(edge / (length * 0.25), 0., 1.);
        window[i] = w * (0.5 - 0.5 * std::cos(3.141592653589793 * phase));
    }
    for (int i=0; i<hop; ++i) {
        double total = 0;
        for (int k=i;k<n;k+=hop) total += window[k];
        for (int k=i;k<n;k+=hop) window[k] /= total;
    }
    for (int i = 0; i < frames; ++i) {
        double scale = 0;
        for (int j = 0; j < 4; ++j) {
            const int end = (i/hop + 1 + j)*hop - 1;
            scale += window[i % hop + n - (j+1)*hop] * t.gains[end];
        }
        auto check = [&](float got, float dry) {
            const double expected = dry * scale;
            const double e = std::abs(double(got) - expected);
            if (!(e < 1.e-6)) fail("analytical mask", i, got, expected);
            error = std::max(error, e);
            ++analytic;
        };
        const int delayed = i + n / 2;
        check(a.l[delayed], t.left[i]);
        if (mode % 2) check(a.r[delayed], t.right[i]);
    }
}
"""

DRIVER += r"""
template<class Direct, class Spread, int N>
static void probe(const char* name, bool mask, bool invalid) {
    static_assert(Direct::latencySamples == N/2);
    static_assert(Spread::latencySamples == Direct::latencySamples);
    fixture = name;
    Direct direct;
    Spread spread;
    for (int hz : {44100, 48000, 192000}) {
        rate = hz;
        const int n = hz == 192000 ? 4*N : N;
        const int slices = n == 64 ? 4 : n >= 8192 ? 16 : 8;
        const int step = n/16/slices;
        const int frames = 7*n + n/16 + 1;
        direct.prepare(rate);
        spread.prepare(rate);
        for (mode = 0; mode < 5; ++mode) {
            const Tape t(n, frames);
            partition = 0;
            reset(direct);
            const auto ref = run(direct, t, n, frames);
            const auto expectedFaults = invalid ? t.channelHops : 0;
            if (ref.faults != std::uint64_t(expectedFaults))
                fail("ordinary fault count", frames, double(ref.faults), expectedFaults);
            auto check = [&] {
                const auto got = run(spread, t, n, frames);
                if (got.faults != ref.faults)
                    fail("spread fault count", frames, double(got.faults), double(ref.faults));
                for (int i = 0; i < frames; ++i) {
                    auto same = [&](const char* channel, float actual, const std::vector<float>& data) {
                        const float want = data[i];
                        if (!std::isfinite(actual) || std::memcmp(&actual, &want, sizeof(float)))
                            fail(channel, i, actual, want);
                        ++comparisons;
                    };
                    same("left", got.l[i], ref.l);
                    // A mono call has no right output to observe. Compare the
                    // right channel wherever both host calls requested it.
                    if (t.controls[i].stereo)
                        same("right", got.r[i], ref.r);
                }
                if (mask) checkMask(t, got, n, frames - n);
                ++scenarios;
            };
            for (partition = 0; partition < 3; ++partition) {
                reset(spread);
                check();
            }
            if (mode == 4) {
                // Prime history and state, then cancel immediately after the
                // capture, between bin slices and just before synthesis.
                partition = 2;
                for (int stage = 0; stage <= slices; ++stage) {
                    reset(spread);
                    run(spread, t, n, 5*(n/4) + stage*step);
                    reset(spread);
                    check();
                    ++resets;
                }
            }
        }
    }
}
int main() {
    @TESTS@
    std::printf("{\"ok\":true,\"scenarios\":%zu,\"pending_resets\":%zu,"
                "\"callbacks\":%zu,\"cpp_heap_operations\":0,\"exact_samples\":%zu,"
                "\"analytical_samples\":%zu,\"max_analytical_error\":%.10g}\n",
                scenarios, resets, calls, comparisons, analytic, error);
}
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--mud", type=Path, default=ROOT / "target/release/mud",
                        help="MUD executable (default target/release/mud)")
    parser.add_argument("--sizes", type=int, choices=SIZES, nargs="+", default=SIZES,
                        help="Transform sizes to test (default all sizes)")
    parser.add_argument("--sanitize", action="store_true",
                        help="Check generated C++ under AddressSanitizer and UndefinedBehaviorSanitizer")
    parser.add_argument("--json", action="store_true", help="Write one JSON summary on success")
    args = parser.parse_args()
    mud = (args.mud if args.mud.is_file() else ROOT / args.mud).resolve()
    if not mud.is_file():
        parser.error(f"MUD executable missing at {mud}")
    sizes = list(dict.fromkeys(args.sizes))
    with tempfile.TemporaryDirectory(prefix="mud-spread-") as tmp:
        folder = Path(tmp)
        headers, calls = [], []
        for n in sizes:
            for kind, body in [("Mask", MASK), ("Complex", COMPLEX), ("Faults", FAULTS)]:
                tag = f"{kind}{n}"
                for spread in (False, True):
                    headers.append(emit(mud, folder, tag, body, n, spread))
                calls.append(f'probe<{tag}Direct::Kernel, {tag}Spread::Kernel, {n}>'
                             f'("{tag}", {int(body == MASK)}, {int(body == FAULTS)});')
        source = "".join(headers) + DRIVER.replace("@TESTS@", "\n    ".join(calls))
        exe = folder / "probe"
        flags = ["-std=c++17", "-O3", "-DNDEBUG", "-fno-math-errno",
                 "-fno-trapping-math", "-ffp-contract=on"]
        if args.sanitize:
            flags += ["-fsanitize=address,undefined,float-cast-overflow",
                      "-fno-sanitize-recover=all", "-fno-omit-frame-pointer"]
        cxx = os.environ.get("MUD_CXX", "clang++")
        subprocess.run([cxx, *flags, "-x", "c++", "-", "-o", exe], cwd=folder,
                       text=True, input=source, check=True)
        result = json.loads(subprocess.check_output([exe]))
        result.update(sizes=sizes, rates=[44100, 48000, 192000], sanitized=args.sanitize)
    if args.json:
        print(json.dumps(result, allow_nan=False))
    else:
        print(f"{result['scenarios']} cases passed across {len(sizes)} transform sizes. "
              f"{result['exact_samples']:,} samples matched bit-for-bit. "
              f"Worst analytical mask error {result['max_analytical_error']:.3g} FS. "
              f"{result['pending_resets']} pending resets, {result['callbacks']:,} callbacks, "
              f"no C++ heap operations.")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.CalledProcessError) as exc:
        raise SystemExit(f"spread check failed: {exc}") from exc
