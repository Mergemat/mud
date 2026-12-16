//! Black-box checks for sample-indexed comparisons and their compact interface.
use serde_json::Value;
use std::path::Path;
use std::process::{Command, Output};

fn run(dir: &Path, windows: &str, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_wave"))
        .current_dir(dir)
        .args(["compare", "a.wav", "b.wav", "--window", windows])
        .args(args)
        .output()
        .unwrap()
}
fn json(dir: &Path, windows: &str, args: &[&str]) -> Value {
    let mut flags = vec!["--json"];
    flags.extend_from_slice(args);
    let r = run(dir, windows, &flags);
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    assert!(r.stderr.is_empty());
    serde_json::from_slice(&r.stdout).unwrap()
}
fn fixture(dir: &Path) {
    for (name, wet) in [("a.wav", false), ("b.wav", true)] {
        let mut f = hound::WavWriter::create(
            dir.join(name),
            hound::WavSpec {
                channels: 2,
                sample_rate: 44100,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        for i in 0..4410 {
            let s = if i % 2 == 0 { 4096i16 } else { -4096 };
            let (l, r) = match (i, wet) {
                (0..132, true) => (2 * s, s),
                (132..662, true) => (s / 2, -s / 2),
                (662..1323, true) => (0, 0),
                (1323.., _) => (0, 0),
                _ => (s, s),
            };
            f.write_sample(l).unwrap();
            f.write_sample(r).unwrap();
        }
        f.finalize().unwrap();
    }
}
#[test]
fn compare_regions_round_to_adjacent_samples_and_report_stereo_nulls() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fixture(root);
    let query = "0..0.003,0.003..0.015,0.015..0.030,0.030..0.1";
    let exact = json(root, query, &["--fields", "windows", "--full"]);
    let rows = exact["windows"].as_array().unwrap();
    assert_eq!(rows.len(), 4);
    for (i, (start, end)) in [(0, 132), (132, 662), (662, 1323), (1323, 4410)]
        .into_iter()
        .enumerate()
    {
        assert_eq!(rows[i]["start_frame"], start);
        assert_eq!(rows[i]["end_frame"], end);
        assert_eq!(rows[i]["frames"], end - start);
    }
    let close = |v: &Value, expected: f64| assert!((v.as_f64().unwrap() - expected).abs() < 1e-10);
    close(&rows[0]["gain_db"], 10. * 2.5f64.log10());
    close(&rows[0]["left_gain_db"], 20. * 2f64.log10());
    close(&rows[0]["right_gain_db"], 0.);
    close(&rows[1]["gain_db"], -20. * 2f64.log10());
    close(&rows[1]["correlation"], 0.);
    assert_eq!(rows[1]["b"]["mono_null"], true);
    assert!(rows[1]["mid_gain_db"].is_null() && rows[1]["side_gain_db"].is_null());
    assert!(rows[2]["gain_db"].is_null() && rows[2]["correlation"].is_null());
    assert!(rows[3]["difference_dbfs"].is_null());
    assert_eq!(rows[3]["difference_rms"], 0.);
    let compact = json(root, query, &[]);
    assert_eq!(compact["table"].as_array().unwrap().len(), 4);
    assert!(compact.get("detail").is_none());
    let full = json(root, query, &["--plot", "r.svg", "--hz", "1000", "--full"]);
    assert!(full.get("detail").is_some());
    assert_eq!(full["points"][0]["requested_hz"], 1000.0);
    assert_eq!(full["windows"], exact["windows"]);
    assert!(
        std::fs::read_to_string(root.join("r.svg"))
            .unwrap()
            .contains("Side dB")
    );
    let selected = json(
        root,
        query,
        &["--fields", "windows.0.gain_db,detail.bin_hz"],
    );
    assert_eq!(selected["windows.0.gain_db"], rows[0]["gain_db"]);
    assert_eq!(selected["detail.bin_hz"], full["detail"]["bin_hz"]);
    let plain = run(root, query, &[]);
    assert!(String::from_utf8(plain.stdout).unwrap().contains("+6.02"));
}
#[test]
fn compare_rejects_invalid_regions_before_writing_anything() {
    let tmp = tempfile::tempdir().unwrap();
    fixture(tmp.path());
    let many = ["0..0.001"; 17].join(",");
    for w in [
        "0",
        "0..NaN",
        "-1..0.01",
        "0..0.1002",
        "0.02..0.01",
        "0.01..0.0100001",
        &many,
    ] {
        let r = run(
            tmp.path(),
            w,
            &["--json", "--plot", "bad.svg", "--difference", "bad.wav"],
        );
        assert!(!r.status.success() && r.stdout.is_empty(), "{w}");
        assert_eq!(
            serde_json::from_slice::<Value>(&r.stderr).unwrap()["ok"],
            false
        );
        for file in ["bad.svg", "bad.wav"] {
            assert!(!tmp.path().join(file).exists());
        }
    }
}
