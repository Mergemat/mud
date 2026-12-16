//! One real stereo fixture, two gain changes, multiple time and frequency selections.
use serde_json::{Value, json};
use std::path::Path;
use std::process::Command;

fn call(dir: &Path, args: &[&str], success: bool) -> Value {
    let r = Command::new(env!("CARGO_BIN_EXE_wave"))
        .current_dir(dir)
        .args(["--json", "--full"])
        .args(args)
        .output()
        .unwrap();
    assert_eq!(
        r.status.success(),
        success,
        "{args:?}: {} {}",
        String::from_utf8_lossy(&r.stdout),
        String::from_utf8_lossy(&r.stderr)
    );
    let v: Value = serde_json::from_slice(if success { &r.stdout } else { &r.stderr }).unwrap();
    if success { v } else { v["error"].clone() }
}

const PATCH: &str = r#"plugin Pair "Bpst" {
    param width: Float = 0.5 in 0..2;
    process {
        let mid = (input + other)*0.5;
        let side = (input - other)*0.5;
        output = mid + side * width;
    }
}"#;

#[test]
fn wav_checks_match_the_cli_comparison_at_each_window_and_channel() {
    let temp = tempfile::tempdir().unwrap();
    let d = temp.path();
    std::fs::write(d.join("Pair.wave"), PATCH).unwrap();
    std::fs::create_dir_all(d.join("checks/audio")).unwrap();
    let dry = "checks/audio/mix.wav";
    call(
        d,
        &[
            "generate",
            "stereo-noise",
            "--out",
            dry,
            "--rate",
            "44100",
            "--seconds",
            ".5",
        ],
        true,
    );
    let mut suite = json!([{"name":"image", "input":"audio/mix.wav", "rate":44100, "fft":1024,
        "at":["0.25:width=1"], "expect":{"faults":[0,0]}, "bands":[{"hz":[8000,18000],"gain_db":[-1,-0.8]}],
        "windows":[
            {"start":0.01, "end":0.175, "bands":[
                {"hz":[8000,18000],"channel":"mid","gain_db":[-0.00001,0.00001]},
                {"hz":[100,4000],"channel":"side","gain_db":[-6.021,-6.02]},
                {"hz":[8000,18000],"channel":"side","gain_db":[-6.021,-6.02]}]},
            {"start":0.3, "end":0.48, "expect":{"frames":[7938,7938]}, "bands":[
                {"hz":[100,4000],"channel":"right","gain_db":[-0.00001,0.00001]},
                {"hz":[8000,18000],"channel":"left","gain_db":[-0.00001,0.00001]}]}
        ]},{"name":"other","input":"unrelated-missing.wav","expect":{"peak":[0,1]}}]);
    let save = |v: &Value| std::fs::write(d.join("checks/audio.json"), v.to_string()).unwrap();
    save(&suite);
    let run = |file: &str, success| {
        call(
            d,
            &[
                "test",
                "Pair.wave",
                "--suite",
                "checks/audio.json",
                "--case",
                "image",
                "--out",
                file,
            ],
            success,
        )
    };
    let results = run("wet.wav", true);
    let actual = &results["cases"][0];
    assert_eq!(actual["fft"], 1024);
    let expected = call(
        d,
        &[
            "compare",
            dry,
            "wet.wav",
            "--fft",
            "1024",
            "--bands",
            "8000..18000,100..4000",
            "--window",
            ".01..0.175",
            "--window",
            ".30..0.48",
        ],
        true,
    );
    let rows = &expected["bands"];
    for (w, k, index, ch) in [
        (0, 0, 0, "mid"),
        (0, 1, 2, "side"),
        (0, 2, 0, "side"),
        (1, 0, 3, "right"),
        (1, 1, 1, "left"),
    ] {
        let b = &actual["windows"][w]["bands"][k];
        assert_eq!(b["channel"], ch);
        assert_eq!(b["gain_db"], rows[index][format!("{ch}_gain_db")]);
        assert_eq!(
            actual["windows"][w]["start_frame"],
            rows[index]["start_frame"]
        );
    }
    assert_eq!(actual["windows"][0]["end_frame"], 7718);
    assert_eq!(actual["bands"][0]["channel"], "stereo");
    assert_eq!(
        actual["bands"][0]["gain_db"],
        call(
            d,
            &[
                "compare",
                dry,
                "wet.wav",
                "--fft",
                "1024",
                "--bands",
                "8000..18000"
            ],
            true
        )["bands"][0]["gain_db"]
    );
    let before = std::fs::read(d.join(dry)).unwrap();
    assert!(
        run(dry, false)["message"]
            .as_str()
            .unwrap()
            .contains("overwrite")
    );
    assert_eq!(std::fs::read(d.join(dry)).unwrap(), before);
    suite[0]["windows"][0]["bands"][1]["gain_db"] = json!([-1., 1.]);
    save(&suite);
    let r = run("failed.wav", false);
    let reason = r["message"].as_str().unwrap();
    assert!(
        reason.contains("100..4000 Hz side_gain_db")
            && reason.contains("441..7718")
            && reason.contains("-6.02"),
        "{reason}"
    );
    assert!(!d.join("failed.wav").exists());
}

