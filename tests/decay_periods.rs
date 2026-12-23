//! Fixed-period energy, crest and brightness are independent of detected peaks.
use hound::{SampleFormat, WavSpec, WavWriter};
use serde_json::Value;
use std::{
    f64::consts::TAU,
    path::Path,
    process::{Command, Output},
};

fn fixture(rate: u32, left: &[f32], right: &[f32]) -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let spec = WavSpec {
        channels: 2,
        sample_rate: rate,
        bits_per_sample: 32,
        sample_format: SampleFormat::Float,
    };
    let mut wav = WavWriter::create(tmp.path().join("test.wav"), spec).unwrap();
    for (&l, &r) in left.iter().zip(right) {
        wav.write_sample(l).unwrap();
        wav.write_sample(r).unwrap();
    }
    wav.finalize().unwrap();
    tmp
}

fn run(path: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mud"))
        .current_dir(path)
        .args(["analyze", "decay", "test.wav"])
        .args(args)
        .output()
        .unwrap()
}
fn report(path: &Path, args: &[&str]) -> Value {
    let out = run(path, &[args, &["--json", "--full"]].concat());
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}
fn near(value: &Value, wanted: f64) {
    assert!(
        (value.as_f64().unwrap() - wanted).abs() < 1e-9,
        "{value} vs {wanted}"
    );
}

#[test]
fn separate_periods_from_detected_attacks_and_measure_only_recorded_frames() {
    let (mut l, mut r) = ([0f32; 51], [0f32; 51]);
    l[0] = 1.; // Earlier direct sound excluded from period measurements.
    r[8] = -0.5;
    l[15] = 0.5; // Tie goes to earlier right peak.
    l[16] = 0.25;
    r[32] = 0.125;
    l[41] = 0.25;
    r[41] = -0.5;
    r[50] = -0.25;
    let tmp = fixture(8000, &l, &r);
    let base = report(tmp.path(), &[]);
    assert!(base.get("periods").is_none());
    let args = ["--period-ms", "1", "--start-ms", "1"];
    let v = report(tmp.path(), &args);
    for key in [
        "events",
        "peak_frame",
        "crossings",
        "warnings",
        "total_energy",
    ] {
        assert_eq!(base[key], v[key]);
    }
    assert_eq!(v["period_count"], 6);
    let rows = &v["periods"];
    assert_eq!(rows[0]["start_frame"], 8);
    assert_eq!(rows[0]["end_frame"], 16);
    assert_eq!(rows[0]["peak_frame"], 8);
    assert_eq!(rows[0]["peak_ms"], 1.);
    assert_eq!(rows[0]["side"], "both");
    assert_eq!(rows[0]["energy"], 0.25);
    near(&rows[0]["rms_dbfs"], 10. * (0.25f64 / 8.).log10());
    near(&rows[0]["crest_db"], 10. * 8f64.log10());
    near(&rows[0]["balance_db"], 0.);
    assert!(rows[0]["step_db"].is_null());
    near(&rows[1]["step_db"], -10. * 8f64.log10());
    assert_eq!(rows[1]["side"], "L");
    assert_eq!(rows[1]["peak_frame"], 16);
    assert!(rows[1]["balance_db"].is_null());
    assert_eq!(rows[2]["energy"], 0.);
    for key in [
        "side",
        "peak_frame",
        "peak_ms",
        "peak_dbfs",
        "balance_db",
        "rms_dbfs",
        "crest_db",
        "step_db",
        "centroid_hz",
    ] {
        assert!(rows[2].get(key).unwrap().is_null(), "{key}");
    }
    assert_eq!(rows[3]["side"], "R");
    assert!(rows[3]["step_db"].is_null() && rows[3]["balance_db"].is_null());
    near(&rows[4]["balance_db"], 20. * 2f64.log10());
    assert_eq!(rows[5]["partial"], true);
    assert_eq!(rows[5]["end_frame"], 51);
    assert_eq!(rows[5]["peak_frame"], 50);
    near(&rows[5]["rms_dbfs"], 10. * (0.25f64.powi(2) / 6.).log10());
    assert!(rows[5]["step_db"].is_null());
    let q = run(
        tmp.path(),
        &[
            &args[..],
            &[
                "--fields",
                "periods.4.balance_db,periods.5.peak_frame",
                "--json",
            ],
        ]
        .concat(),
    );
    let fields: Value = serde_json::from_slice(&q.stdout).unwrap();
    assert_eq!(fields["periods.4.balance_db"], rows[4]["balance_db"]);
    assert_eq!(fields["periods.5.peak_frame"], 50);
    let out = run(tmp.path(), &args);
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("centroid Hz") && text.contains("partial"));
}

