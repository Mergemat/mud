//! Exercise the visible scale and the underlying measurement independently.
mod common;
use common::{json_output as run, ok};
use resvg::tiny_skia::Pixmap;
use serde_json::{Value, json};
use std::{fs, path::Path};
fn tone(dir: &Path, name: &str, seconds: &str, amp: &str) {
    ok(
        dir,
        &[
            "render",
            "generate",
            "sine",
            "--rate",
            "48000",
            "--freq",
            "750",
            "--amp",
            amp,
            "--seconds",
            seconds,
            "--out",
            name,
        ],
    );
}

#[test]
fn display_limits_do_not_change_points_or_edges_and_show_absolute_times() {
    let root = tempfile::tempdir().unwrap();
    let d = root.path();
    tone(d, "a.wav", "1", "0.01");
    let args = [
        "analyze",
        "spectrogram",
        "a.wav",
        "--window",
        "0.25..0.75",
        "--fft",
        "2048",
        "--channel",
        "stereo",
        "--at",
        "0.25",
        "--hz",
        "750",
        "--fields",
        "points,region,edge",
    ];
    let mut baseline = None;
    for (name, db) in [
        ("dark.png", "-30..0"),
        ("bright.png", "-90..-50"),
        ("detail.svg", "-85..-15"),
    ] {
        let report = ok(
            d,
            &[
                args.as_slice(),
                &["--band", "650..850", "--db", db, "--plot", name],
            ]
            .concat(),
        );
        assert_eq!(report["region"], json!({"start_s":0.25,"end_s":0.75}));
        assert!(
            (report["points"][0]["dbfs"].as_f64().unwrap() + 40.).abs() < 0.02,
            "{report}"
        );
        assert_eq!(baseline.get_or_insert(report.clone()), &report);
    }
    let peak = |name: &str| {
        let pix = Pixmap::load_png(d.join(name)).unwrap();
        (56..1136)
            .map(|y| pix.pixel(1248, y).unwrap().red())
            .max()
            .unwrap()
    };
    assert!(peak("bright.png") > 230 && peak("dark.png") < 15);
    let svg = fs::read_to_string(d.join("detail.svg")).unwrap();
    for label in ["650", "850", "-85", "-15", "0.2500s", "0.7500s"] {
        assert!(svg.contains(&format!(">{label}</text>")), "{label}");
    }
}

#[test]
fn offscreen_tones_do_not_pile_up_at_zoom_boundaries() {
    let root = tempfile::tempdir().unwrap();
    let d = root.path();
    tone(d, "a.wav", "1", "0.9");
    for extra in [&["--fft", "2048"][..], &[]] {
        ok(
            d,
            &[
                &[
                    "analyze",
                    "spectrogram",
                    "a.wav",
                    "--band",
                    "1500..2500",
                    "--db=-60..0",
                    "--plot",
                    "band.png",
                ][..],
                extra,
            ]
            .concat(),
        );
        let pix = Pixmap::load_png(d.join("band.png")).unwrap();
        for y in 56..1136 {
            assert!(
                pix.pixel(1248, y).unwrap().red() < 20,
                "off-band energy at row {y}"
            );
        }
    }
}

#[test]
fn linked_html_embeds_maps_and_uses_one_scale_for_both_tracks() {
    let root = tempfile::tempdir().unwrap();
    let d = root.path();
    tone(d, "soft.wav", "1", "0.01");
    tone(d, "loud&warm.wav", "0.7", "0.9");
    let args = [
        "analyze",
        "spectrogram",
        "soft.wav",
        "--against",
        "loud&warm.wav",
        "--plot",
        "linked.html",
    ];
    assert!(!run(d, &args).status.success());
    assert!(!d.join("linked.html").exists());
    for extra in [&["--fft", "1024", "--hop", "2048"][..], &[]] {
        ok(
            d,
            &[
                args.as_slice(),
                &[
                    "--window",
                    "0.1..0.6",
                    "--channel",
                    "stereo",
                    "--band",
                    "300..900",
                ],
                extra,
            ]
            .concat(),
        );
        let html = fs::read_to_string(d.join("linked.html")).unwrap();
        assert!(!html.contains("file://"));
        let info: Value = serde_json::from_str(
            html.split_once("type=\"application/json\">")
                .unwrap()
                .1
                .split_once("</script>")
                .unwrap()
                .0,
        )
        .unwrap();
        assert_eq!(info["start"], 0.1);
        assert_eq!(info["duration"], 0.5);
        assert_eq!(info["band"], json!([300., 900.]));
        assert_eq!(info["db"], json!([-100., 0.]));
        assert_eq!(info["panels"][1]["name"], "loud&warm.wav");
        assert_ne!(info["panels"][0]["pixels"], info["panels"][1]["pixels"]);
        for panel in info["panels"].as_array().unwrap() {
            assert_eq!(
                panel["covered"].as_array().unwrap().contains(&json!(false)),
                !extra.is_empty()
            );
        }
    }
}

#[test]
fn bad_display_ranges_fail_cleanly() {
    let root = tempfile::tempdir().unwrap();
    let d = root.path();
    tone(d, "a.wav", "0.1", "0.1");
    for (key, value) in [
        ("--db", "-40..-80"),
        ("--db", "NaN..0"),
        ("--band", "0..24001"),
        ("--band", "100..100"),
        ("--band", "-10..100"),
    ] {
        let args = ["analyze", "spectrogram", "a.wav", key, value];
        assert!(!run(d, &args).status.success());
        assert!(
            !run(d, &[args.as_slice(), &["--plot", "bad.svg"]].concat())
                .status
                .success()
        );
        assert!(!d.join("bad.svg").exists());
    }
}