#[test]
fn unsupported_or_silent_inputs_cannot_satisfy_a_gain_check() {
    let temp = tempfile::tempdir().unwrap();
    let d = temp.path();
    std::fs::write(d.join("Pair.wave"), PATCH).unwrap();
    let band = json!({"hz":[2000,4000],"gain_db":[-100,100]});
    let run = |case: Value, reason: &str| {
        std::fs::write(d.join("Pair.test.json"), json!([case]).to_string()).unwrap();
        let r = call(d, &["test", "Pair.wave", "--case", "bad"], false);
        assert!(r["message"].as_str().unwrap().contains(reason), "{r}");
    };
    run(
        json!({"name":"bad","signal":"silence","bands":[band]}),
        "undefined",
    );
    run(
        json!({"name":"bad","signal":"noise","bands":[{"hz":[2000,4000],"channel":"side","gain_db":[-100,100]}]}),
        "side_gain_db at frames",
    );
    run(
        json!({"name":"bad","signal":"stereo-noise","set":["width=0"],"bands":[{"hz":[100,200],"channel":"side","gain_db":[-200,0]}]}),
        "side_gain_db at frames",
    );
    run(
        json!({"name":"bad","signal":"demo","bands":[{"hz":[4000,2000],"gain_db":[-1,1]}]}),
        "invalid",
    );
    run(
        json!({"name":"bad","signal":"noise","bands":[{"hz":[2000,4000],"gain_db":[1,-1]}]}),
        "lower bound",
    );
    run(
        json!({"name":"bad","signal":"noise","rate":8000,"bands":[{"hz":[0,20000],"gain_db":[-100,1]}]}),
        "4000",
    );
    run(
        json!({"name":"bad","signal":"noise","fft":24,"bands":[band]}),
        "power",
    );
    run(
        json!({"name":"bad","signal":"noise","fft":512,"expect":{"faults":[0,0]}}),
        "requires bands",
    );
    let many: Vec<_> = (0..17)
        .map(|i| json!({"hz":[i,200],"gain_db":[-1,1]}))
        .collect();
    run(
        json!({"name":"bad","signal":"noise","bands":many}),
        "16 distinct",
    );
    call(d, &["generate", "sine", "--out", "tone.wav"], true);
    for (extra, why) in [
        (json!({"signal":"noise"}), "exactly one"),
        (json!({"amp":1}), "generated"),
        (json!({"rate":96000}), "match input"),
        (json!({"input":d.join("tone.wav")}), "relative"),
    ] {
        let mut case = json!({"name":"bad","input":"tone.wav","bands":[band]});
        case.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        run(case, why);
    }
    std::fs::create_dir(d.join("nested")).unwrap();
    std::fs::write(d.join("nested/Pair.wave"), PATCH).unwrap();
    std::fs::write(
        d.join("nested/Pair.test.json"),
        json!([{"name":"bad","input":"../tone.wav","bands":[band]}]).to_string(),
    )
    .unwrap();
    let bad = call(d, &["test", "nested/Pair.wave", "--case", "bad"], false);
    assert!(
        bad["message"]
            .as_str()
            .unwrap()
            .contains("inside the suite directory")
    );
}

