//! Exercise coefficient scheduling through the public renderer. A one-frame
//! callback forces every sample-mode control to be refreshed unconditionally.
use serde_json::Value;
use std::{fs, path::Path, process::Command};
use wave::compiler::compile_str;

const PARAMS: &str = r#"
    param wet: Float = 0 in 0..1 smooth 0.125ms;
    param trim: dB = -6dB in -30dB..6dB smooth 1.5ms;
    param a: Float = 0.22 in 0..1 smooth 3ms;
    param b: Float = 0.5 in 0..1 smooth 0.625ms;
    param c: Float = 0.5 in 0..1 smooth 7ms;
    param d: Float = 1 in 0..1 smooth 0.25ms;
    param plain: Float = 0.5 in 0..1;
    fn scale(x: Float, y: Float) -> Float { return tanh(x - y); }
"#;
const COEFFICIENTS: &str = r#"
    let amplitude = gain(trim);
    let curve = exp(-a);
    let enabled = b > plain;
    let shape = select(enabled, scale(curve, b), 0.1);
    let motion = sin(c * pi);
    let speed = cos(d + bpm / 1000);
"#;
const SAMPLE: &str = r#"
    state memory = 0;
    buffer line = 2ms;
    process {
        COEFFICIENTS
        let time = (0.4 + motion) * 1ms;
        let delayed = read(line, time);
        let oscillator = phasor(80Hz + speed * 10Hz);
        memory = 0.8 * memory + 0.2 * input * shape;
        write(line, memory + delayed * 0.16);
        observe fade = wet;
        observe echo = delayed;
        output = lerp(input, delayed + oscillator * 0.1, wet) * amplitude;
    }
"#;
const SPECTRAL: &str = r#"
    state history = 0;
    spectral 128 SPREAD {
        COEFFICIENTS
        history = lerp(history, magnitude, 0.4);
        let color = motion * history + speed * otherMagnitude;
        mask = lerp(1, amplitude * (shape + color), wet);
    }
"#;
fn source(mode: &str, body: &str) -> String {
    format!(r#"plugin Rates "Crtl" {{ {mode} {PARAMS} {body} }}"#)
        .replace("COEFFICIENTS", COEFFICIENTS)
}

fn call(dir: &Path, args: &[&str]) -> Value {
    let result = Command::new(env!("CARGO_BIN_EXE_wave"))
        .current_dir(dir)
        .arg("--json")
        .args(args)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{args:?} {}",
        String::from_utf8_lossy(&result.stderr)
    );
    serde_json::from_slice(&result.stdout).unwrap()
}

fn render(dir: &Path, block: &str, events: &[&str], tap: Option<&str>) -> Vec<u8> {
    render_at(dir, "32000", block, events, tap)
}

fn render_at(dir: &Path, rate: &str, block: &str, events: &[&str], tap: Option<&str>) -> Vec<u8> {
    let mut args = vec![
        "render",
        "Rates.wave",
        "--signal",
        "noise",
        "--seconds",
        "0.08",
        "--rate",
        rate,
        "--block",
        block,
        "--out",
        "out.wav",
        "--fields",
        "faults",
    ];
    for event in events {
        args.extend(["--at", *event]);
    }
    if let Some(tap) = tap {
        args.extend(["--tap", tap]);
    }
    assert_eq!(call(dir, &args)["faults"], 0);
    fs::read(dir.join("out.wav")).unwrap()
}

fn stereo(wav: &[u8]) -> impl Iterator<Item = [f32; 2]> + '_ {
    let reader = hound::WavReader::new(wav).unwrap();
    assert_eq!(reader.spec().channels, 2);
    let mut samples = reader.into_samples::<f32>().map(Result::unwrap);
    std::iter::from_fn(move || Some([samples.next()?, samples.next().unwrap()]))
}

#[test]
fn bipolar_ramps_land_on_zero_even_after_retargeting() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(
        dir.join("Rates.wave"),
        r#"
        plugin Cross "Zerc" {
            param amount: Float = -1 in -1..1 smooth 1ms;
            process {
                output = select(channel == 0, amount, select(amount >= 0, 1, -1));
            }
        }
    "#,
    )
    .unwrap();
    let events = [
        "0.001:amount=1",
        "0.00125:amount=1", // Repeating the target must not restart the ramp.
        "0.003:amount=-1",
        "0.0045:amount=1",
        "0.00475:amount=-1",
        "0.005:amount=0.625",
        "0.006:amount=-0.375",
        "0.0065:amount=-0.125",
    ];
    let frames = render_at(dir, "48000", "32", &events, None);
    for block in ["1", "257"] {
        assert!(frames == render_at(dir, "48000", block, &events, None));
    }
    // Piecewise reference in integer eighths of full scale. At 71 the old
    // additive ramp left -3.747e-16, delaying the sign change one sample.
    let segments = [
        (0, -8, -8),
        (48, -8, 8),
        (144, 8, -8),
        (216, -8, 8),
        (228, -4, -8),
        (240, -5, 5),
        (288, 5, -3),
        (312, 1, -1),
    ];
    let mut zeros = vec![];
    for (i, sample) in stereo(&frames).enumerate() {
        let &(first, a, b) = segments.iter().rev().find(|seg| i >= seg.0).unwrap();
        let step = (i - first + 1).min(48) as i32;
        let expected = ((48 - step) * a + step * b) as f32 / (8.0 * 48.0);
        if expected == 0.0 {
            zeros.push(i);
        }
        let sign = if expected >= 0.0 { 1.0 } else { -1.0 };
        assert_eq!(sample, [expected, sign], "frame {i}");
    }
    assert_eq!(zeros, [71, 167, 263, 335]);
}

