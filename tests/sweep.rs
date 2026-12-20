//! Exercise the native offline batch path with and without helper threads.
//! A one-condition sweep is the serial reference on every machine.
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

const PROCESSOR: &str = r#"plugin Memory "WMem" {
    oversample 2;
    param amount: Float = 0.5 in 0..4 smooth 3ms;
    param div: Float = 1 in 0..1;
    buffer past = 2ms;
    state smoothed = 0;
    process {
        let old = read(past, 1ms);
        write(past, input);
        smoothed = 0.7 * smoothed + 0.3 * old;
        output = (0.8 * input + 0.2 * smoothed) * amount * (bpm / 120) / div;
    }
}"#;

fn call(dir: &Path, args: &[&str], success: bool) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_mud"))
        .current_dir(dir)
        .args(["--full", "--json"])
        .args(args)
        .output()
        .unwrap();
    assert_eq!(
        out.status.success(),
        success,
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: Value =
        serde_json::from_slice(if success { &out.stdout } else { &out.stderr }).unwrap();
    assert_eq!(report["ok"], success);
    report
}

#[test]
fn parallel_rows_and_clips_match_fresh_serial_instances() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(dir.join("Memory.mud"), PROCESSOR).unwrap();
    let files = [("a.wav", "44100", "sine"), ("b.wav", "96000", "noise")];
    for (file, rate, signal) in files {
        call(
            dir,
            &[
                "generate",
                signal,
                "--seconds",
                "0.14",
                "--rate",
                rate,
                "--out",
                file,
            ],
            true,
        );
    }
    let presets = [
        json!({"name":"Silent","set":{"amount":0}}),
        json!({"name":"Hot","set":{"amount":4}}),
        json!({"name":"Default","set":{}}),
        json!({"name":"Recover","set":{"div":0}}),
        json!({"name":"Quiet","set":{"amount":0.03}}),
        json!({"name":"Hot again","set":{"amount":4}}),
        json!({"name":"Default again","set":{}}),
    ];
    fs::write(dir.join("bank.json"), serde_json::to_vec(&presets).unwrap()).unwrap();
    let common = [
        "sweep",
        "Memory.mud",
        "--bpm",
        "135.5",
        "--block",
        "73",
        "--tail",
        "0.009",
    ];
    let args = [
        common.as_slice(),
        &[
            "--input",
            "a.wav",
            "--input",
            "b.wav",
            "--presets",
            "bank.json",
            "--clips",
            "pairs",
        ],
    ]
    .concat();
    let batch = call(dir, &args, true);
    assert_eq!(batch["count"], 14);
    assert_eq!(batch["latency_samples"], 64);
    assert_eq!(batch["conditions_clipped"], 2);
    assert_eq!(batch["clipped_settings"], 4);
    assert_eq!(batch["inputs"][0]["rate"], 44100);
    assert_eq!(batch["inputs"][1]["rate"], 96000);
    let mut faults = 0;
    for (i, (file, _, _)) in files.iter().enumerate() {
        for (j, preset) in presets.iter().enumerate() {
            fs::write(dir.join("one.json"), serde_json::to_vec(&[preset]).unwrap()).unwrap();
            let reference = call(
                dir,
                &[
                    common.as_slice(),
                    &["--input", file, "--presets", "one.json", "--clips", "one"],
                ]
                .concat(),
                true,
            );
            let actual = &batch["rows"][i * presets.len() + j];
            let id = i + 1;
            let path = format!("pairs/{id:03}-{:03}.wav", j + 1);
            let mut row = reference["rows"][0].clone();
            row["source"] = json!(id);
            row["settings"] = json!(format!("#{id} {}", preset["name"].as_str().unwrap()));
            row["clip"]["path"] = json!(path);
            assert_eq!(actual, &row);
            let count = row["faults"].as_u64().unwrap();
            assert_eq!(count > 0, j == 3);
            faults += count;
            let expected = fs::read(dir.join("one/001-001.wav")).unwrap();
            assert!(
                expected == fs::read(dir.join(&path)).unwrap(),
                "A/B bytes differ: {path}"
            );
            fs::remove_dir_all(dir.join("one")).unwrap();
        }
    }
    assert_eq!(batch["faults"], faults);
    fs::remove_dir_all(dir.join("pairs")).unwrap();
    assert_eq!(batch, call(dir, &args, true));
}

