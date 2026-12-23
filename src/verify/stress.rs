//! A deterministic stress case is identified by rate, block length and layout.
//! Full tests and single-case replays use exactly the same generator,
//! automation ordering, latency policy and peak detector.

use crate::{
    audio::{self, Audio, performance},
    compiler::Compiled,
    lab,
    native::Instance,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{path::Path, str::FromStr};

pub(super) const RATES: [u32; 4] = [44100, 48000, 96000, 192000];
pub(super) const BLOCKS: [usize; 5] = [1, 31, 64, 257, 1024];
const AMPLITUDE: f32 = 0.6;
const SEED: u64 = 29;
const FORMAT: &str = "expected RATE/BLOCK or RATE/BLOCK/stereo, e.g. 48000/31/stereo. Rates 44100, 48000, 96000, 192000. Blocks 31, 64, 257, 1024";

#[derive(Debug, Clone, Copy)]
pub struct StressId {
    pub(super) rate: u32,
    index: usize,
    stereo: bool,
}
impl StressId {
    pub(super) fn cases(rate: u32, index: usize, reads_other: bool) -> impl Iterator<Item = Self> {
        let mono = Self {
            rate,
            index,
            stereo: false,
        };
        std::iter::once(mono).chain(reads_other.then_some(Self {
            stereo: true,
            ..mono
        }))
    }
    fn block(self) -> usize {
        BLOCKS[self.index]
    }
    fn signal(self) -> &'static str {
        if self.stereo { "stereo-noise" } else { "noise" }
    }
    fn key(self) -> String {
        let suffix = if self.stereo { "/stereo" } else { "" };
        format!("{}/{}{suffix}", self.rate, self.block())
    }
    // Preserve the four combinations exercised by the original grid.
    fn limits(self, c: &Compiled) -> impl Iterator<Item = (f32, f32)> + '_ {
        c.params.iter().enumerate().map(move |(i, p)| {
            if (i * self.index + self.index / 2).is_multiple_of(2) {
                (p.min, p.max)
            } else {
                (p.max, p.min)
            }
        })
    }
}

impl FromStr for StressId {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> Result<Self> {
        let (s, stereo) = s.strip_suffix("/stereo").map_or((s, false), |s| (s, true));
        let (rate, block) = s.split_once('/').context(FORMAT)?;
        let rate = rate.parse::<u32>().context(FORMAT)?;
        let block = block.parse::<usize>().context(FORMAT)?;
        ensure!(RATES.contains(&rate), FORMAT);
        let index = BLOCKS
            .iter()
            .position(|&n| n == block)
            .filter(|i| *i > 0)
            .context(FORMAT)?;
        Ok(Self {
            rate,
            index,
            stereo,
        })
    }
}

pub(super) fn excite(c: &Compiled, input: &mut Audio) -> Result<(Vec<audio::Event>, Vec<Audio>)> {
    if performance::output_only(c)? {
        input.left.fill(0.);
        input.right.fill(0.);
    }
    let events = if c.midi {
        performance::performance(input.frames())
    } else {
        vec![]
    };
    Ok((events, keys(c, input.frames(), input.rate)?))
}

pub(super) fn keys(c: &Compiled, frames: usize, rate: u32) -> Result<Vec<Audio>> {
    (0..c.sidechains)
        .map(|bus| {
            Audio::generate(
                "stereo-noise",
                frames as f64 / rate as f64,
                rate,
                1000.,
                0.4,
                731 + bus as u64,
            )
        })
        .collect()
}

struct Peak {
    case: StressId,
    frames: usize,
    over_samples: usize,
    frame: usize,
    channel: &'static str,
    value: f32,
    audio: Option<Audio>,
}

