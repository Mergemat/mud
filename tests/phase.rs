//! Check sample clocks through the same native renderer used to audition a patch.
use std::fs;
use std::process::Command;

const PHASE: &str = r#"
plugin Phase "Pclk" {
    param hz: Hz = 4Hz in -1e30Hz..1e30Hz;
    param ramp: Hz = 0Hz in -48000Hz..48000Hz smooth 1ms;
    process {
        observe tick = select(phasor(hz) < hz / samplerate, 0.5, 0);
        let speed = hz + ramp;
        output = phasor(select(channel == 0, speed, -speed));
    }
}
"#;

fn render(source: &str, rate: u32, seconds: &str, args: &[&str]) -> Vec<[f32; 2]> {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("Clock.wave"), source).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_wave"))
        .current_dir(dir.path())
        .args(["render", "Clock.wave", "--signal", "silence", "--rate"])
        .arg(rate.to_string())
        .args([
            "--seconds",
            seconds,
            "--out",
            "test.wav",
            "--json",
            "--fields",
            "faults",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{args:?} {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["faults"], 0);
    let mut wav = hound::WavReader::open(dir.path().join("test.wav")).unwrap();
    assert_eq!(wav.spec().channels, 2);
    assert_eq!(wav.spec().sample_rate, rate);
    let frames = wav.duration() as usize;
    assert_eq!(
        frames,
        (rate as f64 * seconds.parse::<f64>().unwrap()).round() as usize
    );
    let mut samples = wav.samples::<f32>().map(Result::unwrap);
    (0..frames)
        .map(|_| [samples.next().unwrap(), samples.next().unwrap()])
        .collect()
}

#[test]
fn one_sample_clock_triggers_at_every_exact_period() {
    // A rounded-down increment used to miss *all* pulses after frame zero.
    for (rate, hz, seconds, period) in [
        (48000, "4", "1", 12000),
        (44100, "100", "0.1", 441),
        (8000, "0.5", "4.1", 16000),
        (192000, "8000", "0.01", 24),
    ] {
        let ticks = render(
            PHASE,
            rate,
            seconds,
            &["--set", &format!("hz={hz}"), "--tap", "tick"],
        );
        for (i, tick) in ticks.iter().enumerate() {
            let expected = if i % period == 0 { 0.5 } else { 0.0 };
            assert_eq!(*tick, [expected; 2], "{hz} Hz at {rate}, frame {i}");
        }
    }
}

#[test]
fn signed_phase_preserves_position_across_automation_and_aliases() {
    // 2^80 is an exact Float. Adding it directly would erase the existing phase.
    let events = [
        "--at",
        "0.001:hz=1208925819614629174706176",
        "--at",
        "0.002:hz=-96007",
        "--at",
        "0.003:hz=0",
        "--at",
        "0.004:hz=-48000",
        "--at",
        "0.005:hz=48000",
        "--at",
        "0.006:hz=-100",
    ];
    let audio = render(PHASE, 48000, "0.02", &events);
    let singles = render(
        PHASE,
        48000,
        "0.02",
        &[&events[..], &["--block", "1"]].concat(),
    );
    let mut units: i128 = 0;
    for (i, frame) in audio.iter().enumerate() {
        let expected = [units, -units].map(|p| (p.rem_euclid(48000) as f64 / 48000.0) as f32);
        assert_eq!(*frame, expected, "frame {i}");
        assert_eq!(singles[i], expected, "single-frame callback {i}");
        units += match i / 48 {
            0 => 4,
            1 => 1 << 80,
            2 => -96007,
            3 => 0,
            4 => -48000,
            5 => 48000,
            _ => -100,
        };
    }
}

#[test]
fn smoothed_frequency_advances_every_sample_then_holds_its_target() {
    let audio = render(
        PHASE,
        48000,
        "0.05",
        &[
            "--set",
            "hz=0",
            "--at",
            "0.001:ramp=48",
            "--at",
            "0.003:ramp=-48",
            "--block",
            "31",
        ],
    );
    let mut units: i32 = 0;
    for (i, frame) in audio.iter().enumerate() {
        let expected = [units, -units].map(|p| (p.rem_euclid(48000) as f64 / 48000.0) as f32);
        assert_eq!(*frame, expected, "frame {i}");
        units += match i {
            0..48 => 0,
            48..96 => i as i32 - 47,
            96..144 => 48,
            144..192 => 48 - 2 * (i as i32 - 143),
            _ => -48,
        };
    }
}

#[test]
fn tiny_reverse_steps_do_not_round_to_zero_or_emit_one() {
    let audio = render(
        PHASE,
        48000,
        "0.003",
        &[
            "--set",
            "hz=-1e-16",
            "--at",
            "0.001:hz=1e-16",
            "--at",
            "0.002:hz=0",
        ],
    );
    for (i, &[reverse, forward]) in audio.iter().enumerate() {
        if i == 0 || i >= 96 {
            assert_eq!([reverse, forward], [0.0; 2], "frame {i}");
        } else {
            assert_eq!(reverse, 1.0_f32.next_down(), "frame {i}");
            let steps = i.min(96 - i);
            assert_eq!(
                forward,
                (steps as f64 * f64::from(1e-16_f32) / 48000.0) as f32
            );
        }
    }
}

#[test]
fn milliseconds_and_hz_produce_exact_integer_sample_counts() {
    const COUNTER: &str = r#"
        plugin Counter "Pcnt" {
            state age = 0;
            process {
                let period = select(channel == 0, 1ms * samplerate, samplerate * 1ms);
                output = select(age == 0, 0.5, 0);
                age = age + 1;
                age = select(age >= period, 0, age);
            }
        }
    "#;
    // Rounding the conversion factor first made each period 49 samples at 48 kHz.
    for (i, frame) in render(COUNTER, 48000, "1", &[]).iter().enumerate() {
        let tick = if i % 48 == 0 { 0.5 } else { 0.0 };
        assert_eq!(*frame, [tick; 2], "frame {i}");
    }
}

#[test]
fn scale_before_rounding_reciprocal_units() {
    const PERIOD: &str = r#"
        plugin Period "Pprd" {
            param speed: Hz = 120Hz in 1Hz..1000Hz;
            process {
                let msPerCycle = (1 / speed) / 1ms;
                let cyclesPerSecond = (1 / (speed / 1Hz * 1ms)) / 1Hz;
                output = select(channel == 0, msPerCycle, cyclesPerSecond);
            }
        }
    "#;
    for frame in render(PERIOD, 48000, "0.001", &[]) {
        assert_eq!(frame, [1000.0_f32 / 120.0; 2]);
    }
}

#[test]
fn seconds_literals_match_millisecond_bounds_and_expressions() {
    const SECONDS: &str = r#"
        plugin Seconds "Psec" {
            param upper: ms = 0.127s in 1ms..127ms;
            param lower: ms = 2.51e-1s in 251ms..1s;
            process {
                let exact = upper == 127ms && lower == 251ms && .503s == 503ms;
                output = select(exact, 0.5, 0);
            }
        }
    "#;
    for frame in render(SECONDS, 48000, "0.001", &[]) {
        assert_eq!(frame, [0.5; 2]);
    }
}

#[test]
fn write_state_and_buffer_write_can_coexist() {
    const LINE: &str = r#"
        plugin Line "Plin" {
            state write = 0;
            buffer line = 1ms;
            process {
                write = write + 0.125;
                write(line, write);
                output = read(line, 0ms);
            }
        }
    "#;
    for (i, frame) in render(LINE, 8000, "0.001", &[]).iter().enumerate() {
        assert_eq!(*frame, [(i + 1) as f32 * 0.125; 2]);
    }
}