#[test]
fn later_source_errors_do_not_publish_a_partial_bank() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(dir.join("Memory.mud"), PROCESSOR).unwrap();
    fs::create_dir(dir.join("out")).unwrap();
    let args = [
        "sweep",
        "Memory.mud",
        "--signal",
        "sine",
        "--signal",
        "missing",
        "--seconds",
        "0.23",
        "--vary",
        "amount=1,2,3,4",
        "--clips",
        "out/pairs",
        "--plot",
        "out/figure.png",
    ];
    let failure = call(dir, &args, false);
    assert!(
        failure["error"]["message"]
            .as_str()
            .unwrap()
            .contains("unknown signal missing")
    );
    assert_eq!(fs::read_dir(dir.join("out")).unwrap().count(), 0);
    fs::create_dir(dir.join("out/pairs")).unwrap();
    let failure = call(dir, &args, false);
    assert_eq!(failure["error"]["message"], "--clips needs a new directory");
    assert_eq!(fs::read_dir(dir.join("out/pairs")).unwrap().count(), 0);
}

#[test]
fn worst_fold_retains_the_window_and_preset_even_if_it_falls_outside_the_table() {
    let temp = tempfile::tempdir().unwrap();
    let d = temp.path();
    fs::write(
        d.join("Fold.mud"),
        r#"plugin Fold "Fno1" {
        param flip: Float = 0 in 0..1;
        process { output = input * (1 - 2 * flip * channel); }
    }"#,
    )
    .unwrap();
    let mut rows: Vec<_> = (0..14)
        .map(|i| json!({"name":format!("Trial {i}"),"set":{"flip":0.8}}))
        .collect();
    rows.push(json!({"name":"Vanishing","set":{"flip":1}}));
    rows.push(json!({"name":"Second null","set":{"flip":1}}));
    fs::write(d.join("fold.json"), serde_json::to_vec(&rows).unwrap()).unwrap();
    let args = [
        "sweep",
        "Fold.mud",
        "--signal",
        "sine",
        "--seconds",
        "0.23",
        "--presets",
        "fold.json",
    ];
    let full = call(d, &[&args[..], &["--plot", "fold.svg"]].concat(), true);
    let event = &full["worst_mono"];
    assert_eq!(event["row"], 14);
    assert_eq!(event["settings"], "Vanishing");
    assert_eq!(event["source"], 1);
    assert_eq!(event["start_s"], 0.);
    assert_eq!(event["end_s"], 0.1);
    assert_eq!(event["mono_null"], true);
    assert!(event["loss_db"].is_null());
    let expected = 10. * (0.68f64 / 0.04).log10();
    assert!((full["rows"][0]["worst_mono"]["loss_db"].as_f64().unwrap() - expected).abs() < 1e-4);
    let run = |extra: &[&str]| {
        let o = Command::new(env!("CARGO_BIN_EXE_mud"))
            .current_dir(d)
            .args(args)
            .args(extra)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8(o.stdout).unwrap()
    };
    assert!(run(&[]).contains("Worst mono   Vanishing   null   0.000–0.100 s"));
    assert!(
        !fs::read_to_string(d.join("fold.svg"))
            .unwrap()
            .contains("Worst mono   Vanishing")
    );
    let small = run(&["--json", "--budget", "750"]);
    assert!(small.len() <= 751);
    let compact: Value = serde_json::from_str(&small).unwrap();
    assert_eq!(compact["worst_mono"]["row"], 14, "{small}");
    let column: Value = serde_json::from_str(&run(&[
        "--json",
        "--fields",
        "rows.worst_mono",
        "--budget",
        "1024",
    ]))
    .unwrap();
    let kept = column["rows.worst_mono"].as_array().unwrap().len();
    assert!(kept > 0 && kept < 16);
    assert_eq!(column["rows_omitted"], 16 - kept);
    assert_eq!(
        column["rows.worst_mono"][0]["loss_db"],
        full["rows"][0]["worst_mono"]["loss_db"]
    );
    let selected: Value =
        serde_json::from_str(&run(&["--json", "--fields", "rate,rows.worst_mono"])).unwrap();
    assert_eq!(selected["rate"], 48000);
    assert_eq!(selected["rows.worst_mono"].as_array().unwrap().len(), 16);
    assert_eq!(
        selected["rows.worst_mono"][14],
        full["rows"][14]["worst_mono"]
    );
    let complete: Value =
        serde_json::from_str(&run(&["--json", "--fields", "rows.worst_mono", "--full"])).unwrap();
    assert_eq!(complete["rows.worst_mono"][14]["mono_null"], true);
    let no_loss = call(
        d,
        &[
            "sweep",
            "Fold.mud",
            "--vary",
            "flip=0,0.45",
            "--signal",
            "silence",
            "--seconds",
            "0.2",
        ],
        true,
    );
    assert!(no_loss["worst_mono"].is_null());
}
