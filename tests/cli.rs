//! Black-box checks for the interface an editor or agent actually sees.
use serde_json::{Value, json};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::{fs, str};

fn invoke(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_wave"))
        .current_dir(dir)
        .arg("--json")
        .args(args)
        .output()
        .unwrap()
}
fn ok(dir: &Path, args: &[&str]) -> Value {
    let r = invoke(dir, args);
    assert!(
        r.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&r.stderr)
    );
    assert!(r.stderr.is_empty());
    let v: Value = serde_json::from_slice(&r.stdout).unwrap();
    assert_eq!(v["ok"], true);
    v
}
fn fail(dir: &Path, args: &[&str]) -> Value {
    let r = invoke(dir, args);
    assert!(!r.status.success() && r.stdout.is_empty(), "{args:?}");
    let v: Value = serde_json::from_slice(&r.stderr).unwrap();
    assert_eq!(v["ok"], false);
    v["error"].clone()
}

#[test]
fn edit_validates_overlay_and_precondition_before_writing() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(
        d.join("F.wave"),
        r#"plugin F "Fbcd" { include "body.wave"; }"#,
    )
    .unwrap();
    let src = "// π\nprocess { let x = input * 0.5; observe wet = x; output = x; }\n";
    let path = d.join("body.wave");
    fs::write(&path, src).unwrap();
    let args = ["edit", "F.wave", "x", "--expr", "input * 0.25"];
    let r = ok(d, &args);
    assert_eq!(r["affected"], json!(["output", "wet"]));
    assert_eq!(r["applied"], false);
    let e = fail(
        d,
        &["edit", "F.wave", "x", "--expr", "input + 1ms", "--apply"],
    );
    assert_eq!(e["line"], 2);
    assert!(e["file"].as_str().unwrap().ends_with("body.wave"));
    fail(
        d,
        &[args.as_slice(), &["--apply", "--expect", "stale"]].concat(),
    );
    fail(
        d,
        &[args.as_slice(), &["--apply", "--budget", "32"]].concat(),
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), src);
    let r = ok(
        d,
        &[args.as_slice(), &["--apply", "--expect", "input * 0.5"]].concat(),
    );
    assert_eq!(r["applied"], true);
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        src.replace("0.5", "0.25")
    );
    assert_eq!(
        ok(d, &["inspect", "F.wave", "x"])["expression"],
        "input * 0.25"
    );
}

#[test]
fn new_is_exclusive_and_outputs_do_not_destroy_sources() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    ok(d, &["new", "One.wave"]);
    let initial = fs::read(d.join("One.wave")).unwrap();
    fail(d, &["new", "One.wave"]);
    fail(d, &["new", "Two.wave", "--code", "a\"{}"]);
    fail(d, &["new", "Three.wave", "--save", "Three.wave"]);
    assert!(!d.join("Two.wave").exists() && !d.join("Three.wave").exists());
    fail(d, &["generate", "sine", "--out", "One.wave"]);
    assert_eq!(fs::read(d.join("One.wave")).unwrap(), initial);
    fail(d, &["check", "One.wave", "--fields", "not_a_field"]);
    fail(d, &["render", "One.wave", "--set", "amount=NaN"]);
    assert!(!d.join("out/render.wav").exists());
}

#[test]
fn bins_are_selectable_and_summaries_are_bounded() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    ok(
        d,
        &[
            "generate",
            "sine",
            "--out",
            "tone.wav",
            "--freq",
            "750",
            "--seconds",
            "1",
        ],
    );
    let r = invoke(
        d,
        &[
            "spectrum", "tone.wav", "--fft", "4096", "--save", "all.json", "--budget", "128",
        ],
    );
    assert!(r.status.success() && r.stdout.len() <= 128);
    let v: Value = serde_json::from_slice(&r.stdout).unwrap();
    assert_eq!(v["ok"], true);
    let all: Value = serde_json::from_slice(&fs::read(d.join("all.json")).unwrap()).unwrap();
    assert_eq!(all["hz"].as_array().unwrap().len(), 2049);
    let f = ok(d, &["spectrum", "tone.wav", "--fields", "dbfs.64,hz.64"]);
    assert_eq!(f["hz.64"], 750.);
    assert_eq!(f["dbfs.64"], all["dbfs"][64]);
    assert!((f["dbfs.64"].as_f64().unwrap() + 6.0206).abs() < 0.001);
    fail(d, &["listen", "tone.wav", "--out", "tone.wav"]);
    assert_eq!(ok(d, &["spectrum", "tone.wav"])["arrays_omitted"], true);
}

#[test]
fn rpc_recovers_from_bad_lines_and_reads_unsaved_text() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("Source.wave");
    fs::write(
        &path,
        r#"plugin Source "Sabc" { process {output = input;} }"#,
    )
    .unwrap();
    let source = r#"plugin Source "Sabc" { process {output = input * 0.25;} }"#;
    let mut child = Command::new(env!("CARGO_BIN_EXE_wave"))
        .arg("serve")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    writeln!(input, "broken").unwrap();
    for request in [
        json!({"jsonrpc":"2.0","method":"capabilities"}),
        json!({"jsonrpc":"2.0","method":"inspect","params":{"path":path,"source":source,"symbol":"output"},"id":"disk"}),
        json!({"jsonrpc":"2.0","method":"inspect","params":{"source":source,"symbol":"output"},"id":"memory"}),
        json!({"jsonrpc":"2.0","method":"run","params":{"args":["serve"]},"id":3}),
        json!({"jsonrpc":"2.0","method":"check","params":{"source":source},"id":4}),
    ] {
        writeln!(input, "{request}").unwrap();
    }
    drop(input);
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let lines: Vec<Value> = str::from_utf8(&out.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 5);
    assert_eq!(lines[0]["error"]["code"], -32700);
    for item in &lines[1..=2] {
        assert_eq!(item["result"]["expression"], "input * 0.25", "{item}");
    }
    assert!(lines[3]["error"].is_object());
    assert_eq!(lines[4]["result"]["ok"], true);
}

#[test]
fn shared_kernel_meets_declared_audio_contracts() {
    let d = Path::new(env!("CARGO_MANIFEST_DIR"));
    let r = ok(d, &["test", "examples/Parallax.wave"]);
    assert_eq!(r["checks"], 39);
    assert_eq!(r["max_block_delta"], 0.);
    assert_eq!(r["faults"], 0);
    let response = ok(
        d,
        &[
            "response",
            "examples/Trim.wave",
            "--set",
            "trim=-6",
            "--hz",
            "0",
            "--fields",
            "magnitude_db,phase_deg",
        ],
    );
    assert!((response["magnitude_db"].as_f64().unwrap() + 6.).abs() < 1e-5);
    assert_eq!(response["phase_deg"], 0.);
}
