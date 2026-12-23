//! Black-box tests for continuous excitation and sample-aligned probe windows.
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

// The gap between windows must advance this clock even when it is never measured.
const CLOCK: &str = r#"plugin Clocked "WClk" {
    param amount: Float = 1 in 0..1;
    state elapsed = 0;
    process {
        elapsed = elapsed + 1Hz / samplerate;
        output = input * amount * select(elapsed < 0.25, 0.25, 1);
    }
}"#;

fn setup(source: &str) -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("Test.mud"), source).unwrap();
    temp
}
fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mud"))
        .current_dir(dir)
        .args(["analyze", "probe", "Test.mud"])
        .args(args)
        .output()
        .unwrap()
}
fn report(dir: &Path, args: &[&str]) -> Value {
    let res = run(dir, &[args, &["--full", "--json"]].concat());
    assert!(
        res.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&res.stderr)
    );
    serde_json::from_slice(&res.stdout).unwrap()
}
fn fail(dir: &Path, args: &[&str], message: &str) {
    let out = run(dir, &[args, &["--json"]].concat());
    assert!(!out.status.success() && out.stdout.is_empty(), "{args:?}");
    let e: Value = serde_json::from_slice(&out.stderr).unwrap();
    assert!(
        e["error"]["message"].as_str().unwrap().contains(message),
        "{args:?} {e}"
    );
}

#[test]
fn continue_through_gaps_and_repeat_windows_in_request_order() {
    let tmp = setup(CLOCK);
    let args = [
        "--rate",
        "44100,48000",
        "--rate",
        "96000,192000",
        "--together",
        "--window",
        "0.5..0.58",
        "--window",
        "0.003..0.015,0.5..0.58",
        "--hz",
        "5100.13,3800.25",
        "--db",
        "-22,-16",
        "--vary",
        "amount=1,0.5",
    ];
    let r = report(tmp.path(), &args);
    assert_eq!(r["rates"], json!([44100, 48000, 96000, 192000]));
    assert_eq!(r["window_count"], 3);
    assert!(r.get("rate").is_none() && r.get("frames").is_none());
    assert_eq!(r["count"], 96);
    assert_eq!(r["runs"], 16);
    assert_eq!(r["faults"], 0);
    for (index, row) in r["rows"].as_array().unwrap().iter().enumerate() {
        let series = index / 2;
        let sr = [44100, 48000, 96000, 192000][series / 12];
        let onset = series % 3 == 1;
        let multiplier: f64 = if (series / 3) % 2 == 0 { 1.0 } else { 0.5 };
        let expected = (multiplier * if onset { 0.25 } else { 1. }).log10() * 20.;
        assert_eq!(row["series"], series);
        assert_eq!(row["rate"], sr);
        assert_eq!(row["input_dbfs"], [-22., -16.][(series / 6) % 2]);
        assert_eq!(row["window"], series % 3);
        assert_eq!(row["hz"], [5100.13, 3800.25][index % 2]);
        let (start, end) = if onset { (0.003, 0.015) } else { (0.50, 0.58) };
        let first = (start * f64::from(sr)).round() as u64;
        let last = (end * f64::from(sr)).round() as u64;
        assert_eq!(row["start_frame"], first);
        assert_eq!(row["end_frame"], last);
        for (key, frame) in [("start_s", first), ("end_s", last)] {
            assert!((row[key].as_f64().unwrap() - frame as f64 / f64::from(sr)).abs() < 1e-15);
        }
        for side in ["left", "right"] {
            assert!((row[side]["gain_db"].as_f64().unwrap() - expected).abs() < 1e-9);
            assert!(row[side]["phase_deg"].as_f64().unwrap().abs() < 1e-9);
        }
    }
    let p = run(
        tmp.path(),
        &[
            args.as_slice(),
            &[
                "--fields",
                "rows.2.left.gain_db,rows.2.start_s,rows.2.end_frame",
                "--json",
            ],
        ]
        .concat(),
    );
    let fields: Value = serde_json::from_slice(&p.stdout).unwrap();
    assert_eq!(
        fields["rows.2.left.gain_db"],
        r["rows"][2]["left"]["gain_db"]
    );
    assert_eq!(fields["rows.2.start_s"], r["rows"][2]["start_s"]);
    assert_eq!(fields["rows.2.end_frame"], 662);
}

