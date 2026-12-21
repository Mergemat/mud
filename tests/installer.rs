use std::process::Command;

#[test]
fn signing_never_falls_back_or_creates_an_unsigned_file() {
    let tmp = tempfile::tempdir().unwrap();
    let cli = env!("CARGO_BIN_EXE_mud");
    for option in ["--sign", "--notarize"] {
        let result = Command::new(cli)
            .current_dir(tmp.path())
            .args(["package", "Sound.mud", option])
            .env_remove("MUD_DEVELOPER_ID")
            .env_remove("MUD_NOTARY_PROFILE")
            .env_remove("MUD_CERT_SHA1")
            .env_remove("MUD_TIMESTAMP_URL")
            .output()
            .unwrap();
        assert!(!result.status.success());
        let message = String::from_utf8_lossy(&result.stderr);
        let expected = match (std::env::consts::OS, option) {
            ("macos", _) => "MUD_DEVELOPER_ID",
            (_, "--notarize") => "requires macOS",
            ("windows", _) => "MUD_CERT_SHA1",
            _ => "repository metadata",
        };
        assert!(message.contains(expected), "{message}");
        assert!(!tmp.path().join("dist").exists());
    }
}

#[test]
fn package_refuses_to_overwrite_an_existing_release() {
    let tmp = tempfile::tempdir().unwrap();
    let (platform, ext) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", _) => ("macos-universal", "pkg"),
        ("linux", "aarch64") => ("linux-arm64", "deb"),
        ("linux", _) => ("linux-x64", "deb"),
        ("windows", _) => ("windows-x64", "exe"),
        _ => return,
    };
    let path = tmp.path().join(format!("Orbit-1.2.3-{platform}.{ext}"));
    std::fs::write(&path, "original").unwrap();
    std::fs::write(
        tmp.path().join("Sound.mud"),
        r#"plugin Orbit "Orb1" { process { output = input; } }"#,
    )
    .unwrap();
    std::fs::write(tmp.path().join("mud.toml"), r#"version = "1.2.3""#).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_mud"))
        .current_dir(tmp.path())
        .args(["package", "Sound.mud", "--out", "."])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(error.contains("Installer already exists"), "{error}");
    assert_eq!(std::fs::read_to_string(path).unwrap(), "original");
}
