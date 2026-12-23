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

fn mud(container: u16, valid: u16, channels: u16, float: bool, data: &[u8]) -> Vec<u8> {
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
    Command::new(env!("CARGO_BIN_EXE_mud"))
        .current_dir(root)
        .args([
            "render",
            "listen",
            "input.wav",
            "--out",
            "result.wav",
            "--json",
        ])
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
            let file = mud(bits, valid, channels, float, &data);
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
    let mut truncated = mud(16, 16, 2, false, &[0; 1024]);
    truncated.truncate(500);
    let mut nonfinite = vec![0; 65536];
    nonfinite.extend_from_slice(&0f32.to_le_bytes());
    nonfinite.extend_from_slice(&f32::NAN.to_le_bytes());
    let mut damaged_guid = mud(32, 24, 2, false, &[0; 40]);
    let start = damaged_guid.windows(4).position(|v| v == b"fmt ").unwrap();
    damaged_guid[start + 8 + 39] = 0;
    for input in [
        truncated,
        damaged_guid,
        mud(16, 16, 2, false, &[0; 7]),
        mud(24, 25, 1, false, &[0; 6]),
        mud(32, 32, 2, true, &nonfinite),
        mud(64, 64, 1, true, &f64::MAX.to_le_bytes()),
    ] {
        let result = listen(d, &input, &[]);
        assert!(!result.status.success());
        assert_eq!(fs::read(&out).unwrap(), b"existing");
    }
}

fn measure(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mud"))
        .current_dir(root)
        .args(["analyze", "spectrogram", "input.wav", "--json", "--full"])
        .args(args)
        .output()
        .unwrap()
}
fn values(root: &Path, args: &[&str]) -> serde_json::Value {
    let output = measure(root, args);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn seeks_match_whole_grid_on_real_pcm_at_file_and_buffer_edges() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let samples = (0..32_001)
        .flat_map(|t| {
            let l = ((t as f64 * 0.07623).cos() * 4194304.) as i32;
            let r = ((t as f64 * 0.40972).sin() * 8123456.) as i32;
            [l << 8, r << 8].into_iter().flat_map(i32::to_le_bytes)
        })
        .collect::<Vec<_>>();
    fs::write(d.join("input.wav"), mud(32, 24, 2, false, &samples)).unwrap();
    for ch in ["left", "right", "stereo"] {
        for hop in [&[][..], &["--hop", "4793"][..]] {
            let args = [&["--channel", ch, "--fft", "1024"][..], hop].concat();
            let query = |opts: &[&str]| values(d, &[&args[..], opts].concat());
            let at = [
                "--at",
                "0.665,0.1601,0.171,0.0",
                "--hz",
                "10,997,10001,24000",
            ];
            let full = query(&at);
            let points = query(&[&at[..], &["--fields", "points"]].concat());
            assert_eq!(full["points"], points["points"]);
            let grid = full["dbfs"].as_array().unwrap();
            let last = grid.len() - 1;
            let requested = [(last, 512), (0, 0), (last / 2, 26)];
            let fields = requested.map(|(r, b)| format!("dbfs.{r}.{b}"));
            let sparse = query(&["--fields", &fields.join(",")]);
            for ((row, bin), key) in requested.into_iter().zip(fields) {
                assert_eq!(sparse[&key], grid[row][bin]);
                assert!(sparse[&key].is_number());
            }
            let row = last.saturating_sub(35);
            let page = query(&[
                "--page",
                &format!("{row},10,36,4"),
                "--fields",
                "selection,dbfs",
            ]);
            let rows = page["dbfs"].as_array().unwrap();
            assert_eq!(rows.len(), last - row + 1);
            for (i, actual) in rows.iter().enumerate() {
                assert_eq!(
                    actual.as_array().unwrap(),
                    &grid[row + i].as_array().unwrap()[10..14]
                );
            }
            if !hop.is_empty() {
                let gaps = query(&["--fields", "unmeasured"]);
                assert_eq!(full["unmeasured"], gaps["unmeasured"]);
            }
        }
    }
}

#[test]
fn local_queries_validate_requested_windows_while_global_measures_check_every_sample() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let mut data = vec![0.01f32; 64_010];
    data[6401] = f32::NAN;
    let pcm: Vec<_> = data.iter().flat_map(|x| x.to_le_bytes()).collect();
    fs::write(d.join("input.wav"), mud(32, 32, 2, true, &pcm)).unwrap();
    // The fault is in the cache's prefetch range, but outside row zero.
    let page = values(d, &["--page", "0,0,1,2", "--fields", "dbfs"]);
    assert!(page["dbfs"][0][0].is_number());
    for args in [&["--page", "0,0,1,2"][..], &["--at", "0", "--hz", "500"]] {
        let output = Command::new(env!("CARGO_BIN_EXE_mud"))
            .current_dir(d)
            .args(["analyze", "spectrogram", "input.wav", "--json"])
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success());
        let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(result.get("summary").is_none());
        assert!(result.get("dbfs").is_some() || result.get("points").is_some());
    }
    for args in [
        &["--fields", "dbfs.0.0,summary"][..],
        &["--at", "0.067", "--hz", "180", "--fields", "points"],
        &["--fields", "dbfs.0.0", "--save", "file.json"],
        &[
            "--page", "0,0,1,2", "--plot", "plot.png", "--fields", "dbfs",
        ],
        &["--hop", "6000", "--fields", "unmeasured"],
    ] {
        let output = measure(d, args);
        let errors = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            !output.status.success() && errors.contains("non-finite audio at sample 6401"),
            "{errors}"
        );
    }
    assert!(!d.join("plot.png").exists() && !d.join("file.json").exists());
}

#[test]
fn offline_windows_can_seek_beyond_the_buffered_clip_limit() {
    use std::io::{Seek, SeekFrom, Write};
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    // Keep one known sample in the last second of a sparse hour-long mono file.
    let mut header = mud(16, 16, 1, false, &[]);
    let data = header.windows(4).position(|w| w == b"data").unwrap() + 8;
    header.truncate(data);
    let bytes = 3600 * 48000 * 2u32;
    header[4..8].copy_from_slice(&(bytes + data as u32 - 8).to_le_bytes());
    header[data - 4..].copy_from_slice(&bytes.to_le_bytes());
    let mut f = fs::File::create(dir.join("long.wav")).unwrap();
    f.write_all(&header).unwrap();
    f.seek(SeekFrom::Current((bytes - 2).into())).unwrap();
    f.write_all(&16384i16.to_le_bytes()).unwrap();
    drop(f);
    fs::write(
        dir.join("Last.mud"),
        "measure {
        let count = windows(0, 1s);
        let x = read(0,(count-1)*1s,count*1s);
        let s = stats(x);
        report windows_in_file = count;
        report peak = s.peak;
        report frame = s.peak_frame;
    }",
    )
    .unwrap();
    for args in [
        &[
            "long.wav",
            "--window",
            "3599..3600",
            "--channel",
            "left",
            "--expect",
            "peak=0.5..0.5",
            "--expect",
            "peak_frame=47999..47999",
        ][..],
        &[
            "Last.mud",
            "--input",
            "long.wav",
            "--expect",
            "metrics.windows_in_file.mean=3600..3600",
            "--expect",
            "metrics.peak.max=0.5..0.5",
            "--expect",
            "metrics.frame.min=47999..47999",
        ],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_mud"))
            .current_dir(dir)
            .arg("analyze")
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{args:?} {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
