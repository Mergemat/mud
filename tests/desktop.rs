use std::{fs, process::Command};
use tempfile::tempdir;

#[test]
fn github_workflow_is_opt_in_versioned_and_never_overwritten() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    let file = dir.join(".github/workflows/mud-build.yml");
    let init = |args: &[&str]| {
        let result = Command::new(env!("CARGO_BIN_EXE_mud"))
            .current_dir(dir)
            .args(["init", "--name", "Noise"])
            .args(args)
            .output()
            .unwrap();
        assert!(result.status.success(), "{:?}", result);
    };
    init(&[]);
    assert!(!file.exists());
    init(&["--ci"]);
    let yaml = fs::read_to_string(&file).unwrap();
    assert!(yaml.contains(concat!("desktop.yml@v", env!("CARGO_PKG_VERSION"))));
    assert!(yaml.contains("commit: ${{ inputs.commit }}"));
    fs::write(&file, "local edits").unwrap();
    init(&["--ci"]);
    assert_eq!(fs::read_to_string(file).unwrap(), "local edits");
}

#[test]
#[cfg(unix)]
fn dispatch_uses_pushed_commit_and_only_publishes_complete_verified_artifacts() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempdir().unwrap();
    let dir = tmp.path().join("plugin repo");
    let cli = env!("CARGO_BIN_EXE_mud");
    assert!(
        Command::new(cli)
            .arg("init")
            .arg(&dir)
            .args(["--ci", "--name", "Echo"])
            .output()
            .unwrap()
            .status
            .success()
    );
    let git = |args: &[&str]| {
        let result = Command::new("git")
            .current_dir(&dir)
            .args(args)
            .output()
            .unwrap();
        assert!(result.status.success(), "{:?}", result);
    };
    git(&["init", "-b", "feature/echo"]);
    git(&["add", "."]);
    git(&[
        "-c",
        "user.email=test@example.org",
        "-c",
        "user.name=MUD",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-m",
        "fixture",
    ]);
    let gh = tmp.path().join("gh");
    fs::write(
        &gh,
        r#"#!/bin/sh
set -eu
case "$1 $2" in
    "api repos/"*) echo "${REMOTE:-$(git rev-parse HEAD)}";;
    "api --method")
        echo "$@" >> ../dispatch
        echo '{"workflow_run_id":42,"html_url":"https://example.org/42"}';;
    "run watch") test "$3" = 42; echo progress;;
    "run download")
        test "$3" = 42
        target=${5#mud-products-}
        mkdir -p "$7"
        case "$target" in
            linux-x64|linux-arm64) ext=tar.gz;;
            *) ext=zip;;
        esac
        printf abc > "$7/Echo-$target.$ext"
        echo ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad > "$7/$target.sha256"
        if test "${BAD:-}" = "$target"; then echo bad > "$7/Echo-$target.$ext"; fi;;
    *) exit 9;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).unwrap();
    let build = || {
        let mut cmd = Command::new(cli);
        cmd.current_dir(&dir)
            .args(["ci", "build", "Sound.mud", "--json"])
            .env("PATH", format!("{}:/usr/bin:/bin", tmp.path().display()));
        cmd
    };
    fs::write(dir.join("edit"), "pending").unwrap();
    assert!(!build().output().unwrap().status.success());
    fs::remove_file(dir.join("edit")).unwrap();
    assert!(
        !build()
            .env("REMOTE", "stale")
            .output()
            .unwrap()
            .status
            .success()
    );
    assert!(!tmp.path().join("dispatch").exists());
    assert!(
        !build()
            .env("BAD", "windows-x64")
            .output()
            .unwrap()
            .status
            .success()
    );
    assert!(!dir.join("dist/Echo-42").exists());
    let result = build().output().unwrap();
    assert!(result.status.success(), "{:?}", result);
    let json: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    let products = json["products"].as_array().unwrap();
    assert_eq!(products.len(), 4);
    for path in products {
        assert!(dir.join(path.as_str().unwrap()).is_file());
    }
    let dispatch = fs::read_to_string(tmp.path().join("dispatch")).unwrap();
    assert!(dispatch.contains("inputs[source]=Sound.mud"));
    assert!(dispatch.contains("ref=feature/echo"));
    assert!(dispatch.contains(&format!(
        "inputs[commit]={}",
        json["commit"].as_str().unwrap()
    )));
}