#[test]
fn native_pair_shares_levels_and_preserves_the_first_measurement() {
    let root = tempfile::tempdir().unwrap();
    let d = root.path();
    tone(d, "a.wav", "0.6", "0.01");
    tone(d, "b&c.wav", "0.6", "0.9");
    let args = [
        "analyze",
        "spectrogram",
        "a.wav",
        "--channel",
        "stereo",
        "--window",
        "0.1..0.5",
        "--at",
        "0.2",
        "--hz",
        "750",
        "--fields",
        "points,edge",
    ];
    let single = ok(d, &[args.as_slice(), &["--plot", "solo.png"]].concat());
    let both = [args.as_slice(), &["--against", "b&c.wav"]].concat();
    let pair = ok(d, &[&both[..], &["--plot", "pair.png"]].concat());
    assert_eq!(single, pair);
    let pix = Pixmap::load_png(d.join("pair.png")).unwrap();
    let green = |top: u32| {
        (top..top + 812)
            .map(|y| pix.pixel(1248, y).unwrap().green())
            .max()
            .unwrap()
    };
    assert!(green(152) < 120 && green(1188) > 220);
    ok(
        d,
        &[
            &both[..],
            &["--fft", "1024", "--hop", "2048", "--plot", "pair.svg"],
        ]
        .concat(),
    );
    let svg = fs::read_to_string(d.join("pair.svg")).unwrap();
    assert!(svg.contains(">a.wav<") && svg.contains(">b&amp;c.wav<"));
    assert_eq!(svg.matches(">0.1000s<").count(), 2);
    assert_eq!(svg.matches(">dBFS<").count(), 1);
    assert_eq!(svg.matches("id=\"gap\"").count(), 1);
    assert_eq!(svg.matches("<image ").count(), 2);
    let source = fs::read(d.join("b&c.wav")).unwrap();
    assert!(
        !run(d, &[&both[..], &["--plot", "b&c.wav"]].concat())
            .status
            .success()
    );
    assert_eq!(source, fs::read(d.join("b&c.wav")).unwrap());
}

#[test]
fn zoom_does_not_create_attacks_at_the_selection_edges() {
    let root = tempfile::tempdir().unwrap();
    let d = root.path();
    tone(d, "steady.wav", "1", "0.8");
    // Both cuts are at a peak of the 750 Hz wave. A zero-padded selection
    // produces two broadband impulses, even though the source is stationary.
    let args = [
        "analyze",
        "spectrogram",
        "steady.wav",
        "--window",
        "0.250333333..0.350333333",
        "--plot",
        "steady.png",
        "--db=-80..0",
        "--band",
        "400..1400",
    ];
    ok(d, &args);
    let image = Pixmap::load_png(d.join("steady.png")).unwrap();
    for x in [198, 199, 1248, 2296, 2297] {
        // Frequencies above 1 kHz stay dark across the entire selection.
        assert!(
            (56..260).all(|y| image.pixel(x, y).unwrap().red() < 10),
            "spurious energy at {x}"
        );
        assert!(
            (260..1136).any(|y| image.pixel(x, y).unwrap().green() > 210),
            "missing tone at {x}"
        );
    }
}

#[test]
fn difference_uses_common_physical_axes_and_excludes_phase() {
    let root = tempfile::tempdir().unwrap();
    let d = root.path();
    for (name, rate, amp) in [
        ("a.wav", 44100, 0.7),
        ("inverse.wav", 44100, -0.7),
        ("b.wav", 48000, 0.7),
        ("quiet.wav", 48000, 0.1),
    ] {
        let mut w = hound::WavWriter::create(
            d.join(name),
            hound::WavSpec {
                channels: 1,
                sample_rate: rate,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        for i in 0..rate / 2 {
            w.write_sample(
                (amp * (std::f64::consts::TAU * 870. * i as f64 / rate as f64).sin()) as f32,
            )
            .unwrap();
        }
        w.finalize().unwrap();
    }
    let plot = |a: &str, b: &str| {
        ok(
            d,
            &[
                "analyze",
                "spectrogram",
                a,
                "--against",
                b,
                "--diff",
                "--window",
                "0.15..0.35",
                "--band",
                "700..1100",
                "--db=-60..0",
                "--plot",
                "change.png",
            ],
        );
        let image = Pixmap::load_png(d.join("change.png")).unwrap();
        let mut max = [0, 0];
        for y in 2310..3122 {
            let p = image.pixel(1248, y).unwrap();
            max[0] = max[0].max(p.red());
            max[1] = max[1].max(p.blue());
        }
        max
    };
    assert_eq!(plot("a.wav", "inverse.wav"), [3, 18]);
    let same = plot("a.wav", "b.wav");
    assert!(
        same[0] < 30 && same[1] < 45,
        "false mixed-rate difference {same:?}"
    );
    let loss = plot("a.wav", "quiet.wav");
    let rise = plot("quiet.wav", "a.wav");
    assert!(
        loss[1] > 190 && loss[0] < 90 && rise[0] > 190 && rise[1] < 90,
        "{loss:?} {rise:?}"
    );
    for invalid in [
        &["--diff"][..],
        &["--against", "b.wav", "--fft", "1024"],
        &["--against", "b.wav", "--band", "500..23000"],
    ] {
        assert!(
            !run(
                d,
                &[
                    &["analyze", "spectrogram", "a.wav", "--plot", "bad.png"][..],
                    invalid
                ]
                .concat()
            )
            .status
            .success()
        );
    }
}