#[test]
fn outside_power_matches_numpy_and_includes_the_exact_upper_edge() {
    let temp = tempfile::tempdir().unwrap();
    let d = temp.path();
    std::fs::write(d.join("Pair.wave"), PATCH).unwrap();
    let suite = json!([{
        "name":"tone", "signal":"sine", "freq":440, "rate":48000, "amp":0.5, "seconds":0.8,
        "windows":[{"start":0.1, "end":0.34, "bands":[
            {"hz":[380,500], "outside_db":[-120,-28]},
            {"hz":[380,499.99], "outside_db":[-120,-28]},
            {"hz":[0,24000], "outside_db":[-300,-300]}
        ]}]
    }]);
    std::fs::write(d.join("Pair.test.json"), suite.to_string()).unwrap();
    let result = call(d, &["test", "Pair.wave", "--case", "tone"], true);
    let case = &result["cases"][0];
    let w = &case["windows"][0];
    assert!(case.get("fft").is_none());
    assert_eq!(w["start_frame"], 4800);
    assert_eq!(w["end_frame"], 16320);
    // NumPy float64 hanning + rfft on the generated f32 WAV. Compute
    // k * rate / N in that order: bin 120 is exactly 500 Hz.
    for (k, db) in [-74.12827339829789, -73.41480268052293]
        .into_iter()
        .enumerate()
    {
        let row = &w["bands"][k];
        assert_eq!(row["channel"], "stereo");
        assert_eq!(row["fft_size"], 11520);
        assert_eq!(row["bin_hz"], 48000. / 11520.);
        assert_eq!(row["outside_db_upper_bound"], false);
        assert!(
            (row["outside_db"].as_f64().unwrap() - db).abs() < 1e-6,
            "{row}"
        );
        assert!((row["outside_fraction"].as_f64().unwrap() - 10f64.powf(db / 10.)).abs() < 1e-14);
        assert!(row.get("gain_db").is_none());
    }
    let zero = &w["bands"][2];
    assert_eq!(zero["outside_fraction"], 0.);
    assert_eq!(zero["outside_db"], -300.);
    assert_eq!(zero["outside_db_upper_bound"], true);
}

#[test]
fn outside_power_finds_automation_on_silent_input_and_names_the_failing_window() {
    let temp = tempfile::tempdir().unwrap();
    let d = temp.path();
    std::fs::write(
        d.join("Tone.wave"),
        r#"plugin Tone "Tphs" {
        param pitch: Hz = 440Hz in 100Hz..1200Hz smooth 30ms;
        process { output = 0.5 * sin(tau * phasor(pitch)); }
    }"#,
    )
    .unwrap();
    let mut suite = json!([{
        "name":"pitch", "signal":"silence", "rate":48000, "seconds":0.8,
        "at":["0.45:pitch=660","0.52:pitch=440"],
        "windows":[
            {"start":0.1,"end":0.34,"bands":[{"hz":[380,500],"outside_db":[-120,-28]}]},
            {"start":0.34,"end":0.58,"bands":[{"hz":[380,500],"outside_db":[-3,-2]}]}
        ]
    }]);
    let save = |suite: &Value| std::fs::write(d.join("Tone.test.json"), suite.to_string()).unwrap();
    save(&suite);
    let run = ["test", "Tone.wave", "--case", "pitch"];
    let result = call(d, &run, true);
    let windows = &result["cases"][0]["windows"];
    let level = |i: usize| windows[i]["bands"][0]["outside_db"].as_f64().unwrap();
    assert!(level(0) < -70. && level(1) > -3.);
    suite[0]["windows"][1]["bands"][0]["outside_db"] = json!([-120, -28]);
    save(&suite);
    let fail = call(
        d,
        &[
            "test",
            "Tone.wave",
            "--case",
            "pitch",
            "--budget",
            "256",
            "--out",
            "bad.wav",
        ],
        false,
    );
    let reason = fail["message"].as_str().unwrap();
    for detail in [
        "pitch",
        "380..500 Hz",
        "stereo outside_db",
        "16320..27840",
        "-2.90",
        "-120..-28",
    ] {
        assert!(reason.contains(detail), "{reason}");
    }
    assert!(json!({"ok":false,"error":fail}).to_string().len() < 256);
    assert!(!d.join("bad.wav").exists());
}

