//! Published examples should work as pasted into a fresh project.
use std::{fs, process::Command};

fn examples(doc: &str) -> impl Iterator<Item = &str> {
    doc.split("```mud\n")
        .skip(1)
        .map(|chunk| chunk.split_once("```").unwrap().0)
}

#[test]
fn native_fixtures_pass_their_sound_tests() {
    for name in ["Prism", "Strata", "Halo"] {
        let path = format!("tests/plugins/{name}.mud");
        let plugin = mud::compiler::compile(std::path::Path::new(&path)).unwrap();
        assert!(plugin.scene.is_some(), "{name} needs a native editor");
        assert!(
            std::path::Path::new(&path)
                .with_extension("test.json")
                .is_file()
        );
        let run = Command::new(env!("CARGO_BIN_EXE_mud"))
            .args(["test", &path, "--quiet"])
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&run.stderr)
        );
    }
}

#[test]
fn published_programs_compile() {
    let mut count = 0;
    for (name, text) in [
        ("README", include_str!("../README.md")),
        ("SPEC", include_str!("../docs/SPEC.md")),
        (
            "language",
            include_str!("../skills/mud/references/language.md"),
        ),
        (
            "spectral",
            include_str!("../skills/mud/references/spectral.md"),
        ),
    ] {
        // File-backed examples are checked together by reference_examples_compile
        // and rendered by the DSP modules CLI test.
        for program in
            examples(text).filter(|s| s.starts_with("plugin ") && !s.contains("include \""))
        {
            mud::compiler::compile_str(program)
                .unwrap_or_else(|e| panic!("{name} {} {e:?}", program.lines().next().unwrap()));
            count += 1;
        }
    }
    assert!(count >= 10);
}

#[test]
fn the_specification_renders_a_filtered_repeat_at_240_ms() {
    let dir = tempfile::tempdir().unwrap();
    let source = examples(include_str!("../docs/SPEC.md")).next().unwrap();
    fs::write(dir.path().join("Glide.mud"), source).unwrap();
    for rate in [44100, 48000, 96000] {
        let result = Command::new(env!("CARGO_BIN_EXE_mud"))
            .current_dir(dir.path())
            .args([
                "render",
                "Glide.mud",
                "--signal",
                "impulse",
                "--tap",
                "wet",
                "--rate",
                &rate.to_string(),
                "--amp",
                "0.5",
                "--out",
                "wet.wav",
                "--json",
                "--fields",
                "faults",
            ])
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(report["faults"], 0);
        let mut input = hound::WavReader::open(dir.path().join("wet.wav")).unwrap();
        let frame = rate * 240 / 1000;
        assert_eq!(input.spec().channels, 2);
        let mut samples = input.samples::<f32>().map(Result::unwrap);
        assert!(samples.by_ref().take(frame * 2).all(|x| x == 0.0));
        for expected in [0.2f32, 0.12, 0.072] {
            for _ in 0..2 {
                assert!((samples.next().unwrap() - expected).abs() < 0.00001);
            }
        }
    }
}