#[test]
fn local_targets_never_require_git_and_preflight_before_building() {
    let dir = tempdir().unwrap();
    let cli = env!("CARGO_BIN_EXE_mud");
    let run = |args: &[&str]| {
        Command::new(cli)
            .current_dir(dir.path())
            .env("MUD_TOOLCHAINS", dir.path().join("empty"))
            .args(args)
            .output()
            .unwrap()
    };
    assert!(run(&["init", "--name", "Local"]).status.success());
    let foreign = if cfg!(target_os = "linux") {
        "windows-x64"
    } else {
        "linux-x64"
    };
    for args in [
        &["build", "Sound.mud", "--all"][..],
        &["build", "Sound.mud", "--target", foreign],
    ] {
        let result = run(args);
        let err = String::from_utf8_lossy(&result.stderr);
        assert!(!result.status.success());
        assert!(
            err.contains("toolchain") || err.contains("requires a Mac"),
            "{err}"
        );
        assert!(!err.contains("GitHub") && !dir.path().join("dist").exists());
    }
    for flag in ["--all", "--universal"] {
        assert!(
            !run(&["build", "Sound.mud", "--target", foreign, flag])
                .status
                .success()
        );
    }
}

#[test]
fn plugin_version_is_shared_by_native_metadata_and_portable_products() {
    let dir = tempdir().unwrap();
    let cli = env!("CARGO_BIN_EXE_mud");
    let run = |args: &[&str]| {
        Command::new(cli)
            .current_dir(dir.path())
            .args(args)
            .output()
            .unwrap()
    };
    assert!(run(&["init", "--name", "Stamp"]).status.success());
    let config = dir.path().join("mud.toml");
    let read = |file: &str| -> serde_json::Value {
        serde_json::from_slice(&fs::read(dir.path().join(file)).unwrap()).unwrap()
    };
    assert!(run(&["emit", "Sound.mud", "--out", "one"]).status.success());
    assert_eq!(read("one/metadata.json")["plugin_version"], "0.1.0");
    fs::write(&config, "version = \"2.10.12\"").unwrap();
    assert!(run(&["emit", "Sound.mud", "--out", "two"]).status.success());
    assert!(
        run(&["portable", "Sound.mud", "--out", "three"])
            .status
            .success()
    );
    for file in ["two/metadata.json", "three/generated/metadata.json"] {
        assert_eq!(read(file)["plugin_version"], "2.10.12");
    }
    for bad in [
        "2.10",
        "0.1.256",
        "1.1.1-dev",
        "1.2.0+build",
        "0.01.2",
        "1.2.3;bad",
    ] {
        fs::write(&config, format!("version = \"{bad}\"")).unwrap();
        assert!(!run(&["check", "Sound.mud"]).status.success());
    }
}

#[test]
fn development_identifier_and_optional_formats_are_discoverable() {
    let dir = tempdir().unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_mud"))
            .current_dir(dir.path())
            .args(args)
            .output()
            .unwrap()
    };
    let doctor: serde_json::Value =
        serde_json::from_slice(&run(&["doctor", "--json"]).stdout).unwrap();
    assert_eq!(doctor["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(doctor["build"], env!("MUD_BUILD_VERSION"));
    assert_eq!(doctor["revision"], env!("MUD_REVISION"));
    assert_eq!(doctor["optional_formats"][0], "CLAP");
    assert!(
        String::from_utf8_lossy(&run(&["--version"]).stdout).contains(env!("MUD_BUILD_VERSION"))
    );
    fs::write(
        dir.path().join("Sound.mud"),
        "plugin Echo \"Eh42\" { process { output=input; } }",
    )
    .unwrap();
    let bad = run(&["build", "Sound.mud", "--target", "linux-x64", "--aax"]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("AAX requires"));
}
