use std::{fs, path::Path, process::Command};

fn write_clip(path: &Path, rate: u32, stereo: bool) {
    let mut out = hound::WavWriter::create(
        path,
        hound::WavSpec {
            channels: if stereo { 2 } else { 1 },
            sample_rate: rate,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )
    .unwrap();
    for i in 0..rate / 100 {
        let v = i as f32 / 1000.;
        out.write_sample(v).unwrap();
        if stereo {
            out.write_sample(-v).unwrap();
        }
    }
    out.finalize().unwrap();
}

#[test]
fn sample_bank_uses_nearest_root_transposition_and_per_zone_rate() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write_clip(&dir.join("bass.wav"), 48000, false);
    write_clip(&dir.join("high.wav"), 24000, true);
    let manifest = r#"samples=[{root=72,file="high.wav"},{root=36,file="bass.wav"}]"#;
    fs::write(dir.join("mud.toml"), manifest).unwrap();
    fs::write(
        dir.join("Sound.mud"),
        r#"
plugin Bank "Bk01" {
    fn play(key: Float) -> Float { return sampleVoice(key,1ms); }
    process {
        let key=midiKey(0);
        let low=play(key);
        let high=sampleAt(1ms, 1, 72);
        output=low + high + sampleRoot(54) / 1000 + sampleDuration(72) / 1000ms;
    }
}
"#,
    )
    .unwrap();
    let mud = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_mud"))
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap()
    };
    let r = mud(&[
        "render",
        "Sound.mud",
        "--seconds",
        "0.05",
        "--signal",
        "silence",
        "--rate",
        "48000",
        "--at",
        "0:@note48=127",
        "--at",
        "0.01:@note72=127",
        "--out",
        "out.wav",
    ]);
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    let audio: Vec<_> = hound::WavReader::open(dir.join("out.wav"))
        .unwrap()
        .into_samples::<f32>()
        .collect::<Result<_, _>>()
        .unwrap();
    // 48 plays zone 36 at 2x. The midpoint 54 selects the lower root.
    for (index, expected) in [(0, 0.166), (1, 0.118), (960, 0.094), (961, -0.002)] {
        assert!(
            (audio[index] - expected).abs() < 1e-5,
            "{index}: {}",
            audio[index]
        );
    }
    let original = fs::read(dir.join("bass.wav")).unwrap();
    assert!(
        !mud(&["render", "Sound.mud", "--out", "bass.wav"])
            .status
            .success()
    );
    assert_eq!(fs::read(dir.join("bass.wav")).unwrap(), original);
    for invalid in [
        manifest.replace("root=72", "root=36"),
        manifest.replace("root=72", "root=128"),
        manifest.replace("high.wav", "../outside.wav"),
        String::new(),
    ] {
        fs::write(dir.join("mud.toml"), invalid).unwrap();
        assert!(!mud(&["check", "Sound.mud"]).status.success());
    }
}
