//! Inspect actual files from the public CLI so a calibrated FFT cannot
//! silently turn into misleading colors or a clipped plot.
mod common;
use resvg::tiny_skia::Pixmap;
use serde_json::Value;
use std::{fs, path::Path, process::Command};

fn run(dir: &Path, args: &[&str]) -> Value {
    common::ok(dir, args)
}

fn wav(path: &Path, sample: impl Fn(usize) -> f64) {
    let mut out = hound::WavWriter::create(
        path,
        hound::WavSpec {
            channels: 1,
            sample_rate: 48000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )
    .unwrap();
    for i in 0..96000 {
        out.write_sample(sample(i) as f32).unwrap();
    }
    out.finalize().unwrap();
}

fn tone(i: usize, hz: f64, db: f64) -> f64 {
    let phase = (hz * i as f64 / 48000.).fract() * std::f64::consts::TAU;
    10f64.powf(db / 20.) * phase.sin()
}

#[test]
fn no_false_energy_in_silent_windows_even_below_minus_160_dbfs() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    for level in [-120., -166.] {
        wav(&d.join("gated.wav"), |i| {
            if (28800..69600).contains(&i) {
                tone(i, 375., level)
            } else {
                0.
            }
        });
        let result = run(
            d,
            &[
                "analyze",
                "spectrogram",
                "gated.wav",
                "--plot",
                "time.png",
                "--at",
                "0.25,1.0,1.8",
                "--hz",
                "375",
                "--fields",
                "points.dbfs",
            ],
        );
        let points = &result["points.dbfs"];
        assert!(points[0].is_null() && points[2].is_null());
        assert!((points[1].as_f64().unwrap() - level).abs() < 0.001);
        let png = Pixmap::load_png(d.join("time.png")).unwrap();
        // The pre-fix −166 dB test turned silent regions full white.
        assert_eq!((png.width(), png.height()), (2400, 1360));
        for x in [404, 468, 642, 1962, 2196] {
            let mut floor = 0;
            for y in 56..1136 {
                let p = png.pixel(x, y).unwrap();
                if (p.red(), p.green(), p.blue()) == (3, 8, 18) {
                    floor += 1;
                }
                assert!(
                    p.red() < 45 && p.green() < 52 && p.blue() < 60,
                    "{level} dB at {x},{y}"
                );
            }
            assert!(floor > 990);
        }
        let bright = (56..1136)
            .filter(|&y| png.pixel(1248, y).unwrap().red() >= 170)
            .collect::<Vec<_>>();
        assert!(!bright.is_empty() && bright.len() < 18);
        assert!(bright.iter().all(|&y| (976..1000).contains(&y)));
    }
}

#[test]
fn low_level_history_tracks_a_real_step_and_retains_hot_float_headroom() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    wav(&d.join("step.wav"), |i| {
        tone(i, 1875., if i < 48000 { -140. } else { -100. })
    });
    let values = run(
        d,
        &[
            "analyze",
            "step.wav",
            "--plot",
            "step.png",
            "--at",
            "0.5,1.5",
            "--fields",
            "points.rms_dbfs",
        ],
    );
    let levels = values["points.rms_dbfs"].as_array().unwrap();
    let delta = levels[1].as_f64().unwrap() - levels[0].as_f64().unwrap();
    assert!((delta - 40.).abs() < 0.01);
    let pixels = Pixmap::load_png(d.join("step.png")).unwrap();
    let rms_y = |x: u32| {
        (834..1274)
            .find(|&y| {
                let p = pixels.pixel(x * 2, y).unwrap();
                p.blue() > 175 && p.green() > 158 && p.red() < 135
            })
            .expect("missing RMS trace")
    };
    let jump = rms_y(330) - rms_y(882);
    assert!(
        (205..=215).contains(&jump),
        "{jump} px, expected 40 dB on 84 dB axis"
    );
    wav(&d.join("over.wav"), |i| tone(i, 1875., 4.));
    run(d, &["analyze", "over.wav", "--plot", "hot.svg"]);
    let svg = fs::read_to_string(d.join("hot.svg")).unwrap();
    assert!(svg.contains(">12</text>") && !svg.contains("Sample peak  4.00"));
    run(
        d,
        &[
            "analyze",
            "compare",
            "step.wav",
            "over.wav",
            "--plot",
            "change.svg",
        ],
    );
    let svg = fs::read_to_string(d.join("change.svg")).unwrap();
    assert!(svg.contains(">20</text>"));
}

