//! Single-track Standard MIDI file. Use the render's linear frame clock
//! through DAW seeks and loop changes. Keep tempo and meter events on it.
use super::{Change, Event};
use anyhow::{Result, ensure};

const PPQ: u16 = 4800;

fn delta(out: &mut Vec<u8>, ticks: u32) {
    for shift in [21, 14, 7] {
        if ticks >> shift != 0 {
            out.push((ticks >> shift) as u8 | 128);
        }
    }
    out.push((ticks & 127) as u8);
}

pub(crate) fn encode(
    messages: &[[usize; 4]],
    frames: usize,
    rate: u32,
    bpm: Option<f64>,
    events: &[Event],
) -> Result<(Vec<u8>, usize)> {
    let mut out = b"MThd\0\0\0\x06\0\0\0\x01".to_vec();
    out.extend(PPQ.to_be_bytes());
    out.extend(b"MTrk\0\0\0\0");
    let mut notes = [[0_u8; 128]; 16];
    let mut clock = std::iter::once((0, Change::Tempo(bpm)))
        .chain(
            events
                .iter()
                .copied()
                .filter(|&(_, e)| matches!(e, Change::Tempo(_) | Change::Meter(..))),
        )
        .peekable();
    let mut count = 0;
    let mut ticks = 0.0_f64;
    let mut prev = 0;
    let mut micros = 500000;
    loop {
        let control = clock.peek().map_or(usize::MAX, |e| e.0);
        let midi = messages.get(count).map_or(usize::MAX, |e| e[0]);
        let frame = control.min(midi).min(frames);
        let start = ticks.round() as u32;
        ticks +=
            (frame - prev) as f64 * 1e6 * f64::from(PPQ) / (f64::from(rate) * f64::from(micros));
        let diff = ticks.round() as u32 - start;
        ensure!(diff <= 0x0fff_ffff, "MIDI delta exceeds four bytes");
        delta(&mut out, diff);
        prev = frame;
        if frame == frames {
            // Close any held notes at the end of a cropped bounce.
            for (ch, row) in notes.into_iter().enumerate() {
                for (key, n) in row.into_iter().enumerate() {
                    for _ in 0..n {
                        out.extend([0x80 + ch as u8, key as u8, 0, 0]);
                    }
                }
            }
            out.extend([0xff, 0x2f, 0]);
            break;
        }
        if frame == control {
            match clock.next().unwrap().1 {
                Change::Tempo(value) => {
                    micros = (60e6 / value.unwrap_or(120.)).round() as u32;
                    ensure!(micros <= 0xffffff, "tempo too slow for Standard MIDI files");
                    out.extend([0xff, 0x51, 3]);
                    out.extend(&micros.to_be_bytes()[1..]);
                }
                Change::Meter(n, d) => {
                    out.extend([0xff, 0x58, 4, n, d.trailing_zeros() as u8, 24, 8])
                }
                _ => unreachable!(),
            }
        } else {
            let [_, status, key, level] = messages[count];
            out.extend([status as u8, key as u8, level as u8]);
            let active = &mut notes[status & 15][key];
            match status & 0xf0 {
                0x90 => *active = active.saturating_add(1),
                0x80 => *active = active.saturating_sub(1),
                _ => {}
            }
            count += 1;
        }
    }
    let bytes = u32::try_from(out.len() - 22)?;
    out[18..22].copy_from_slice(&bytes.to_be_bytes());
    Ok((out, count))
}