#[derive(Default)]
pub(super) struct Stress {
    highest: Option<Peak>,
}
impl Stress {
    pub(super) fn run(
        &mut self,
        id: StressId,
        c: &Compiled,
        kernel: &mut Instance<'_>,
        capture: bool,
    ) -> Result<usize> {
        let seconds =
            if id.index == 1 { 1.0 } else { 0.08 } + c.timing.at(id.rate) as f64 / id.rate as f64;
        let mut probe = Audio::generate(id.signal(), seconds, id.rate, 1000., AMPLITUDE, SEED)?;
        let frames = probe.frames();
        let (params, events): (Vec<_>, Vec<_>) = id
            .limits(c)
            .enumerate()
            .map(|(i, (start, end))| (start, (frames / 3, audio::Change::Control(i, end))))
            .unzip();
        let (mut stimuli, side) = excite(c, &mut probe)?;
        stimuli.extend(events);
        stimuli.sort_by_key(|e| e.0);
        kernel.render_with_side(
            &mut probe,
            audio::Pass {
                params,
                block: id.block(),
                events: &stimuli,
                ..Default::default()
            },
            side,
        )?;
        ensure!(
            kernel.faults() == 0,
            "{} non-finite recoveries in automation. Reproduce with --replay {}",
            kernel.faults(),
            id.key()
        );
        let (mut value, mut frame, mut channel) = (0f32, 0, "left");
        let mut over_samples = 0;
        for (i, (&l, &r)) in probe.left.iter().zip(&probe.right).enumerate() {
            ensure!(
                l.is_finite() && r.is_finite(),
                "non-finite output at frame {i}. Reproduce with --replay {}",
                id.key()
            );
            over_samples += usize::from(l.abs() > 1.) + usize::from(r.abs() > 1.);
            let (level, side) = if r.abs() > l.abs() {
                (r.abs(), "right")
            } else {
                (l.abs(), "left")
            };
            if level > value {
                (value, frame, channel) = (level, i, side);
            }
        }
        // On an exact tie (e.g. a hard limiter), preserve the original
        // dual-mono winner even if the stereo pass reached that peak first.
        if self.highest.as_ref().is_none_or(|best| {
            value > best.value || (value == best.value && best.case.stereo && !id.stereo)
        }) {
            self.highest = Some(Peak {
                case: id,
                frames,
                over_samples,
                frame,
                channel,
                value,
                audio: capture.then_some(probe),
            });
        }
        Ok(frames)
    }

    pub(super) fn report(self, c: &Compiled, out: Option<&Path>, result: &mut Value) -> Result<()> {
        let p = self.highest.context("empty stress grid")?;
        let id = p.case;
        let (mut initial, mut target) = (json!({}), json!({}));
        for (param, (start, end)) in c.params.iter().zip(id.limits(c)) {
            initial[&param.id] = json!(start);
            target[&param.id] = json!(end);
        }
        result["stress_peak"] = json!(p.value);
        result["silent"] = json!(p.value == 0.);
        result["midi_events_per_cycle"] = json!(if c.midi {
            performance::performance(p.frames).len()
        } else {
            0
        });
        result["sidechain_active"] = json!(c.sidechains > 0);
        let output_only = performance::output_only(c)?;
        result["stress"] = json!({"case":id.key(),"rate":id.rate,"block":id.block(),"frames":p.frames,
            "over_samples":p.over_samples,"over_full_scale":p.over_samples > 0,
            "signal":if output_only {"silence"} else {id.signal()},"layout":if id.stereo { "stereo" } else { "dual-mono" },
            "amp":if output_only {0.} else {AMPLITUDE},"seed":SEED,"frame":(p.value>0.).then_some(p.frame),
            "time_s":(p.value>0.).then_some(p.frame as f64 / id.rate as f64),
            "channel":(p.value>0.).then_some(p.channel),"peak_dbfs":lab::db(p.value as f64),
            "change_frame":(!c.params.is_empty()).then_some(p.frames/3),"initial":initial,"target":target});
        if let Some(out) = out {
            p.audio.context("stress capture missing")?.write(out)?;
            result["output"] = json!(out);
            result["rate"] = json!(id.rate);
            result["frames"] = json!(p.frames);
        }
        Ok(())
    }
}