#[test]
fn unsupported_ratios_are_absent_and_clamped_cuts_have_a_bound() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    wav(&d.join("dry.wav"), |i| tone(i, 375., -6.));
    wav(&d.join("wet.wav"), |i| {
        tone(i, 375., -6.) + tone(i, 15000., -20.)
    });
    let multi = run(
        d,
        &[
            "analyze",
            "spectrum",
            "wet.wav",
            "--against",
            "dry.wav",
            "--channel",
            "stereo",
            "--hz",
            "375,15000",
            "--fields",
            "points.delta_db,points.dbfs,points.reference.dbfs",
        ],
    );
    assert!(multi["points.delta_db"][0].as_f64().unwrap().abs() < 1e-5);
    assert!(multi["points.delta_db"][1].is_null());
    assert!(
        multi["points.reference.dbfs"][1]
            .as_f64()
            .is_none_or(|v| v < -120.)
    );
    assert!((multi["points.dbfs"][1].as_f64().unwrap() + 20.).abs() < 0.01);
    let single = run(
        d,
        &[
            "analyze",
            "spectrum",
            "dry.wav",
            "--against",
            "wet.wav",
            "--hz",
            "15000",
            "--fields",
            "delta_db",
        ],
    );
    assert_eq!(single.get("delta_db"), Some(&Value::Null));
    let cut = run(
        d,
        &[
            "analyze",
            "compare",
            "wet.wav",
            "dry.wav",
            "--hz",
            "15000",
            "--fields",
            "points,detail.loss",
        ],
    );
    assert_eq!(cut["points"][0]["delta_upper_bound"], true);
    assert_eq!(cut["detail.loss"]["delta_upper_bound"], true);
    assert!(cut["points"][0]["delta_db"].as_f64().unwrap() < -139.);
}

#[test]
fn silence_and_subnormals_cannot_flatten_the_level_axis() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    for tail in [0., 1e-36] {
        wav(&d.join("rest.wav"), |i| match i {
            0..24000 => tone(i, 1875., -6.),
            24000..48000 => tone(i, 1875., -46.),
            _ => tail,
        });
        let result = run(
            d,
            &[
                "analyze",
                "rest.wav",
                "--plot",
                "rest.png",
                "--at",
                "1.95",
                "--fields",
                "momentary_lufs,points.0.momentary_lufs",
            ],
        );
        assert_eq!(result["momentary_lufs"].is_null(), tail == 0.);
        assert_eq!(result["points.0.momentary_lufs"], result["momentary_lufs"]);
        let pixels = Pixmap::load_png(d.join("rest.png")).unwrap();
        let peak_y = |x: u32| {
            (834..1274)
                .find(|&y| {
                    let p = pixels.pixel(x * 2, y).unwrap();
                    p.red() > 125 && p.green() > 135 && p.blue() > 150
                })
                .expect("missing sample peak")
        };
        let jump = peak_y(468) - peak_y(201);
        assert!(
            (132..=216).contains(&jump),
            "tail {tail} shifted a 40 dB step to {jump} pixels"
        );
    }
}

#[test]
fn summaries_preserve_measurements_and_small_nonzero_values() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    wav(&d.join("quiet.wav"), |_| -1.23456789123e-8);
    let summary = run(d, &["analyze", "quiet.wav"]);
    let fields = run(
        d,
        &["analyze", "quiet.wav", "--fields", "dc,rms_dbfs,peak_dbfs"],
    );
    for key in ["dc", "rms_dbfs", "peak_dbfs"] {
        assert!(fields[key].is_number());
        assert_eq!(summary[key], fields[key]);
    }
    let out = Command::new(env!("CARGO_BIN_EXE_mud"))
        .current_dir(d)
        .args(["analyze", "quiet.wav"])
        .output()
        .unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("DC -1.235e-8"), "{text}");
}

#[test]
fn default_meter_summaries_fit_without_losing_timing_or_energy() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    run(
        d,
        &[
            "render",
            "generate",
            "demo",
            "--seconds",
            "10",
            "--out",
            "take.wav",
        ],
    );
    for args in [
        &["analyze", "take.wav"][..],
        &["analyze", "take.wav", "--at", "0.3,1,3.45"],
        &["analyze", "spectrum", "take.wav", "--channel", "stereo"],
        &["analyze", "spectrogram", "take.wav"],
        &["analyze", "spectrogram", "take.wav", "--hop", "1700"],
    ] {
        let data = run(d, args);
        assert!(data.get("truncated").is_none(), "{args:?} {data}");
        assert_eq!(data["sample_rate"], 48000);
        match args[1] {
            "take.wav" if args.len() > 2 => assert_eq!(data["points"].as_array().unwrap().len(), 3),
            "take.wav" => {
                assert!(data["history"]["loudest_momentary"]["lufs"].is_number());
                assert!(data["true_peak_dbtp"].is_number());
                assert!(data["dynamics"]["warnings"].is_array());
            }
            "spectrum" => assert!(data["summary"]["peaks"][1]["hz"].is_number()),
            _ => {
                for key in [
                    "gap_frames",
                    "unused_tail_frames",
                    "hop_seconds",
                    "first_center_s",
                    "source_frames",
                ] {
                    assert!(data[key].is_number(), "{key}");
                }
                let rows = data["summary"]["slice_s_hz_dbfs"].as_array().unwrap();
                assert_eq!(rows.len(), 8);
                let full = run(d, &[args, &["--fields", "summary.slices.2"]].concat());
                for (i, key) in ["start_s", "dominant_hz", "rms_dbfs"].iter().enumerate() {
                    assert_eq!(rows[2][i], full["summary.slices.2"][key]);
                }
            }
        }
    }
}

