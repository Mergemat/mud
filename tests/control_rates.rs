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
    let mut args = vec![
        "render",
        "Rates.wave",
        "--signal",
        "noise",
        "--seconds",
        "0.08",
        "--rate",
        "32000",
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
        assert!(compile_str(&src).unwrap().header.contains("controlDirty"));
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
