#![allow(dead_code)]

use serde_json::Value;
use std::path::Path;
use std::process::{Command, Output};

pub fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mud"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}

pub fn json_output(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mud"))
        .current_dir(dir)
        .arg("--json")
        .args(args)
        .output()
        .unwrap()
}

pub fn ok(dir: &Path, args: &[&str]) -> Value {
    let r = json_output(dir, args);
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

pub fn fail(dir: &Path, args: &[&str]) -> Value {
    let r = json_output(dir, args);
    assert!(!r.status.success() && r.stdout.is_empty(), "{args:?}");
    let v: Value = serde_json::from_slice(&r.stderr).unwrap();
    assert_eq!(v["ok"], false);
    v["error"].clone()
}

pub fn full_call(dir: &Path, args: &[&str], success: bool) -> Value {
    let r = Command::new(env!("CARGO_BIN_EXE_mud"))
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
    assert_eq!(v["ok"], success);
    v
}

pub fn full_ok(dir: &Path, args: &[&str]) -> Value {
    full_call(dir, args, true)
}
