use serde_json::Value;
use std::{fs, path::Path, process::Command};

fn run(dir: &Path, args: &[&str]) -> Value {
    let r = Command::new(env!("CARGO_BIN_EXE_mud"))
        .current_dir(dir)
        .args(["--json", "--full"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        r.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&r.stderr)
    );
    serde_json::from_slice(&r.stdout).unwrap()
}

fn render(body: &str, events: &[&str], block: &str) -> Vec<f32> {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(
        d.join("Sound.mud"),
        format!(r#"plugin Keys "Ky22" {{ process {{ {body} }} }}"#),
    )
    .unwrap();
    let mut args = vec![
        "render",
        "Sound.mud",
        "--signal",
        "silence",
        "--rate",
        "48000",
        "--seconds",
        "0.05",
        "--out",
        "out.wav",
        "--block",
        block,
    ];
    for event in events {
        args.extend(["--at", event]);
    }
    run(d, &args);
    hound::WavReader::open(d.join("out.wav"))
        .unwrap()
        .into_samples::<f32>()
        .step_by(2)
        .map(Result::unwrap)
        .collect()
}

#[test]
fn same_note_expression_pedal_and_panic_are_channel_local() {
    let x = render(
        "output=midiVelocity(0)*midiChannel(0)+midiVelocity(1)*midiChannel(1)+midiBend(1)+midiPressure(0)+midiSlide(0)+midiPolyPressure(0)+midiNote(60);",
        &[
            "0:@note60/2=127",
            "0:@note60/3=127",
            "0.001:@bend/3=-4096",
            "0.002:@pressure/2=127",
            "0.003:@cc74/2=127",
            "0.004:@poly60/2=127",
            "0.005:@cc64/3=127",
            "0.006:@note60/3=0",
            "0.007:@cc123/2=0",
            "0.008:@cc64/3=0",
        ],
        "257",
    );
    for (i, value) in [6., 5.5, 6.5, 7.5, 8.5, 8.5, 8.5, 4.5, 1.5]
        .iter()
        .enumerate()
    {
        assert_eq!(x[i * 48], *value, "step {i}");
    }
}

#[test]
fn retrigger_and_stealing_restore_the_last_still_held_pair() {
    let x = render(
        "output=midiVelocity(0)*midiKey(0);",
        &[
            "0:@note60/1=127",
            "0.001:@note61/2=127",
            "0.002:@note62/3=127",
            "0.003:@note60/1=127",
            "0.004:@note62/3=0",
            "0.005:@note60/1=0",
            "0.006:@note61/2=0",
        ],
        "512",
    );
    for (i, value) in [60., 61., 62., 60., 60., 61., 0.].iter().enumerate() {
        assert_eq!(x[i * 48], *value);
    }
}

#[test]
fn seeks_meter_stops_and_loops_respect_host_offsets() {
    let body = "let pos = ppq - barStart; output=select(hasPosition, pos, -100) + select(playing, 0, 1) + select(looping,loopEnd-loopStart,0) + meterTop / meterBottom;";
    let events = [
        "0:@meter=7/8",
        "0:@ppq=8.75",
        "0.005:@playing=false",
        "0.010:@playing=true",
        "0.015:@ppq=10.49",
        "0.020:@loop=7..10.52",
        "0.040:@loop=off",
    ];
    let x = render(body, &events, "1");
    for block in ["31", "128", "1024"] {
        let y = render(body, &events, block);
        for (i, (&a, b)) in x.iter().zip(y).enumerate() {
            assert!((a - b).abs() < 1e-5, "block {block} frame {i}: {a} vs {b}");
        }
    }
    for (i, v) in [
        (0, 2.625),
        (240, 3.635),
        (479, 3.635),
        (480, 2.635),
        (960, 4.395),
        (1440, 4.395),
        (1920, 0.895),
    ] {
        assert!((x[i] - v).abs() < 1e-5, "frame {i}: {} vs {v}", x[i]);
    }
}

#[test]
fn performance_exercises_midi_sidechain_and_flags_silence() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    for (dsp, silent, side, midi) in [
        ("midiVelocity(0)", false, false, true),
        ("midiNote(126)", true, false, true),
        ("sidechain", false, true, false),
        ("sidechain(4)-sidechain(3)", false, true, false),
    ] {
        fs::write(
            dir.join("Sound.mud"),
            format!(r#"plugin Keys "Ky22" {{ process {{ output={dsp}; }} }}"#),
        )
        .unwrap();
        fs::write(
            dir.join("mud.toml"),
            if midi {
                "kind=\"instrument\""
            } else {
                "kind=\"effect\""
            },
        )
        .unwrap();
        let t = run(dir, &["test", "Sound.mud"]);
        let b = run(
            dir,
            &["bench", "Sound.mud", "--iterations", "11", "--block", "512"],
        );
        for result in [&t, &b] {
            assert_eq!(result["silent"], silent);
            assert_eq!(result["sidechain_active"], side);
            assert_eq!(result["midi_events_per_cycle"].as_u64().unwrap() > 0, midi);
        }
        assert_eq!(t["max_block_delta"], 0.);
        assert_eq!(t["stress_peak"].as_f64().unwrap() == 0., silent);
        assert_eq!(b["output_peak"].as_f64().unwrap() == 0., silent);
    }
}

#[test]
fn midi_export_is_sample_timed_single_and_tempo_aware() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(
        d.join("Sound.mud"),
        r#"plugin Signal "Sg21" {
        param quality: Choice = High { Eco=1, High=4 };
        oversample quality;
        process {
            sendNote(2, midiKey(0)+12, midiVelocity(0));
            sendCC(2,74,0.5);
            output=input;
        }
    }"#,
    )
    .unwrap();
    for block in ["31", "128", "1024"] {
        let file = format!("{block}.mid");
        let report = run(
            d,
            &[
                "render",
                "Sound.mud",
                "--block",
                block,
                "--seconds",
                "0.03",
                "--out",
                "out.wav",
                "--midi-out",
                &file,
                "--at",
                "0:@note60=80",
                "--at",
                "0.005:quality=Eco",
                "--at",
                "0.01:@bpm=60",
                "--at",
                "0.02:@note60=0",
            ],
        );
        assert_eq!(report["midi_output_events"], 3);
        let bytes = fs::read(d.join(file)).unwrap();
        assert_eq!(&bytes[..14], b"MThd\0\0\0\x06\0\0\0\x01\x12\xc0");
        assert_eq!(
            u32::from_be_bytes(bytes[18..22].try_into().unwrap()) as usize,
            bytes.len() - 22
        );
        assert_eq!(
            &bytes[22..],
            &[
                0, 0xff, 0x51, 3, 7, 0xa1, 0x20, 0, 0x91, 72, 80, 0, 0xb1, 74, 64, 96, 0xff, 0x51,
                3, 15, 0x42, 0x40, 48, 0x81, 72, 0, 48, 0xff, 0x2f, 0,
            ]
        );
    }
}

#[test]
fn step_assignments_and_midi_share_exact_frame_boundaries() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(
        d.join("Sound.mud"),
        r#"plugin Step "St01" {
        param coarse: Float = 0 in -1..1 step 0.25;
        process {output=coarse+midiNote(60);}
    }"#,
    )
    .unwrap();
    run(
        d,
        &[
            "render",
            "Sound.mud",
            "--set",
            "coarse=0.3",
            "--seconds",
            "0.01",
            "--out",
            "out.wav",
            "--at",
            "0.002:coarse=-0.375",
            "--at",
            "0.002:@note60=127",
            "--at",
            "0.003:@note60=0",
        ],
    );
    let mut wav = hound::WavReader::open(d.join("out.wav")).unwrap();
    let frames: Vec<_> = wav
        .samples::<f32>()
        .map(Result::unwrap)
        .step_by(2)
        .collect();
    assert_eq!(
        [frames[95], frames[96], frames[143], frames[144]],
        [0.25, 0.75, 0.75, -0.25]
    );
}
