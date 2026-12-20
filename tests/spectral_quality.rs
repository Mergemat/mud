use std::{fs, process::Command};

#[test]
fn bounce_follows_export_automation_and_preserves_the_live_selection() {
    let tmp = tempfile::tempdir().unwrap();
    let render = |name: &str, settings: &[&str]| {
        let file = tmp.path().join(format!("{name}.wav"));
        let result = Command::new(env!("CARGO_BIN_EXE_mud"))
            .args([
                "render",
                "tests/plugins/LumenQuality.mud",
                "--signal",
                "demo",
                "--seconds",
                "1",
                "--align",
                "--block",
                "31",
            ])
            .args(settings)
            .arg("--out")
            .arg(&file)
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        fs::read(file).unwrap()
    };
    let bounce = render(
        "bounce",
        &[
            "--offline",
            "--at",
            "0.33:exportWindow=Short",
            "--at",
            "0.62:rate=Double",
        ],
    );
    let expected = render(
        "expected",
        &[
            "--set",
            "rate=Quad",
            "--set",
            "window=Deep",
            "--set",
            "density=Fast",
            "--at",
            "0.33:window=Short",
        ],
    );
    let live = render(
        "live",
        &[
            "--at",
            "0.33:exportWindow=Short",
            "--at",
            "0.62:rate=Double",
        ],
    );
    assert!(bounce == expected);
    assert!(live != bounce);
}