#[test]
fn latency_compensation_and_independent_measurements_agree() {
    let tmp = setup(
        r#"plugin Aligned "WAlg" {
        spectral 512 { mask = 0.5; }
    }"#,
    );
    let basic = ["--hz", "999.99,6100.75", "--db", "-19", "--block", "73"];
    let extended = [
        "--rate",
        "48000,96000",
        "--window",
        "0.005..0.04,0.125..0.25",
    ];
    let both = report(tmp.path(), &[basic.as_slice(), &extended].concat());
    assert!(both["latency_samples"].is_null());
    assert_eq!(both["latency_by_rate"], json!([256, 512]));
    assert_eq!(both["runs"], 4);
    assert_eq!(both["count"], 8);
    for (i, rate) in ["48000", "96000"].iter().enumerate() {
        for (j, (pre, dur)) in [("0.005", "0.035"), ("0.125", "0.125")].iter().enumerate() {
            let one = report(
                tmp.path(),
                &[
                    basic.as_slice(),
                    &["--rate", rate, "--warmup", pre, "--seconds", dur],
                ]
                .concat(),
            );
            for k in 0..2 {
                let row = &both["rows"][4 * i + 2 * j + k];
                let single = &one["rows"][k];
                for key in [
                    "rate",
                    "hz",
                    "start_frame",
                    "end_frame",
                    "peak",
                    "left",
                    "right",
                    "thd_db",
                    "thdn_db",
                    "alias_candidate_dbc",
                    "warnings",
                ] {
                    assert_eq!(row[key], single[key], "{rate} Hz {pre} {key}");
                }
                assert!((row["left"]["gain_db"].as_f64().unwrap() + 6.020599913).abs() < 0.001);
            }
        }
    }
    let plain = run(tmp.path(), &[basic.as_slice(), &extended].concat());
    let text = String::from_utf8(plain.stdout).unwrap();
    assert!(text.len() <= 1024 && text.contains("Window ms") && text.contains("125..250"));
    assert!(text.contains("48000") && text.contains("96000") && !text.contains("null"));
}

#[test]
fn fault_totals_count_one_pass_per_chord_even_with_overlap() {
    let tmp = setup(
        r#"plugin Bad "WBad" { param d: Float = 0 in 0..1; process { output = input / d; } }"#,
    );
    let a = report(
        tmp.path(),
        &[
            "--hz",
            "1000,4800",
            "--together",
            "--window",
            "0.02..0.08,0.01..0.04",
        ],
    );
    let b = report(
        tmp.path(),
        &[
            "--hz",
            "1000,4800",
            "--together",
            "--warmup",
            "0",
            "--seconds",
            "0.08",
        ],
    );
    assert_eq!(a["runs"], 1);
    assert_eq!(a["count"], 4);
    assert!(a["faults"].as_u64().unwrap() > 0);
    assert_eq!(a["faults"], b["faults"]);
    for r in a["rows"].as_array().unwrap() {
        assert_eq!(r["faults"], b["faults"]);
        assert!(r["left"]["gain_db"].is_null());
    }
}

