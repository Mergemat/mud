use std::{fs, process::Command};

#[test]
fn export_contains_native_scene_and_no_web_runtime() {
    let tmp = tempfile::tempdir().unwrap();
    for (name, gpu) in [("Orbit", false), ("Prism", true), ("Neural", false)] {
        let out = tmp.path().join(name);
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_mud"));
        cmd.args([
            "--json",
            "portable",
            &format!("examples/{name}.mud"),
            "--out",
        ])
        .arg(&out);
        let result = cmd.output().unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(report["vulkan"], gpu);
        assert!(out.join("host/portable/CMakeLists.txt").exists());
        let generated = out.join("generated");
        let cpp = fs::read_to_string(generated.join("plugin.hpp")).unwrap();
        assert!(cpp.contains("editorScene"));
        assert!(!cpp.contains("window.MUD"));
        assert!(!cpp.contains(env!("CARGO_MANIFEST_DIR")));
        assert!(!generated.join("editor.html").exists());
        assert!(!cmd.output().unwrap().status.success());
        assert_eq!(
            fs::read_to_string(generated.join("plugin.hpp")).unwrap(),
            cpp
        );
    }
}

#[test]
fn compiled_canvas_example_in_manual_typechecks() {
    let source = include_str!("../docs/CANVAS.md")
        .split("```mudx\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let tmp = tempfile::tempdir().unwrap();
    fs::write(tmp.path().join("View.mudx"), source).unwrap();
    fs::write(
        tmp.path().join("Orbit.mud"),
        include_str!("../examples/Orbit.mud").replace("orbit/", ""),
    )
    .unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_mud"))
        .current_dir(tmp.path())
        .args(["check", "Orbit.mud"])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}