#[test]
fn extreme_endpoints_stay_finite_and_short_ramps_take_one_step() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(
        dir.join("Rates.wave"),
        r#"
        plugin Range "Erng" {
            param big: Float = -1.6e38 in -1.6e38..1.6e38 smooth 1ms;
            param step: Float = 0 in -1..1 smooth 0.0001ms;
            param slow: Float = 0 in 0..1 smooth 60s;
            process {
                observe longFade = slow;
                output = select(channel == 0, big / 1.6e38, step);
            }
        }
    "#,
    )
    .unwrap();
    let events = [
        "0.001:big=1.6e38",
        "0.001:step=1",
        "0.001:slow=1",
        "0.003:big=-1.6e38",
        "0.003:step=-1",
    ];
    let wav = render_at(dir, "48000", "31", &events, None);
    let fade = render_at(dir, "48000", "31", &events, Some("longFade"));
    for (i, ([value, step], slow)) in stereo(&wav).zip(stereo(&fade)).enumerate() {
        let expected = match i {
            0..48 => -1.0,
            48..144 => ((i - 47).min(48) as f32 - 24.0) / 24.0,
            _ => (24.0 - (i - 143).min(48) as f32) / 24.0,
        };
        assert!((value - expected).abs() <= f32::EPSILON, "frame {i}");
        if expected == 0.0 {
            assert_eq!(value, 0.0, "frame {i}");
        }
        assert_eq!(
            step,
            if i < 48 {
                0.0
            } else if i < 144 {
                1.0
            } else {
                -1.0
            }
        );
        let expected_slow = i.saturating_sub(47) as f32 / (60.0 * 48000.0);
        assert_eq!(slow, [expected_slow; 2], "frame {i}");
    }
}

// 31, 32, 33 straddle the hop boundary. Repeat some targets while a ramp
// is moving. Tempo and plain are deliberately unsmoothed block inputs.
const EVENTS: &[&str] = &[
    "0.00003125:wet=1",
    "0.00025:trim=3",
    "0.00025:a=0.8",
    "0.00096875:c=0.76",
    "0.001:b=0.3",
    "0.00103125:d=0.1",
    "0.00125:plain=0.2",
    "0.0015625:a=0.8",
    "0.00196875:trim=-20",
    "0.002:@bpm=75",
    "0.00203125:a=0.05",
    "0.0020625:a=0.45",
    "0.00325:wet=0.25",
    "0.00328125:wet=0.5",
    "0.004:c=0.25",
    "0.02:@bpm=off",
    "0.025:plain=0.9",
];

#[test]
fn independent_ramps_and_connected_expressions_preserve_automation() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let src = source("", SAMPLE);
    let header = compile_str(&src).unwrap().header;
    assert_eq!(header.matches("int controlFrames").count(), 4);
    fs::write(dir.join("Rates.wave"), &src).unwrap();
    for tap in [None, Some("echo")] {
        let reference = render(dir, "1", EVENTS, tap);
        for block in ["31", "128", "1024"] {
            assert!(
                reference == render(dir, block, EVENTS, tap),
                "block {block} {tap:?}"
            );
        }
    }
    // An additional pure control definition ties all knobs together. The
    // generated single-group schedule must produce precisely the same output.
    let joined = src.replace(
        "let amplitude",
        "let tied = wet + trim / 1dB + a + b + c + d; let amplitude",
    );
    assert_eq!(
        compile_str(&joined)
            .unwrap()
            .header
            .matches("int controlFrames")
            .count(),
        1
    );
    let reference = render(dir, "257", EVENTS, None);
    fs::write(dir.join("Rates.wave"), joined).unwrap();
    assert!(reference == render(dir, "257", EVENTS, None));
}

