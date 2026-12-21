//! A harmless channel read forces ordinary two-lane execution. Compare that
//! reference with the linked path across resets, switches and hostile inputs.
use mud::compiler::{compile, compile_str};
use std::{fs, path::Path, process::Command};

#[test]
fn only_proven_symmetric_masks_are_shared() {
    let lumen = compile(Path::new("tests/plugins/Lumen.mud")).unwrap();
    assert!(lumen.header.contains("void forwardMask("));
    let patch = r#"plugin Link "Lnks" {
        state s = 0;
        fn peak(k: Float) -> Float { return max(binMag(k), otherBinMag(k)); }
        fn around(k: Float) -> Float { return peak(k); }
        spectral 256 {
            let x = around(bin + 0.25);
            s = lerp(s, min(otherMagnitude, magnitude), 0.1);
            mask = x + s;
        }
    }"#;
    let linked = |src: &str| {
        compile_str(src)
            .unwrap()
            .header
            .contains("void forwardMask(")
    };
    assert!(linked(patch));
    for (before, after) in [
        ("otherBinMag(k)", "otherBinMag(k + 1)"),
        ("binMag(k)", "binReal(k)"),
        ("peak(k);", "peak(k) + channel;"),
        ("bin + 0.25", "bin + magnitude"),
        ("min(otherMagnitude, magnitude)", "max(otherReal, real)"),
        ("lerp(s,", "lerp(channel,"),
        ("x + s;", "x + binMag(bin);"),
        ("mask = x + s;", "realOut = x; imagOut = s;"),
        ("x + s;", "x + s; s = channel;"),
    ] {
        assert!(!linked(&patch.replace(before, after)), "{after}");
    }
}

const PATCH: &str = r#"plugin Link "Lnks" {
    param amount: Float = 1 in 0..1 smooth 1.125ms;
    param huge: Float = 0 in 0..1;
    state odd: Bool = false;
    state memory = 0;
    state history: ms = 0ms;
    fn pair(k: Float) -> Float { return min(otherBinMag(k), binMag(k)); }
    fn neighbor(k: Float) -> Float { return pair(k) + bpm / 480; }
    spectral 128 MODE {
        let here = max(magnitude, otherMagnitude);
        let offset = select(bin == 0, 0 / bin, bin + amount - 0.625);
        let v = neighbor(offset);
        let previous = memory;
        memory = lerp(memory, v + here, 0.2);
        memory = select(bin == 1, 1 / (bin - 1), memory);
        odd = !odd;
        history = lerp(history, beat, 0.2);
        let level = select(odd, memory, previous) * amount + history / 2000ms;
        let scale = select(huge > 0.5, 3e38, level);
        mask = select(bin == 2, 0 / (bin - 2), scale);
    }
}"#;

// atan2 can distinguish −0 from +0 even when compared magnitudes tie.
// Latch that sign so a later ordinary-level impulse makes a mismatch audible.
const ZERO: &str = r#"plugin Test "Zmag" {
    state cut: Bool = false;
    spectral 128 MODE {
        let value = min(otherBinMag(bin), binMag(bin));
        cut = cut || atan2(value, -1) < 0;
        mask = select(cut, 0, 1);
    }
}"#;