// A slow direct DFT of time-domain channel projections. The production
// calculation instead packs both channels into one complex transform.
fn outside_dft(samples: &[[f64; 2]], channel: &str) -> f64 {
    use std::f64::consts::TAU;
    let n = samples.len();
    let mut total = 0.;
    let mut outside = 0.;
    for k in 0..=n / 2 {
        let component = |id: &str| {
            let (mut re, mut im) = (0., 0.);
            for (i, &[l, r]) in samples.iter().enumerate() {
                let x = match id {
                    "left" => l,
                    "right" => r,
                    "mid" => (l + r) / 2.,
                    "side" => (l - r) / 2.,
                    _ => unreachable!(),
                };
                let y = x * (0.5 - 0.5 * (TAU * i as f64 / (n - 1) as f64).cos());
                let phase = TAU * (i * k) as f64 / n as f64;
                re += y * phase.cos();
                im -= y * phase.sin();
            }
            re * re + im * im
        };
        let p = if channel == "stereo" {
            component("left") + component("right")
        } else {
            component(channel)
        };
        total += p;
        let hz = (8000 * k) as f64 / n as f64;
        if !(500.0..=1500.0).contains(&hz) {
            outside += p;
        }
    }
    10. * (outside / total).log10()
}

#[test]
fn odd_and_even_windows_share_mixed_checks_in_order_across_all_channels() {
    use std::f64::consts::TAU;
    let temp = tempfile::tempdir().unwrap();
    let d = temp.path();
    std::fs::write(d.join("Pair.wave"), PATCH).unwrap();
    let mut wav = hound::WavWriter::create(
        d.join("stereo.wav"),
        hound::WavSpec {
            channels: 2,
            sample_rate: 8000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )
    .unwrap();
    // Opposite 1 kHz tone plus shared content, DC and Nyquist.
    for i in 0..128 {
        let x = TAU * i as f64 / 8000.;
        let tone = 0.25 * (1000. * x).sin();
        let both = 0.125 * (610. * x).cos();
        wav.write_sample((both + tone + 0.1) as f32).unwrap();
        wav.write_sample((both - tone + 0.2 * (4000. * x).cos()) as f32)
            .unwrap();
    }
    wav.finalize().unwrap();
    let channels = ["stereo", "left", "right", "mid", "side"];
    let mut checks = channels
        .map(|c| json!({"channel":c,"hz":[500,1500],"outside_db":[-120,0]}))
        .to_vec();
    checks.insert(2, json!({"hz":[500,1500],"gain_db":[-0.001,0.001]}));
    let suite = json!([{
        "name":"mix","input":"stereo.wav","fft":256,"set":["width=1"],
        "bands":checks,
        "windows":[{"start":0.0,"end":127./8000.,"bands":checks}]
    }]);
    std::fs::write(d.join("Pair.test.json"), suite.to_string()).unwrap();
    let result = call(
        d,
        &["test", "Pair.wave", "--case", "mix", "--out", "wet.wav"],
        true,
    );
    let mut wet = hound::WavReader::open(d.join("wet.wav")).unwrap();
    let samples = wet
        .samples::<f32>()
        .map(|x| x.unwrap() as f64)
        .collect::<Vec<_>>();
    let (samples, tail) = samples.as_chunks::<2>();
    assert!(tail.is_empty());
    let case = &result["cases"][0];
    assert_eq!(case["fft"], 256);
    for (n, rows) in [(128, &case["bands"]), (127, &case["windows"][0]["bands"])] {
        assert!(rows[2]["gain_db"].is_number());
        assert!(rows[2].get("outside_db").is_none());
        for (id, c) in [0, 1, 3, 4, 5].into_iter().zip(channels) {
            let row = &rows[id];
            assert_eq!(row["channel"], c);
            assert_eq!(row["fft_size"], n);
            let expected = outside_dft(&samples[..n], c);
            let actual = row["outside_db"].as_f64().unwrap();
            assert!(
                (actual - expected).abs() < 1e-9,
                "{n} / {c}: {actual} vs {expected}"
            );
        }
    }
}

#[test]
fn outside_power_rejects_unmeasurable_windows_and_ambiguous_specs() {
    let temp = tempfile::tempdir().unwrap();
    let d = temp.path();
    std::fs::write(d.join("Pair.wave"), PATCH).unwrap();
    let band = json!({"hz":[380,500],"outside_db":[-300,0]});
    for (change, reason) in [
        (
            json!({"signal":"silence"}),
            "output must reach -120 dBFS RMS",
        ),
        (json!({"amp":1e-7}), "output must reach -120 dBFS RMS"),
        (
            json!({"bands":[{"hz":[380,500],"channel":"side","outside_db":[-300,0]}]}),
            "side outside_db",
        ),
        (
            json!({"signal":"impulse"}),
            "no output power under the Hann window",
        ),
        (json!({"seconds":0.01}), "2 bin widths"),
        (json!({"seconds":0.0001}), "16..262144 frames"),
        (json!({"seconds":6}), "16..262144 frames"),
        (json!({"fft":4096}), "requires bands with gain_db"),
        (
            json!({"bands":[{"hz":[380,500],"outside_db":[-20,-30]}]}),
            "outside_db lower bound",
        ),
        (
            json!({"bands":[{"hz":[380,500],"outside_db":[-300,0],"gain_db":[-1,1]}]}),
            "exactly one",
        ),
        (json!({"bands":[{"hz":[380,500]}]}), "exactly one"),
    ] {
        let mut spec = json!({"name":"bad","signal":"sine","freq":440,"seconds":0.24,"rate":48000,"bands":[band]});
        spec.as_object_mut()
            .unwrap()
            .extend(change.as_object().unwrap().clone());
        std::fs::write(d.join("Pair.test.json"), json!([spec]).to_string()).unwrap();
        let err = call(d, &["test", "Pair.wave", "--case", "bad"], false);
        assert!(
            err["message"].as_str().unwrap().contains(reason),
            "{change}: {err}"
        );
    }
}

#[test]
fn both_band_intervals_survive_the_default_json_and_text_budgets() {
    let temp = tempfile::tempdir().unwrap();
    let d = temp.path();
    std::fs::write(d.join("Pair.wave"), PATCH).unwrap();
    let suite = json!([{"name":"tone","signal":"sine","freq":440,"seconds":0.24,
        "bands":[{"hz":[380,500],"outside_db":[-300,-28]},{"hz":[320,530],"gain_db":[-0.05,0.05]}]}]);
    std::fs::write(d.join("Pair.test.json"), suite.to_string()).unwrap();
    let get = |args: &[&str]| {
        let o = Command::new(env!("CARGO_BIN_EXE_wave"))
            .current_dir(d)
            .args(["test", "Pair.wave", "--case", "tone"])
            .args(args)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8(o.stdout).unwrap()
    };
    let response = get(&["--json"]);
    let parsed: Value = serde_json::from_str(&response).unwrap();
    let bands = &parsed["cases"][0]["bands"];
    assert_eq!(bands[0]["hz"], json!([380., 500.]), "{response}");
    assert_eq!(bands[1]["hz"], json!([320., 530.]));
    let plain = get(&[]);
    assert!(
        plain.contains("380–500 Hz stereo outside -74.128 dB"),
        "{plain}"
    );
}
