//! Deterministic input for DSP stress, benchmark and packaged-host validation.
//! Times are fractions of a phrase so even short stress cases include release.
use super::{Change, Event};
use crate::{
    compiler::Compiled,
    project::{self, Kind},
};
use anyhow::Result;

pub(crate) fn output_only(c: &Compiled) -> Result<bool> {
    Ok(matches!(
        project::product(c)?.0,
        Kind::Instrument | Kind::Generator
    ))
}

pub(crate) fn phrase(frames: usize) -> Vec<Event> {
    // A chord, overlapping notes, sustain, stealing, reattack and a tail.
    // Keep these as note events, supported by all validation hosts.
    let mut events = vec![];
    for (step, key, velocity) in [
        (0, 60, 100),
        (4, 64, 92),
        (7, 67, 81),
        (11, 71, 112),
        (15, 74, 98),
        (21, 60, 0),
        (25, 60, 127),
        (30, 64, 0),
        (33, 71, 0),
        (35, 67, 0),
        (39, 74, 0),
        (45, 60, 0),
    ] {
        events.push((
            frames * step / 64,
            Change::Midi(key, velocity as f32 / 127.),
        ));
    }
    events
}

pub(crate) fn performance(frames: usize) -> Vec<Event> {
    let mut events = phrase(frames);
    for (step, number, value) in [
        (0, 129, 0.7),
        (6, 192, 1.),
        (9, 256, 0.125),
        (13, 257, 0.6),
        (17, 202, 0.8),
        (24, 256, -0.25),
        (32, 256, 0.),
        (40, 192, 0.),
        (43, 257, 0.),
        (47, 129, 0.),
        (47, 202, 0.),
    ] {
        events.push((frames * step / 64, Change::Midi(number, value)));
    }
    events.sort_by_key(|&(t, _)| t);
    events
}
