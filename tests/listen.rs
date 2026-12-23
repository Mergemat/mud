//! Public listening contract. Decoded samples are the evidence, not stdout alone.
use serde_json::Value;
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mud"))
        .current_dir(dir)
        .args([
            "render",
            "listen",
            "stereo.wav",
            "--out",
            "clip.wav",
            "--json",
        ])
        .args(args)
        .output()
        .unwrap()
}

fn clip(dir: &Path, args: &[&str]) -> (Value, Vec<i16>) {
    let p = run(dir, args);
    assert!(p.status.success(), "{}", String::from_utf8_lossy(&p.stderr));
    assert!(p.stdout.len() <= 1025 && p.stderr.is_empty());
    let data: Value = serde_json::from_slice(&p.stdout).unwrap();
    let mut r = hound::WavReader::open(dir.join("clip.wav")).unwrap();
    assert_eq!(r.spec().channels, 2);
    assert_eq!(r.spec().bits_per_sample, 16);
    assert_eq!(r.spec().sample_format, hound::SampleFormat::Int);
    assert_eq!(data["format"], "pcm16");
    assert_eq!(data["rate"], r.spec().sample_rate);
    assert_eq!(data["frames"], r.duration());
    (data, r.samples().map(Result::unwrap).collect())
}

fn input(dir: &Path, rate: u32, sample: impl Fn(usize) -> [f32; 2]) {
    let mut w = hound::WavWriter::create(
        dir.join("stereo.wav"),
        hound::WavSpec {
            channels: 2,
            sample_rate: rate,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )
    .unwrap();
    for j in 0..rate as usize {
        for v in sample(j) {
            w.write_sample(v).unwrap();
        }
    }
    w.finalize().unwrap();
}

#[test]
fn sample_gain_and_float_headroom() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    input(
        d,
        48000,
        |i| if i < 24000 { [0.5, -0.25] } else { [2., -1.] },
    );
    let (v, s) = clip(d, &["--preview", "--seconds", "0.5"]);
    assert_eq!(v["gain"], 1.);
    assert!(s.as_chunks::<2>().0.iter().all(|lr| lr == &[16384, -8192]));
    let (v, s) = clip(d, &["--peak", "0.75", "--seconds", "0.25"]);
    assert_eq!(v["gain"], 1.5);
    assert!(s.as_chunks::<2>().0.iter().all(|lr| lr == &[24576, -12288]));
    for flag in [&["--peak", "-1"][..], &["--peak=-2.5"]] {
        let (v, samples) = clip(d, &[flag, &["--seconds", "0.25"]].concat());
        let db = if flag.len() == 2 { -1. } else { -2.5 };
        let target = 10f64.powf(db / 20.);
        assert!((v["peak"].as_f64().unwrap() - target).abs() <= 0.5 / 32768.);
        assert!((v["gain"].as_f64().unwrap() - 2. * target).abs() < 1e-10);
        assert!((2 * i32::from(samples[1]) + i32::from(samples[0])).abs() <= 1);
    }
    let (v, s) = clip(d, &["--preview", "--offset", "0.75"]);
    assert_eq!(v["frames"], 12000);
    assert!(v["gain_db"].as_f64().unwrap() < -6.);
    assert_eq!(&s[..2], &[32767, -16384]);
    let p = run(d, &["--offset", "0.75"]);
    assert!(p.status.success());
    let r = hound::WavReader::open(d.join("clip.wav")).unwrap();
    assert_eq!(r.duration(), 12000);
    assert!(
        r.into_samples::<f32>()
            .map(Result::unwrap)
            .eq([2., -1.].into_iter().cycle().take(24000))
    );
    input(d, 44100, |_| [0.; 2]);
    let (v, s) = clip(d, &["--peak", "0.8"]);
    assert_eq!(v["peak"], 0.);
    assert_eq!(v["gain"], 1.);
    assert!(s.iter().all(|x| *x == 0));
}

#[test]
fn previews_keep_the_source_rate_unless_a_rate_is_requested() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    for rate in [44100, 96000] {
        input(d, rate, |i| {
            if i == rate as usize / 2 {
                [0.5, -0.25]
            } else {
                [0., 0.]
            }
        });
        for options in [&["--preview"][..], &["--peak", "0.5"]] {
            let (v, samples) = clip(
                d,
                &[options, &["--offset", "0.25", "--seconds", "0.5"]].concat(),
            );
            assert_eq!(v["source_rate"], rate);
            assert_eq!(v["rate"], rate);
            assert_eq!(v["frames"], rate / 2);
            let impulse = rate as usize / 4;
            for (i, pair) in samples.as_chunks::<2>().0.iter().enumerate() {
                assert_eq!(*pair, if i == impulse { [16384, -8192] } else { [0, 0] });
            }
        }
    }
}

#[test]
fn resampling_is_centered_and_reads_neighbors() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    for (source, target) in [
        (48000, 24000),
        (44100, 48000),
        (192000, 48000),
        (8000, 44100),
        (37540, 21830),
    ] {
        input(d, source, |i| {
            [0.25, if i == source as usize / 2 { -0.8 } else { 0. }]
        });
        let (_, s) = clip(
            d,
            &[
                "--rate",
                &target.to_string(),
                "--offset",
                "0.4",
                "--seconds",
                "0.2",
            ],
        );
        assert_eq!(s.len(), 2 * target / 5);
        let index = s
            .as_chunks::<2>()
            .0
            .iter()
            .enumerate()
            .min_by_key(|(_, pair)| pair[1])
            .unwrap()
            .0;
        assert_eq!(index, target / 10);
        assert!(s.as_chunks::<2>().0.iter().all(|lr| lr[0] == 8192));
    }
}

#[test]
fn reject_bad_previews_without_replacing_files() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    fs::write(d.join("clip.wav"), b"untouched").unwrap();
    input(
        d,
        48000,
        |i| if i == 1200 { [f32::NAN, 0.] } else { [0., 0.] },
    );
    for options in [
        &["--peak", "0"][..],
        &["--peak", "1.1"],
        &["--peak", "NaN"],
        &["--rate", "7999"],
        &["--rate", "192001"],
        &["--offset", "1.1"],
        &["--preview"],
    ] {
        let r = run(d, options);
        assert!(!r.status.success());
        assert!(r.stdout.is_empty());
        assert_eq!(fs::read(d.join("clip.wav")).unwrap(), b"untouched");
    }
}