const DRIVER: &str = r#"
#include <cfenv>
#include <cstdio>
#include <cstdlib>
#include <limits>
#define CHECK(x) do { if (!(x)) { std::fprintf(stderr, "line %d: %s\n", __LINE__, #x); std::exit(1); } } while (0)
template<class A, class B>
static void test() {
    static_assert(A::latencySamples == B::latencySamples);
    A reference;
    B candidate;
    unsigned seed = 0;
    auto random = [&] {
        seed = seed * 1664525u + 1013904223u;
        return float(seed) * 0x1p-32f - 0.5f;
    };
    for (int rate : {44100, 48000, 192000}) {
        reference.prepare(rate);
        candidate.prepare(rate);
        auto reset = [&] { reference.reset(); candidate.reset(); };
        auto run = [&](int n, bool stereo, int mode) {
            float l[513]{}, r[513]{}, x[513], y[513];
            for (int i = 0; i < n; ++i) {
                switch (mode) {
                    case 0: l[i] = -0.f; break;
                    case 1: l[i] = r[i] = random(); break;
                    case 2: l[i] = random(); r[i] = -l[i]; break;
                    case 3: l[i] = 4.f; break; // Overflows only the left DC product.
                    case 4: r[i] = std::numeric_limits<float>::max(); break;
                    default: l[i] = random(); r[i] = random(); break;
                }
            }
            std::memcpy(x, l, sizeof(l));
            std::memcpy(y, r, sizeof(r));
            const float params[] = {random() + 0.5f, float(mode == 3)};
            const double tempo = 100. + random() * 60.;
            reference.setTempo(tempo, n & 1);
            candidate.setTempo(tempo, n & 1);
            reference.process(l, stereo ? r : nullptr, n, params);
            candidate.process(x, stereo ? y : nullptr, n, params);
            CHECK(reference.faults == candidate.faults);
            CHECK(!std::memcmp(l, x, n * sizeof(float)));
            CHECK(!std::memcmp(r, y, n * sizeof(float)));
        };
        // Two invalid index reads, one state and one mask fault per lane.
        // A spread hop follows the layout at capture, even during mono slices.
        const int scale=rate==192000 ? 4 : 1;
        run(32*scale, true, 0); run(8*scale, false, 0);
        CHECK(candidate.faults == 8);
        run(24*scale, false, 0); run(8*scale, true, 0);
        CHECK(candidate.faults == 12);
        for (int stress : {0, 1, 2, 3, 4, 5}) {
            reset();
            run(35*scale, true, 5);
            reset(); // A spread hop is pending.
            for (int j=0;j<scale;++j) run(257, true, stress);
            if (stress == 3) CHECK(candidate.faults > 8 * 8);
            for (int n : {1, 7, 31, 32, 33, 129, 513}) run(n, true, 5);
            // A mono hop advances only the left state. Afterwards the two
            // histories must stay independent despite symmetric input reads.
            run(32*scale, false, 5);
            for (int n : {64, 3, 129, 513}) run(n, true, 5);
        }
    }
}
#if defined(FE_DOWNWARD) && defined(FE_TONEAREST)
template<class A, class B>
static void zeroSign(int before, int after) {
    A ordinary;
    B linked;
    const int rounding = std::fegetround();
    ordinary.prepare(48000);
    linked.prepare(48000);
    float l[768]{}, r[768]{}, x[768]{}, y[768]{};
    l[10] = x[10] = 1e-20f;
    l[117] = x[117] = -1e-20f;
    r[193] = y[193] = .5f;
    CHECK(std::fesetround(before) == 0);
    ordinary.process(l, r, 128, nullptr);
    linked.process(x, y, 128, nullptr);
    CHECK(std::fesetround(after) == 0);
    ordinary.process(l+128, r+128, 640, nullptr);
    linked.process(x+128, y+128, 640, nullptr);
    CHECK(std::fesetround(rounding) == 0);
    CHECK(ordinary.faults == 0 && linked.faults == 0);
    CHECK(std::memcmp(l, x, sizeof l) == 0 && std::memcmp(r, y, sizeof r) == 0);
    CHECK(std::abs(y[193 + B::latencySamples] - .5f) < 1e-5f);
}
#endif

int main() {
#if defined(FE_DOWNWARD) && defined(FE_TONEAREST)
    for (int a : {FE_DOWNWARD, FE_TONEAREST})
        for (int b : {FE_TONEAREST, FE_DOWNWARD}) {
            zeroSign<Plain::Kernel, Shared::Kernel>(a,b);
            zeroSign<PlainSpread::Kernel, SharedSpread::Kernel>(a,b);
        }
#endif
    test<Ordinary::Kernel, Linked::Kernel>();
    test<OrdinarySpread::Kernel, LinkedSpread::Kernel>();
}
"#;

#[test]
fn generated_kernels_match_separate_channels_bit_for_bit() {
    let tmp = tempfile::tempdir().unwrap();
    let mut driver = String::new();
    for (mode, suffix) in [("", ""), ("spread", "Spread")] {
        let patch = PATCH.replace("MODE", mode);
        let zero = ZERO.replace("MODE", mode);
        for (name, source) in [
            (
                "Ordinary",
                patch.replace("mask =", "let unused = channel; mask ="),
            ),
            ("Linked", patch),
            (
                "Plain",
                zero.replace("mask =", "let unused = channel; mask ="),
            ),
            ("Shared", zero),
        ] {
            let header = compile_str(&source).unwrap().header;
            assert_eq!(
                header.contains("void forwardMask("),
                matches!(name, "Linked" | "Shared")
            );
            let file = format!("{name}{suffix}.hpp");
            fs::write(tmp.path().join(&file), header).unwrap();
            driver.push_str(&format!(
                "#define mud {name}{suffix}\n#include \"{file}\"\n#undef mud\n"
            ));
        }
    }
    driver.push_str(DRIVER);
    fs::write(tmp.path().join("main.cpp"), driver).unwrap();
    let cxx = std::env::var_os("MUD_CXX").unwrap_or_else(|| "clang++".into());
    let exe = tmp.path().join("linked");
    let mut cc = Command::new(cxx);
    cc.current_dir(tmp.path()).args([
        "-O3",
        "-std=c++17",
        "-Wall",
        "-Wextra",
        "-Werror",
        "-fno-math-errno",
        "-fno-trapping-math",
        "-ffp-contract=on",
    ]);
    if std::env::var_os("MUD_SANITIZE").is_some() {
        cc.args([
            "-fsanitize=address,undefined,float-cast-overflow",
            "-fno-sanitize-recover=all",
            "-fno-omit-frame-pointer",
        ]);
    }
    assert!(
        cc.args(["main.cpp", "-o"])
            .arg(&exe)
            .status()
            .unwrap()
            .success()
    );
    assert!(Command::new(exe).status().unwrap().success());
}