#[test]
fn legacy_defaults_and_common_reference_frequencies() {
    let tmp = setup(CLOCK);
    let one = report(tmp.path(), &["--hz", "1000"]);
    assert_eq!(one["rate"], 48000);
    assert_eq!(one["frames"], 12000);
    assert_eq!(one["warmup_frames"], 12000);
    assert_eq!(one["rows"][0]["start_s"], 0.25);
    assert_eq!(one["rows"][0]["end_s"], 0.5);
    let rates = report(
        tmp.path(),
        &["--rate", "8000,48000", "--window", "0.003..0.015"],
    );
    assert_eq!(rates["count"], 4);
    assert_eq!(rates["rows"][0]["hz"], 1000.);
    assert_eq!(rates["rows"][1]["hz"], 3200.);
    assert_eq!(rates["rows"][2]["hz"], 1000.);
    assert_eq!(rates["rows"][3]["hz"], 3200.);
}

#[test]
fn reject_unresolvable_or_oversized_grids_before_rendering() {
    let tmp = setup(CLOCK);
    let d = tmp.path();
    for interval in ["bad", "0.1..0.1", "2..1", "0..NaN", "0..inf", "1..2..3"] {
        fail(d, &["--window", interval], "START..END");
    }
    fail(d, &["--window", "1..1.000001"], "no samples");
    fail(d, &["--window", "0..0.003", "--hz", "100"], "three cycles");
    for option in ["--warmup", "--seconds"] {
        fail(d, &["--window", "0..0.1", option, "0.25"], "cannot be used");
    }
    fail(d, &["--rate", "8000,48000", "--hz", "4000"], "Nyquist");
    fail(d, &["--rate", "999,48000"], "8000..192000");
    fail(d, &["--rate", "48000,48000"], "distinct");
    let many = (44100..44117)
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(",");
    fail(d, &["--rate", &many], "1..16");
    fail(d, &["--window", &["0..1"; 17].join(",")], "at most 16");
    let tones = (1000..1064)
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(",");
    fail(
        d,
        &[
            "--rate",
            "44100,48000",
            "--window",
            &["0..1"; 9].join(","),
            "--hz",
            &tones,
        ],
        "1..1024",
    );
    fail(
        d,
        &[
            "--rate",
            "192000",
            "--window",
            &["0..120"; 12].join(","),
            "--hz",
            "5100",
        ],
        "shorter captures",
    );
}

#[test]
fn compact_text_and_plots_identify_each_rate_and_interval() {
    let tmp = setup(CLOCK);
    let args = [
        "--rate",
        "44100,48000,96000,192000",
        "--window",
        "0.003..0.015,0.5..0.58",
        "--db",
        "-26",
        "--together",
        "--hz",
        "440,1000,3200,5100,7600,11000,13000,16000",
    ];
    let p = run(tmp.path(), &args);
    assert!(p.status.success());
    let text = String::from_utf8(p.stdout).unwrap();
    assert!(text.len() <= 1024 && text.contains("5100") && text.contains("16000"));
    assert!(text.contains("2.993..15.011") && text.contains("500..580"));
    for rate in ["44100", "48000", "96000", "192000"] {
        assert_eq!(
            text.lines()
                .filter(|line| line.trim_start().starts_with(rate))
                .count(),
            2
        );
    }

    let p = run(
        tmp.path(),
        &[
            &args[..6],
            &[
                "--hz",
                "5100",
                "--plot",
                "window.svg",
                "--json",
                "--budget",
                "1600",
            ],
        ]
        .concat(),
    );
    assert!(p.status.success());
    let summary: Value = serde_json::from_slice(&p.stdout).unwrap();
    assert_eq!(summary["runs"], 4);
    assert_eq!(summary["count"], 8);
    assert_eq!(summary["table"].as_array().unwrap().len(), 8);
    let groups = &summary["groups_dbfs_settings_rate_start_s_end_s"];
    assert_eq!(groups[2], json!([-26., "", 48000, 0.003, 0.015]));
    assert_eq!(groups[7], json!([-26., "", 192000, 0.5, 0.58]));
    let plot = fs::read_to_string(tmp.path().join("window.svg")).unwrap();
    assert!(plot.contains("44100 Hz") && plot.contains("192000 Hz"));
}