#[test]
fn response_keeps_isolated_bins_and_never_joins_across_nulls() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    fs::write(
        d.join("Even.mud"),
        r#"plugin Even "Even" {
        buffer memory = 200ms;
        process {
            let delayed = read(memory, 32ms);
            write(memory,input);
            output = 0.5*(input+delayed);
        }
    }"#,
    )
    .unwrap();
    // Exactly 512 samples of delay. X[k](1+(-1)^k)/2 has zeros at odd k.
    let args = [
        "analyze", "response", "Even.mud", "--rate", "16000", "--fft", "1024", "--plot",
    ];
    let actual = run(d, &[&args[..], &["comb.svg", "--full"]].concat());
    for key in ["magnitude_db", "phase_deg", "group_delay_samples"] {
        for (k, v) in actual[key].as_array().unwrap().iter().enumerate() {
            if k % 2 == 0 {
                let expected = if key == "group_delay_samples" {
                    256.
                } else {
                    0.
                };
                assert!((v.as_f64().unwrap() - expected).abs() < 0.001);
            } else {
                assert!(v.is_null());
            }
        }
    }
    let svg = fs::read_to_string(d.join("comb.svg")).unwrap();
    assert!(!svg.contains("257 of 513 bins"));
    assert_eq!(svg.matches("h.01").count(), 257 * 3);
    run(d, &[&args[..], &["comb.png"]].concat());
    let png = Pixmap::load_png(d.join("comb.png")).unwrap();
    // The low-frequency points are several pixels apart. Require actual
    // visible dots, with no continuation through the first null.
    for top in [44u32, 266, 488] {
        let colored = |x: u32| {
            (top..top + 156).any(|y| {
                let p = png.pixel(x * 2, y * 2).unwrap();
                p.red().abs_diff(p.blue()) > 75
            })
        };
        assert!((145..235).any(colored));
        assert!(!(143..164).any(colored));
    }
}

#[test]
fn partials_above_the_requested_carrier_retain_their_real_levels() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    wav(&d.join("weak.wav"), |i| {
        tone(i, 375., -60.) + 0.2 * tone(i, 750., 0.) + 0.05 * tone(i, 1875., 0.)
    });
    let levels = run(
        d,
        &[
            "analyze",
            "harmonics",
            "weak.wav",
            "--freq",
            "375",
            "--plot",
            "weak.svg",
            "--full",
        ],
    );
    let svg = fs::read_to_string(d.join("weak.svg")).unwrap();
    assert!(svg.contains(">60</text>"));
    for (k, db) in [(2, 46.0206), (5, 33.9794)] {
        let measured = levels["harmonics"][k - 1]["dbc"].as_f64().unwrap();
        assert!((measured - db).abs() < 0.001);
        assert!(!svg.contains("Strongest fitted partials"));
        let header = &svg;
        assert!(header.contains(&format!(">H{k}</text>")));
        assert!(header.contains(&format!(
            "cy=\"{:.2}\"",
            48. + 416. * (60. - measured) / 210.
        )));
    }
}

