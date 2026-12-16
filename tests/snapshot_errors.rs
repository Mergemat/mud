//! End-to-end checks of the locations exposed to an editor author.
#![cfg(target_os = "macos")]

use serde_json::{Value, json};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::{fs, str};

fn project(html: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("Effect.wave"),
        r#"plugin Effect "Wqae" {
        param amount: Float = 0.75 in 0..1;
        process { output = amount * input; }
        view "Panel.html";
    }"#,
    )
    .unwrap();
    fs::write(dir.path().join("Panel.html"), html).unwrap();
    dir
}

fn wave(dir: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_wave"));
    cmd.current_dir(dir);
    cmd
}

fn failure(dir: &Path, args: &[&str]) -> Value {
    let out = wave(dir).arg("--json").args(args).output().unwrap();
    assert!(!out.status.success() && out.stdout.is_empty(), "{args:?}");
    let text = str::from_utf8(&out.stderr).unwrap();
    assert!(
        !text.contains("run.sh") && !text.contains("editor.html") && !text.contains("user-script:"),
        "{text}"
    );
    let result: Value = serde_json::from_str(text).unwrap();
    assert_eq!(result["ok"], false);
    result["error"].clone()
}

fn check_location(d: &Value, who: &str, code: &str, line: usize) {
    assert_eq!(d["code"], code, "{d}");
    assert!(Path::new(d["file"].as_str().unwrap()).ends_with(who), "{d}");
    assert_eq!(d["line"], line, "{d}");
}

#[test]
fn original_view_position_in_json_text_and_serve() {
    let tmp = project(
        "<!doctype html>\r\n<head lang='en'></head>\r\n<script>\r\n  const graph = null;\r\n  graph.getContext('2d');\r\n</script>",
    );
    let dir = tmp.path();
    let args = ["snapshot", "Effect.wave", "--no-image"];
    let d = failure(dir, &args);
    check_location(&d, "Panel.html", "UI_PAGE", 5);
    assert_eq!(d["column"], 8);
    assert!(d["message"].as_str().unwrap().contains("graph.getContext"));
    let plain = wave(dir).args(args).output().unwrap();
    assert!(!plain.status.success() && plain.stdout.is_empty());
    let text = str::from_utf8(&plain.stderr).unwrap();
    assert!(text.starts_with("Panel.html:5:8 [UI_PAGE] "), "{text}");
    assert_eq!(text.lines().count(), 1);

    let mut rpc = wave(dir)
        .arg("serve")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let request = json!({"id":7, "jsonrpc":"2.0", "method":"run", "params":{"args":args}});
    writeln!(rpc.stdin.take().unwrap(), "{request}").unwrap();
    let out = rpc.wait_with_output().unwrap();
    assert!(out.status.success());
    let reply: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(reply["error"]["data"], d);
}

#[test]
fn inline_editor_uses_original_columns_and_keeps_first_failure() {
    let prefix = "<!doctype html><head title='🎛'><script>const obj = null; obj.";
    let tmp = project(&format!(
        "{prefix}paint()</script><script>console.error('later'.repeat(900))</script>"
    ));
    let d = failure(tmp.path(), &["snapshot", "Effect.wave", "--no-image"]);
    check_location(&d, "Panel.html", "UI_PAGE", 1);
    assert_eq!(d["column"], prefix.encode_utf16().count());
    assert!(d["message"].as_str().unwrap().contains("obj.paint"));
}

#[test]
fn script_errors_preserve_coordinates_and_previous_image() {
    let tmp = project("<!doctype html><head></head>");
    let dir = tmp.path();
    let image = dir.join("last.png");
    fs::write(&image, b"previous").unwrap();
    let args = [
        "snapshot",
        "Effect.wave",
        "--out",
        "last.png",
        "--script",
        "check me.js",
    ];
    let script = dir.join("check me.js");
    fs::write(
        &script,
        "const n = null;\nawait Promise.resolve();\nn.check();",
    )
    .unwrap();
    let d = failure(dir, &args);
    check_location(&d, "check me.js", "UI_SCRIPT", 3);
    assert_eq!(d["column"], 2);
    fs::write(&script, "// setup\nconst n = ;\nreturn n").unwrap();
    let d = failure(dir, &args);
    check_location(&d, "check me.js", "UI_SCRIPT", 2);
    assert!(d["message"].as_str().unwrap().contains("SyntaxError"));
    fs::write(
        &script,
        "Promise.reject(Error('first ' + 'é'.repeat(2000)))",
    )
    .unwrap();
    let d = failure(dir, &args);
    check_location(&d, "check me.js", "UI_SCRIPT", 1);
    let message = d["message"].as_str().unwrap();
    assert!(message.starts_with("first ") && message.len() <= 512);
    fs::write(
        &script,
        "const x = 0;\nconsole.assert(x > 0, 'too quiet');\nreturn x",
    )
    .unwrap();
    let d = failure(dir, &args);
    check_location(&d, "check me.js", "UI_CONSOLE", 2);
    assert_eq!(d["message"], "too quiet");
    assert_eq!(fs::read(&image).unwrap(), b"previous");
}

#[test]
#[ignore = "requires a provisioned WebAssembly SDK and Node.js"]
fn player_snapshot_and_muted_playback_map_the_same_test() {
    let tmp = project("<!doctype html><head></head>");
    let dir = tmp.path();
    let built = wave(dir)
        .args(["web", "Effect.wave", "--out", "play.html"])
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    fs::write(
        dir.join("test.js"),
        "await Promise.resolve();\nconst n=null;\nn.test()",
    )
    .unwrap();
    for args in [
        &["snapshot", "play.html", "--no-image", "--script", "test.js"][..],
        &[
            "validate",
            "Effect.wave",
            "--web",
            "play.html",
            "--timeline",
            "test.js",
        ][..],
        &[
            "validate",
            "Effect.wave",
            "--web",
            "play.html",
            "--play",
            "--script",
            "test.js",
        ][..],
    ] {
        let d = failure(dir, args);
        check_location(&d, "test.js", "UI_SCRIPT", 3);
        assert_eq!(d["column"], 2);
    }
    fs::write(
        dir.join("test.js"),
        "const x = 0;\nconsole.assert(x > 0, 'too quiet');\nreturn x",
    )
    .unwrap();
    let d = failure(
        dir,
        &[
            "validate",
            "Effect.wave",
            "--web",
            "play.html",
            "--play",
            "--script",
            "test.js",
        ],
    );
    check_location(&d, "test.js", "UI_CONSOLE", 2);
}
