//! Byte-level WAV fixtures independent of the runtime parser and encoder.
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn chunk(file: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    file.extend_from_slice(kind);
    file.extend_from_slice(&(data.len() as u32).to_le_bytes());
    file.extend_from_slice(data);
    if data.len() % 2 == 1 {
        file.push(0);
    }
}

fn wave(container: u16, valid: u16, channels: u16, float: bool, data: &[u8]) -> Vec<u8> {
    let mut body = b"WAVE".to_vec();
    chunk(&mut body, b"JUNK", &[1, 2, 3, 4, 5]);
    let mut fmt = Vec::new();
    let stride = channels * (container / 8);
    let subtype = if float { 3u32 } else { 1u32 };
    let extended = valid != container;
    let tag = if extended { 0xfffe } else { subtype as u16 };
    fmt.extend_from_slice(&tag.to_le_bytes());
    fmt.extend_from_slice(&channels.to_le_bytes());
    fmt.extend_from_slice(&48000u32.to_le_bytes());
    fmt.extend_from_slice(&(48000u32 * stride as u32).to_le_bytes());
    fmt.extend_from_slice(&stride.to_le_bytes());
    fmt.extend_from_slice(&container.to_le_bytes());
    if extended {
        fmt.extend_from_slice(&22u16.to_le_bytes());
        fmt.extend_from_slice(&valid.to_le_bytes());
        fmt.extend_from_slice(&(if channels == 2 { 3u32 } else { 4u32 }).to_le_bytes());
        fmt.extend_from_slice(&subtype.to_le_bytes());
        fmt.extend_from_slice(&[0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113]);
    }
    chunk(&mut body, b"fmt ", &fmt);
    chunk(&mut body, b"fact", &[0; 12]);
    chunk(&mut body, b"data", data);
    chunk(&mut body, b"LIST", &[9; 13]);
    let mut result = b"RIFF".to_vec();
    result.extend_from_slice(&(body.len() as u32).to_le_bytes());
    result.extend_from_slice(&body);
    result
}

fn listen(root: &Path, input: &[u8], args: &[&str]) -> Output {
    fs::write(root.join("input.wav"), input).unwrap();
    Command::new(env!("CARGO_BIN_EXE_wave"))
        .current_dir(root)
        .args(["listen", "input.wav", "--out", "result.wav", "--json"])
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn byte_aligned_and_extensible_samples_retain_scale_sign_channels_and_offsets() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    for (bits, valid, float) in [
        (8, 8, false),
        (16, 16, false),
        (24, 24, false),
        (24, 20, false),
        (32, 24, false),
        (32, 16, false),
        (32, 32, false),
        (32, 32, true),
        (64, 64, true),
    ] {
        for channels in [1, 2] {
            let mut data = Vec::new();
            let mut stereo = Vec::new();
            let samples = [0., 0.5, -0.25, -1., 0.125, -0.75, 0.9921875f32];
            for i in 0..34719 {
                let pair = [samples[i % 7], samples[(i + 3) % 7]];
                for j in 0..2 {
                    stereo.push(pair[j % channels as usize]);
                    if j >= channels as usize {
                        continue;
                    }
                    let x = pair[j];
                    if float {
                        if bits == 64 {
                            data.extend_from_slice(&(x as f64).to_le_bytes());
                        } else {
                            data.extend_from_slice(&x.to_le_bytes());
                        }
                    } else if bits == 8 {
                        data.push((x * 128. + 128.) as u8);
                    } else {
                        let raw = (x as f64 * (1u64 << (bits - 1)) as f64) as i32;
                        data.extend_from_slice(&raw.to_le_bytes()[..(bits / 8) as usize]);
                    }
                }
            }
            let file = wave(bits, valid, channels, float, &data);
            for (args, range) in [
                (&[][..], 0..34719),
                (&["--offset", "0.31", "--seconds", "0.2"], 14880..24480),
            ] {
                let result = listen(d, &file, args);
                assert!(
                    result.status.success(),
                    "{bits}/{valid}: {}",
                    String::from_utf8_lossy(&result.stdout)
                );
                let reader = hound::WavReader::open(d.join("result.wav")).unwrap();
                let expected = &stereo[2 * range.start..2 * range.end];
                assert_eq!(reader.duration() as usize, expected.len() / 2);
                assert!(
                    reader
                        .into_samples::<f32>()
                        .map(Result::unwrap)
                        .eq(expected.iter().copied()),
                    "{bits}/{valid} channels {channels} {args:?}"
                );
            }
        }
    }
}

#[test]
fn partial_frames_bad_subtypes_and_numerical_faults_preserve_the_destination() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let out = d.join("result.wav");
    fs::write(&out, b"existing").unwrap();
    let mut truncated = wave(16, 16, 2, false, &[0; 1024]);
    truncated.truncate(500);
    let mut nonfinite = vec![0; 65536];
    nonfinite.extend_from_slice(&0f32.to_le_bytes());
    nonfinite.extend_from_slice(&f32::NAN.to_le_bytes());
    let mut damaged_guid = wave(32, 24, 2, false, &[0; 40]);
    let start = damaged_guid.windows(4).position(|v| v == b"fmt ").unwrap();
    damaged_guid[start + 8 + 39] = 0;
    for input in [
        truncated,
        damaged_guid,
        wave(16, 16, 2, false, &[0; 7]),
        wave(24, 25, 1, false, &[0; 6]),
        wave(32, 32, 2, true, &nonfinite),
        wave(64, 64, 1, true, &f64::MAX.to_le_bytes()),
    ] {
        let result = listen(d, &input, &[]);
        assert!(!result.status.success());
        assert_eq!(fs::read(&out).unwrap(), b"existing");
    }
}