#[test]
fn dot_projections_never_suppress_a_saved_report_or_plot() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    wav(&d.join("signal.wav"), |i| tone(i, 937.5, -6.));
    fs::write(
        d.join("Pair.mud"),
        r#"plugin Pair "Pair" { process { output = 0.5 * input; } }"#,
    )
    .unwrap();
    let info = run(
        d,
        &[
            "render",
            "Pair.mud",
            "--input",
            "signal.wav",
            "--out",
            "copy.wav",
            "--save",
            "copy.json",
            "--fields",
            "faults",
        ],
    );
    assert_eq!(info["faults"], 0);
    let report: Value = serde_json::from_slice(&fs::read(d.join("copy.json")).unwrap()).unwrap();
    assert!(report["metrics"]["dynamics"]["timeline"].is_array());
    assert!(report["metrics"]["true_peak_dbtp"].is_number());
    let output = run(d, &["analyze", "copy.wav", "--at", "0.6"]);
    assert_eq!(output["points"].as_array().unwrap().len(), 1);
    let selective = run(
        d,
        &[
            "analyze",
            "copy.wav",
            "--fields",
            "peak",
            "--save",
            "levels.json",
            "--plot",
            "levels.svg",
        ],
    );
    let full: Value = serde_json::from_slice(&fs::read(d.join("levels.json")).unwrap()).unwrap();
    assert_eq!(selective["peak"], full["peak"]);
    assert!(full["history"]["rows"][20]["momentary_lufs"].is_number());
    assert_eq!(full["lufs"], report["metrics"]["lufs"]);
    assert!(fs::metadata(d.join("levels.svg")).unwrap().len() > 1000);
    let fast = run(
        d,
        &[
            "render",
            "Pair.mud",
            "--input",
            "signal.wav",
            "--out",
            "focused.wav",
            "--fields",
            "metrics.peak,metrics.lufs",
        ],
    );
    assert_eq!(fast["metrics.lufs"], full["lufs"]);
    assert_eq!(fast["metrics.peak"], full["peak"]);
    assert_eq!(
        fs::read(d.join("copy.wav")).unwrap(),
        fs::read(d.join("focused.wav")).unwrap()
    );
}

#[test]
fn adaptive_map_separates_bass_notes_and_short_high_frequency_bursts() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    wav(&d.join("detail.wav"), |i| {
        let burst = if (48000..48240).contains(&i) || (48960..49200).contains(&i) {
            tone(i, 15000., -8.)
        } else {
            0.
        };
        tone(i, 92., -12.) + tone(i, 108., -12.) + burst
    });
    let args = [
        "analyze",
        "spectrogram",
        "detail.wav",
        "--channel",
        "stereo",
        "--at",
        "0.25,1",
        "--hz",
        "100,15000",
        "--fields",
        "points.dbfs",
    ];
    let raw = run(d, &args);
    let with = run(d, &[&args[..], &["--plot", "detail.png"]].concat());
    assert_eq!(raw["points.dbfs"], with["points.dbfs"]);
    let png = Pixmap::load_png(d.join("detail.png")).unwrap();
    let reading = |s: f64, hz: f64| {
        let x = 198 + (s * 1050.).round() as u32;
        // Read the pixel containing the frequency. A three-pixel maximum
        // would include the shoulders of the neighboring bass notes.
        let y = (1136. - 1080. * (hz / 550.).ln_1p() / (24000f64 / 550.).ln_1p()).floor() as u32;
        png.pixel(x, y).unwrap().green()
    };
    for hz in [92., 108.] {
        assert!(reading(0.5, hz) > 170);
    }
    assert!(reading(0.5, 100.) < 110);
    for t in [1.002, 1.022] {
        assert!(reading(t, 15000.) > 170);
    }
    assert!(reading(1.012, 15000.) < 50);
    assert!(fs::metadata(d.join("detail.png")).unwrap().len() < 4 * 1024 * 1024);
}

#[test]
fn spectrogram_marks_single_sample_edges_even_between_fft_windows() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let mut writer = hound::WavWriter::create(
        d.join("edges.wav"),
        hound::WavSpec {
            channels: 2,
            sample_rate: 48000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )
    .unwrap();
    let frame = 48_123;
    for i in 0..96_000 {
        let vowel = tone(i, 320., -9.) as f32;
        writer.write_sample(vowel).unwrap();
        writer
            .write_sample(vowel + if i == frame { 0.015 } else { 0. })
            .unwrap();
    }
    writer.finalize().unwrap();
    let args = [
        "analyze",
        "spectrogram",
        "edges.wav",
        "--fft",
        "256",
        "--hop",
        "4096",
        "--plot",
        "edges.png",
    ];
    let report = run(d, &[&args[..], &["--channel", "stereo"]].concat());
    let edge = &report["edge"];
    assert_eq!(edge["marked"], true);
    assert_eq!(edge["frame"], frame);
    assert_eq!(edge["time_s"], frame as f64 / 48000.);
    assert_eq!(edge["channel"], "right");
    let png = Pixmap::load_png(d.join("edges.png")).unwrap();
    let x = 198 + frame as u32 * 2100 / 96000;
    let mark = png.pixel(x, 16).unwrap();
    assert!(mark.red() > 220 && mark.blue() < 150);
    let left = run(d, &args);
    assert!(left["edge"].is_null() || left["edge"]["marked"] == false);
    assert!(
        Pixmap::load_png(d.join("edges.png"))
            .unwrap()
            .pixel(x, 16)
            .unwrap()
            .red()
            < 100
    );
}
