//! Check stereo excitation, case selection and captures through Wave's public CLI.
use serde_json::Value;
use std::{fs, path::Path, process::Command};
use wave::compiler::compile_str;

fn invoke(dir: &Path, args: &[&str], success: bool) -> Value {
    let r = Command::new(env!("CARGO_BIN_EXE_wave"))
        .current_dir(dir)
        .args(["--json", "--full"])
        .args(args)
        .output()
        .unwrap();
    assert_eq!(r.status.success(), success, "{args:?}: {r:?}");
    let data = if success { r.stdout } else { r.stderr };
    let report: Value = serde_json::from_slice(&data).unwrap();
    assert_eq!(report["ok"], success);
    report
}

#[test]
fn side_only_feedback_faults_report_a_reproducible_stereo_case() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(
        d.join("Side.wave"),
        r#"plugin Side "Asid" {
        param feedback: Float = 0 in 0..1.02;
        state z = 0;
        process {
            z = (input - other) * 0.5 + feedback * z;
            output = clamp(z, -1, 1);
        }
    }"#,
    )
    .unwrap();
    let mono = invoke(d, &["test", "Side.wave", "--replay", "44100/31"], true);
    assert_eq!(mono["stress_peak"], 0.);
    assert_eq!(mono["stress"]["layout"], "dual-mono");
    assert_eq!(mono["stress"]["signal"], "noise");
    let bad = invoke(d, &["test", "Side.wave", "--out", "bad.wav"], false);
    assert!(!d.join("bad.wav").exists());
    let message = bad["error"]["message"].as_str().unwrap();
    assert!(message.contains("non-finite recoveries in automation"));
    let case = message.split_once("--replay ").unwrap().1;
    assert_eq!(case, "44100/31/stereo");
    let replay = invoke(d, &["test", "Side.wave", "--replay", case], false);
    assert_eq!(bad["error"], replay["error"]);
}

#[test]
fn sideways_worst_case_matches_replay_and_explicit_render() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(
        d.join("Sideways.wave"),
        include_str!("../examples/Sideways.wave"),
    )
    .unwrap();
    let full = invoke(d, &["test", "Sideways.wave", "--out", "peak.wav"], true);
    assert_eq!(full["checks"], 52);
    assert!(full["stress_peak"].as_f64().unwrap() > 1.);
    let s = &full["stress"];
    let case = s["case"].as_str().unwrap();
    assert!(case.ends_with("/stereo"));
    assert_eq!(s["layout"], "stereo");
    assert_eq!(s["signal"], "stereo-noise");
    let replay = invoke(
        d,
        &[
            "test",
            "Sideways.wave",
            "--replay",
            case,
            "--out",
            "again.wav",
        ],
        true,
    );
    assert_eq!(replay["checks"], 1);
    assert_eq!(replay["stress"], *s);
    let rate = s["rate"].as_f64().unwrap();
    let duration = s["frames"].as_f64().unwrap() / rate;
    let at = s["change_frame"].as_f64().unwrap() / rate;
    let render = invoke(
        d,
        &[
            "render",
            "Sideways.wave",
            "--signal",
            s["signal"].as_str().unwrap(),
            "--rate",
            &s["rate"].to_string(),
            "--block",
            &s["block"].to_string(),
            "--seconds",
            &duration.to_string(),
            "--seed",
            &s["seed"].to_string(),
            "--amp",
            &s["amp"].to_string(),
            "--set",
            &format!("width={}", s["initial"]["width"]),
            "--at",
            &format!("{at}:width={}", s["target"]["width"]),
            "--out",
            "explicit.wav",
        ],
        true,
    );
    assert_eq!(render["metrics"]["peak"], full["stress_peak"]);
    let expected = fs::read(d.join("explicit.wav")).unwrap();
    for file in ["peak.wav", "again.wav"] {
        assert!(fs::read(d.join(file)).unwrap() == expected, "{file}");
    }
}

#[test]
fn channel_local_code_preserves_legacy_noise_and_can_opt_in_to_stereo() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    // An argument called "other" is local and does not imply cross-channel reads.
    fs::write(
        d.join("Dry.wave"),
        r#"plugin Dry "Dry1" {
        fn pass(other: Float) -> Float { return other; }
        process { output = pass(input); }
    }"#,
    )
    .unwrap();
    assert_eq!(invoke(d, &["test", "Dry.wave"], true)["checks"], 36);
    let capture = |case: &str| {
        let r = invoke(
            d,
            &["test", "Dry.wave", "--replay", case, "--out", "dry.wav"],
            true,
        );
        assert_eq!(r["stress"]["case"], case);
        hound::WavReader::open(d.join("dry.wav"))
            .unwrap()
            .into_samples::<f32>()
            .map(Result::unwrap)
            .collect::<Vec<_>>()
    };
    let dual = capture("48000/31");
    let stereo = capture("48000/31/stereo");
    assert_eq!(dual.len(), 96000);
    assert_eq!(stereo.len(), dual.len());
    assert_eq!(dual[0].to_bits(), 0xbf0008a2); // Original seed 29 at 0.6 amplitude.
    let (mut ll, mut rr, mut lr) = (0., 0., 0.);
    let dual_frames = dual.as_chunks::<2>().0;
    let stereo_frames = stereo.as_chunks::<2>().0;
    for (&mono, &[l, r]) in dual_frames.iter().zip(stereo_frames) {
        assert_eq!(mono, [l; 2]);
        let (l, r) = (f64::from(l), f64::from(r));
        ll += l * l;
        rr += r * r;
        lr += l * r;
    }
    assert!((lr / (ll * rr).sqrt()).abs() < 0.025);
    for case in [
        "48000/31/",
        "48000/31/stereo/x",
        "48000/31/mono",
        "48000/1/stereo",
    ] {
        invoke(d, &["test", "Dry.wave", "--replay", case], false);
    }
}

#[test]
fn spectral_helpers_propagate_only_reachable_cross_channel_reads() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    // delta uses its own bins directly and the opposite ones indirectly
    // through a forward declaration. Propagation may take several steps.
    fs::write(
        d.join("Bins.wave"),
        r#"plugin Bins "Sopr" {
        fn probe(k: Float) -> Float { return cross(k); }
        fn cross(k: Float) -> Float { return otherBinReal(k); }
        fn delta() -> Float { return real - probe(bin); }
        spectral 128 spread { realOut = delta(); imagOut = 0; }
    }"#,
    )
    .unwrap();
    let report = invoke(d, &["test", "Bins.wave"], true);
    assert_eq!(report["checks"], 52);
    assert_eq!(report["stress"]["layout"], "stereo");
    for bin in [
        "otherMagnitude",
        "otherReal",
        "otherImag",
        "otherBinReal(bin)",
        "otherBinMag(bin)",
        "otherBinImag(bin)",
    ] {
        let check = |mask| {
            compile_str(&format!(
                r#"plugin Bins "Sopr" {{
            fn helper() -> Float {{ return {bin}; }}
            spectral 128 {{ mask = {mask}; }}
        }}"#
            ))
            .unwrap()
            .reads_other
        };
        assert!(check("helper()"), "{bin}");
        assert!(!check("magnitude"), "{bin} in unused helper");
    }
}
