//! A deterministic stress case is identified by rate and block length.
//! Full tests and single-case replays use exactly the same generator,
//! automation ordering, latency policy and peak detector.

use crate::{
    audio::{self, Audio},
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
const FORMAT: &str = "expected RATE/BLOCK, e.g. 48000/31. Rates 44100, 48000, 96000, 192000. Blocks 31, 64, 257, 1024";

#[derive(Debug, Clone, Copy)]
pub struct StressId {
    pub(super) rate: u32,
    index: usize,
}
impl StressId {
    pub(super) fn at(rate: u32, index: usize) -> Self {
        Self { rate, index }
    }
    fn block(self) -> usize {
        BLOCKS[self.index]
    }
    fn key(self) -> String {
        format!("{}/{}", self.rate, self.block())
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
        let (rate, block) = s.split_once('/').context(FORMAT)?;
        let rate = rate.parse::<u32>().context(FORMAT)?;
        let block = block.parse::<usize>().context(FORMAT)?;
        ensure!(RATES.contains(&rate), FORMAT);
        let index = BLOCKS
            .iter()
            .position(|&n| n == block)
            .filter(|i| *i > 0)
            .context(FORMAT)?;
        Ok(Self { rate, index })
    }
}

struct Peak {
    case: StressId,
    frames: usize,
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
            if id.index == 1 { 1.0 } else { 0.08 } + c.latency_samples as f64 / id.rate as f64;
        let mut probe = Audio::generate("noise", seconds, id.rate, 1000., AMPLITUDE, SEED)?;
        let frames = probe.frames();
        let (params, events): (Vec<_>, Vec<_>) = id
            .limits(c)
            .enumerate()
            .map(|(i, (start, end))| (start, (frames / 3, audio::Change::Control(i, end))))
            .unzip();
        kernel.render(
            &mut probe,
            audio::Pass {
                params,
                block: id.block(),
                events: &events,
                ..Default::default()
            },
        )?;
        ensure!(
            kernel.faults() == 0,
            "{} non-finite recoveries in automation. Reproduce with --replay {}",
            kernel.faults(),
            id.key()
        );
        let (mut value, mut frame, mut channel) = (0f32, 0, "left");
        for (i, (&l, &r)) in probe.left.iter().zip(&probe.right).enumerate() {
            ensure!(
                l.is_finite() && r.is_finite(),
                "non-finite output at frame {i}. Reproduce with --replay {}",
                id.key()
            );
            let (level, side) = if r.abs() > l.abs() {
                (r.abs(), "right")
            } else {
                (l.abs(), "left")
            };
            if level > value {
                (value, frame, channel) = (level, i, side);
            }
        }
        if self.highest.as_ref().is_none_or(|best| value > best.value) {
            self.highest = Some(Peak {
                case: id,
                frames,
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
        result["stress"] = json!({"case":id.key(),"rate":id.rate,"block":id.block(),"frames":p.frames,
            "signal":"noise","amp":AMPLITUDE,"seed":SEED,"frame":(p.value>0.).then_some(p.frame),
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