#[test]
fn simple_processors_stay_on_one_counter_and_large_banks_are_bounded() {
    let simple = compile_str(include_str!("../examples/Ember.wave")).unwrap();
    assert_eq!(simple.header.matches("int controlFrames").count(), 1);
    let mut src = String::from("plugin Many \"Many\" { param wet: Float = 1 in 0..1 smooth 1ms;");
    for i in 1..256 {
        src.push_str(&format!("param g{i}: dB = 0dB in -20dB..6dB smooth 1ms;"));
    }
    src.push_str("state y = 0; process { y = input;");
    for i in 1..256 {
        src.push_str(&format!("y = y * gain(g{i});"));
    }
    src.push_str("output = y * wet; } }");
    let bank = compile_str(&src).unwrap();
    assert_eq!(bank.header.matches("int controlFrames").count(), 4);
    assert_eq!(bank.header.matches(".advance();").count(), 256);
}

#[test]
fn short_ramp_moves_at_every_internal_sample_before_decimation() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    for mode in ["", "oversample 2;", "oversample 4;"] {
        fs::write(dir.join("Rates.wave"), source(mode, SAMPLE)).unwrap();
        // 17 host frames of silence then a four-frame ramp.
        let expected = render(dir, "113", &["0.00053125:wet=1"], Some("fade"));
        // Independent internal frame counter drives the very same resampler.
        let reference = format!(
            r#"plugin Counter "Cnt1" {{ {mode}
            state tick = 0;
            process {{
                tick = tick + 1;
                output = clamp((tick - 17 * (samplerate / 32000Hz)) / (0.125ms * samplerate), 0, 1);
            }}
        }}"#
        );
        fs::write(dir.join("Rates.wave"), reference).unwrap();
        assert!(expected == render(dir, "257", &[], None), "{mode}");
    }
}

#[test]
fn spectral_hops_capture_controls_once_and_reset_cleanly() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    for split in ["", "spread"] {
        let src = source("", &SPECTRAL.replace("SPREAD", split));
        assert!(
            compile_str(&src)
                .unwrap()
                .header
                .contains("ramp0.advance(count)")
        );
        fs::write(dir.join("Rates.wave"), &src).unwrap();
        let reference = render(dir, "1", EVENTS, None);
        for block in ["31", "37", "1024"] {
            assert!(
                reference == render(dir, block, EVENTS, None),
                "{split} {block}"
            );
        }
        let result = call(
            dir,
            &["test", "Rates.wave", "--fields", "faults,max_block_delta"],
        );
        assert_eq!(result["faults"], 0);
        assert_eq!(result["max_block_delta"], 0.0);
    }
}

#[test]
fn spectral_ramps_match_explicit_targets_at_each_input_hop() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    // A 3 ms ramp takes 96 samples. Interrupt it on both sides of hop
    // boundaries, including short callbacks that complete no hop at all.
    let moves = [
        (16, 1.0),
        (64, -1.0),
        (73, 0.75),
        (100, -0.5),
        (118, 1.0),
        (172, -1.0),
        (175, 0.5),
        (281, -1.0),
        (317, 1.0),
        (576, -0.75),
    ];
    let event = |i: usize, x: f64| format!("{}:amount={}", i as f64 / 32000.0, x as f32);
    let targets: Vec<_> = moves.iter().map(|&(i, x)| event(i, x)).collect();
    let targets: Vec<_> = targets.iter().map(String::as_str).collect();
    // Independent, sample-by-sample reference. The exact zero at frame
    // 63 must take the nonnegative branch when the hop is 32 frames.
    let mut expected = vec![];
    let (mut start, mut goal, mut value, mut step) = (-1.0, -1.0, -1.0, 96);
    for i in 0..1024 {
        if let Some(&(_, next)) = moves.iter().find(|&&(frame, _)| frame == i) {
            (start, goal, step) = (value, next, 0);
        }
        step = (step + 1).min(96);
        value = start + (goal - start) * (f64::from(step) / 96.0);
        expected.push(value);
    }
    assert_eq!(expected[63], 0.0);
    for fft in [128, 512] {
        let hop = fft / 4;
        let snapshots: Vec<_> = (hop - 1..expected.len())
            .step_by(hop)
            .map(|i| event(i, expected[i]))
            .collect();
        let snapshots: Vec<_> = snapshots.iter().map(String::as_str).collect();
        for split in ["", "spread"] {
            let src = format!(
                r#"
                plugin Jump "Jmp1" {{
                    param amount: Float = -1 in -1..1 smooth 3ms;
                    state memory = 0;
                    spectral {fft} {split} {{
                        let held = select(amount >= 0, amount + 0.25, amount);
                        memory = 0.4 * memory + 0.6 * held;
                        mask = memory;
                    }}
                }}
            "#
            );
            fs::write(dir.join("Rates.wave"), src.replace("smooth 3ms", "")).unwrap();
            let reference = render(dir, "128", &snapshots, None);
            fs::write(dir.join("Rates.wave"), src).unwrap();
            for block in ["1", "31", "67", "1024"] {
                assert!(
                    reference == render(dir, block, &targets, None),
                    "FFT {fft} {split}, block {block}"
                );
            }
        }
    }
}