#[test]
fn round_each_absolute_boundary_without_accumulating_tempo_drift() {
    // Rational clock in 1/100000 ms units, with a fractional initial offset.
    let boundary = |i: usize| ((12_345 + i * 123_450) * 44_100 + 50_000_000) / 100_000_000;
    let silent = vec![0f32; boundary(1024)];
    let tmp = fixture(44100, &silent, &silent);
    let v = report(
        tmp.path(),
        &["--period-ms", "1.2345", "--start-ms", "0.12345"],
    );
    assert_eq!(v["period_count"], 1024);
    assert_eq!(v["silent"], true);
    for (i, row) in v["periods"].as_array().unwrap().iter().enumerate() {
        assert_eq!(row["start_frame"], boundary(i));
        assert_eq!(row["end_frame"], boundary(i + 1));
        near(&row["start_s"], boundary(i) as f64 / 44100.);
        near(&row["end_s"], boundary(i + 1) as f64 / 44100.);
        assert_eq!(row["partial"], false);
    }
}

#[test]
fn one_frame_steps_from_a_half_sample_offset_stay_contiguous() {
    for rate in [8000, 44100, 48000, 88200, 96000, 192000] {
        let tmp = fixture(rate, &[0.; 40], &[0.; 40]);
        let period = (1000. / f64::from(rate)).to_string();
        let start = (500. / f64::from(rate)).to_string();
        let v = report(tmp.path(), &["--period-ms", &period, "--start-ms", &start]);
        assert_eq!(v["period_count"], 39);
        for (i, row) in v["periods"].as_array().unwrap().iter().enumerate() {
            assert_eq!(row["start_frame"], i + 1);
            assert_eq!(row["end_frame"], i + 2);
        }
    }
}

#[test]
fn alternating_diffuse_repeats_match_analyze_on_each_individual_clip() {
    let (start, period) = (19200, 19680);
    let mut l = vec![0f32; start + 5 * period];
    let mut r = l.clone();
    // Successive echoes widen fourfold, darken, and change sides. Opposite
    // polarity exercises the stereo power spectrum used in analyze.
    for (i, hz) in [10000., 6500., 4000., 2500., 900.].into_iter().enumerate() {
        let width = 48 * 4usize.pow(i as u32);
        for n in 0..width {
            let k = start + period * i + 480 + n;
            let x = (0.25f64.powi(i as i32) * (TAU * hz * n as f64 / 48000.).sin()) as f32;
            (l[k], r[k]) = if i % 2 == 0 {
                (x, -0.25 * x)
            } else {
                (-0.25 * x, x)
            };
        }
    }
    let tmp = fixture(48000, &l, &r);
    let v = report(tmp.path(), &["--period-ms", "410", "--start-ms", "400"]);
    let rows = v["periods"].as_array().unwrap();
    assert_eq!(rows.len(), 5);
    for (i, row) in rows.iter().enumerate() {
        let first = start + i * period;
        let clip = first..first + period;
        let a = mud::lab::analyze(&l[clip.clone()], &r[clip], 48000).unwrap();
        for key in ["peak_dbfs", "rms_dbfs", "crest_db", "centroid_hz"] {
            near(&row[key], a[key].as_f64().unwrap());
        }
        assert_eq!(
            row["peak_frame"],
            first + a["peak_frame"].as_u64().unwrap() as usize
        );
        near(
            &row["balance_db"],
            a["dynamics"]["balance_db"].as_f64().unwrap(),
        );
        assert!(row["balance_db"].as_f64().unwrap() * (-1f64).powi(i as i32 + 1) > 1.);
        if i > 0 {
            for key in ["rms_dbfs", "crest_db", "centroid_hz"] {
                assert!(
                    row[key].as_f64().unwrap() < rows[i - 1][key].as_f64().unwrap(),
                    "{key}"
                );
            }
        }
    }
    assert!(rows[0]["crest_db"].as_f64().unwrap() - rows[4]["crest_db"].as_f64().unwrap() > 20.);
    assert!(
        rows[4]["centroid_hz"].as_f64().unwrap() < 0.55 * rows[0]["centroid_hz"].as_f64().unwrap()
    );
}

#[test]
fn reject_invalid_or_overlarge_grids() {
    let a = vec![0f32; 1025];
    let tmp = fixture(8000, &a, &a);
    for args in [
        vec!["--period-ms", "0"],
        vec!["--period-ms", "0.05"],
        vec!["--period-ms=NaN"],
        vec!["--period-ms=inf"],
        vec!["--period-ms=-1"],
        vec!["--period-ms", "0.125"], // More than 1,024 periods.
        vec!["--start-ms", "1"],
        vec!["--period-ms", "3", "--start-ms=NaN"],
        vec!["--period-ms", "3", "--start-ms=-1"],
        vec!["--period-ms", "3", "--start-ms", "128.125"],
    ] {
        let out = run(tmp.path(), &args);
        assert!(!out.status.success() && out.stdout.is_empty(), "{args:?}");
    }
    let v = report(tmp.path(), &["--period-ms", "0.125", "--start-ms", "128"]);
    assert_eq!(v["period_count"], 1);
    assert_eq!(v["periods"][0]["partial"], false);
}
