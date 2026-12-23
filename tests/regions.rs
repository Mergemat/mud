//! Black-box checks for sample-indexed comparisons and their compact interface.
use serde_json::Value;
use std::path::Path;
use std::process::{Command, Output};

fn run(dir: &Path, windows: &str, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mud"))
        .current_dir(dir)
        .args(["analyze", "compare", "a.wav", "b.wav", "--window", windows])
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
fn focused_bands_reject_unsupported_boosts_and_cuts_but_keep_absolute_levels() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    // Both inputs contain the same 6 kHz carrier. The tiny 9 kHz component
    // is present in A first, then B. Stay a full FFT from the transition.
    for (file, wet) in [("a.wav", false), ("b.wav", true)] {
        let mut wav = hound::WavWriter::create(
            root.join(file),
            hound::WavSpec {
                channels: 2,
                sample_rate: 48000,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        for i in 0..28800 {
            let phase = std::f64::consts::TAU * i as f64 / 48000.;
            let level = if wet == (i < 14400) { 0.05 } else { 5e-8 };
            let sample = (0.5 * (6000. * phase).sin() + level * (9000. * phase).sin()) as f32;
            wav.write_sample(sample).unwrap();
            wav.write_sample(sample).unwrap();
        }
        wav.finalize().unwrap();
    }
    let windows = "0.1..0.2,0.4..0.5";
    let bands = "8400..9600,5700..6300";
    let result = json(
        root,
        windows,
        &["--bands", bands, "--full", "--fields", "bands,windows"],
    );
    for i in [0, 1] {
        let row = &result["bands"][i];
        assert_eq!(row["gain_gate_dbfs"], -120.);
        for key in [
            "gain_db",
            "left_gain_db",
            "right_gain_db",
            "mid_gain_db",
            "correlation",
        ] {
            assert!(row.get(key).unwrap().is_null(), "{key} = {}", row[key]);
        }
        let (weak, loud) = if i == 0 { ("a", "b") } else { ("b", "a") };
        let actual = row[weak]["rms_dbfs"].as_f64().unwrap();
        assert!((-170.0..-120.0).contains(&actual));
        for level in [&row[loud]["rms_dbfs"], &row["difference_dbfs"]] {
            assert!((level.as_f64().unwrap() + 29.0309).abs() < 0.0001);
        }
        assert!(result["bands"][i + 2]["gain_db"].as_f64().unwrap().abs() < 1e-5);
        assert!(result["windows"][i]["gain_db"].is_number());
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
        !std::fs::read_to_string(root.join("r.svg"))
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

#[test]
fn cropped_focus_keeps_the_source_fft_grid_and_reads_only_its_context() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let rate = 44100;
    let audio = d.join("clip.wav");
    let make = |bad: usize| {
        let mut f = hound::WavWriter::create(
            &audio,
            hound::WavSpec {
                channels: 2,
                sample_rate: rate,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        for i in 0..12001usize {
            f.write_sample(if i == bad {
                f32::NAN
            } else {
                (i as f32 * 1.312).cos()
            })
            .unwrap();
            f.write_sample(if i == 5172 {
                1.0f32
            } else {
                (i as f32 * 0.434).sin()
            })
            .unwrap();
        }
        f.finalize().unwrap();
    };
    let render = |extra: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_mud"))
            .current_dir(d)
            .args([
                "render", "focus", "clip.wav", "--fft", "1024", "--low", "900", "--high", "7800",
                "--out", "out.wav", "--json", "--full",
            ])
            .args(extra)
            .output()
            .unwrap()
    };
    let samples = || {
        hound::WavReader::open(d.join("out.wav"))
            .unwrap()
            .into_samples::<f32>()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    };
    make(usize::MAX);
    assert!(render(&[]).status.success());
    let all = samples();
    let clip = |first: usize, count: usize| {
        render(&[
            "--offset",
            &(first as f64 / f64::from(rate)).to_string(),
            "--seconds",
            &(count as f64 / f64::from(rate)).to_string(),
        ])
    };
    for (first, count) in [
        (0, 1),
        (17, 1537),
        (2800, 1),
        (5121, 40),
        (5173, 1200),
        (11000, 3900),
    ] {
        let r = clip(first, count);
        assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
        let v: Value = serde_json::from_slice(&r.stdout).unwrap();
        let end = (first + count).min(all.len() / 2);
        assert_eq!(v["frames"], end - first);
        assert_eq!(samples(), all[2 * first..2 * end]);
    }
    // Bad input elsewhere in the file cannot affect a local measurement.
    make(5172);
    assert!(clip(1024, 2000).status.success());
    assert!(!clip(5173, 50).status.success()); // within the filter context
    assert!(!clip(5100, 110).status.success());
}
