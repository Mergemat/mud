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
