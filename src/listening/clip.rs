//! Export listening media without going through a text encoding or the mixer.
use crate::{Audio, audio, protect};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{
    f64::consts::PI,
    io::Write,
    ops::Range,
    path::{Path, PathBuf},
};

#[derive(clap::Args)]
pub struct Clip {
    file: PathBuf,
    /// Start in seconds
    #[arg(long, default_value_t = 0.)]
    offset: f64,
    /// Duration in seconds (shortens at EOF)
    #[arg(long, default_value_t = 4.)]
    seconds: f64,
    /// Write stereo PCM16 at the source sample rate instead of float32
    #[arg(long)]
    preview: bool,
    /// Explicitly resample to this rate in Hz. Implies --preview
    #[arg(long)]
    rate: Option<u32>,
    /// Set the stereo sample peak in linear units (0 < peak <= 1) or negative dBFS, e.g. --peak -1. Implies --preview
    #[arg(long, allow_negative_numbers = true)]
    peak: Option<f64>,
    #[arg(long, default_value = "out/clip.wav")]
    out: PathBuf,
}

impl Clip {
    pub fn write(&self) -> Result<Value> {
        protect(&self.file, &self.out)?;
        if !self.preview && self.rate.is_none() && self.peak.is_none() {
            let (a, _) =
                Audio::read_region(&self.file, self.offset, Some(self.seconds), |_, _| (0, 0))?;
            a.write(&self.out)?;
            let mut summary = a.summary();
            summary["output"] = json!(self.out);
            return Ok(summary);
        }
        if let Some(rate) = self.rate {
            audio::check_rate(rate)?;
        }
        let peak = self
            .peak
            .map(|p| if p < 0. { 10f64.powf(p / 20.) } else { p });
        ensure!(
            peak.is_none_or(|p| p > 0. && p <= 1.),
            "--peak needs a linear amplitude greater than 0 up to 1, or negative dBFS (e.g. --peak -1)"
        );
        ensure!(
            self.out
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("wav")),
            "audio output needs a .wav extension"
        );
        let (mut a, frames) =
            Audio::read_region(&self.file, self.offset, Some(self.seconds), |source, _| {
                let pad = self.rate.map_or(0, |target| radius(source, target));
                (pad, pad)
            })?;
        let source = a.rate;
        if let Some(target) = self.rate
            && source != target
        {
            a = convert(&a, frames, target)?;
        }
        let mut summary = a.summary();
        let max = a
            .left
            .iter()
            .chain(&a.right)
            .map(|v| v.abs())
            .fold(0f32, f32::max) as f64;
        // Preserve relative level without clipping above full scale. Both
        // channels always share the same gain, including quiet or silent clips.
        let gain = if max == 0. {
            1.
        } else {
            let ceiling = 32767. / 32768.;
            peak.map_or_else(|| (ceiling / max).min(1.), |p| p.min(ceiling) / max)
        };
        let encoded_peak = pcm16(&self.out, &a, gain)?;
        summary["output"] = json!(self.out);
        summary["format"] = json!("pcm16");
        summary["channels"] = json!(2);
        summary["source_rate"] = json!(source);
        summary["gain"] = json!(gain);
        summary["gain_db"] = json!(20. * gain.log10());
        summary["peak"] = json!(encoded_peak);
        Ok(summary)
    }
}

fn pcm16(path: &Path, a: &Audio, gain: f64) -> Result<f64> {
    let parent = audio::parent_dir(path);
    std::fs::create_dir_all(parent)?;
    let temp = tempfile::NamedTempFile::new_in(parent)?;
    let mut file = std::io::BufWriter::with_capacity(65536, temp.as_file());
    let mut writer = hound::WavWriter::new(
        &mut file,
        hound::WavSpec {
            channels: 2,
            sample_rate: a.rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )?;
    let mut max = 0;
    let scale = gain * 32768.;
    for (&l, &r) in a.left.iter().zip(&a.right) {
        for sample in [l, r] {
            let encoded = (sample as f64 * scale).round() as i16;
            writer.write_sample(encoded)?;
            max = max.max(encoded.unsigned_abs());
        }
    }
    writer.finalize()?;
    file.flush()?;
    drop(file);
    temp.persist(path)?;
    Ok(max as f64 / 32768.)
}

// 48 zero crossings per side at the slower clock. Cutoff leaves room for
// the four-term Blackman-Harris transition before the lower Nyquist limit.
fn radius(source: u32, target: u32) -> usize {
    if source == target {
        return 0;
    }
    (48 * source.max(target)).div_ceil(target) as usize
}

fn kernel(half: usize, cutoff: f64, phase: f64) -> Vec<f64> {
    let mut taps = Vec::with_capacity(half * 2);
    for i in 0..2 * half {
        let x = (i + 1) as f64 - half as f64 - phase;
        let w = mud::lab::blackman_harris(0.5 + 0.5 * x / half as f64);
        let c = if x == 0. {
            cutoff
        } else {
            (PI * cutoff * x).sin() / (PI * x)
        };
        taps.push(c * w);
    }
    let norm = 1. / taps.iter().sum::<f64>();
    for v in &mut taps {
        *v *= norm;
    }
    taps
}

fn gcd(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

pub(crate) fn convert(a: &Audio, frames: Range<usize>, target: u32) -> Result<Audio> {
    let source = a.rate;
    let count = audio::num_frames(frames.len() as f64 / source as f64, target)?;
    let half = radius(source, target);
    let width = half * 2;
    let cutoff = 0.92 * f64::from(target.min(source)) / f64::from(source);
    // Common rates have small rational periods (1 for 96→48, 160 for
    // 44.1→48). Bound memory for coprime clocks and interpolate phases.
    let phases = (target / gcd(source, target)).min(1024) as usize;
    let mut table = (0..=phases)
        .map(|_| None)
        .collect::<Vec<Option<Vec<f64>>>>();
    let mut out = Audio {
        left: Vec::with_capacity(count),
        right: Vec::with_capacity(count),
        rate: target,
    };
    let clock = target as usize;
    let row = |i: usize| kernel(half, cutoff, i as f64 / phases as f64);
    let mut scratch = vec![0.; width];
    for j in 0..count {
        let t = j * source as usize;
        let center = frames.start + t / clock;
        let u = (t % clock) * phases;
        let p = u / clock;
        let (lo, hi) = table.split_at_mut(p + 1);
        let taps = lo[p].get_or_insert_with(|| row(p));
        let h: &[f64] = if u.is_multiple_of(clock) {
            taps
        } else {
            let adjacent = hi[0].get_or_insert_with(|| row(p + 1));
            let frac = (u % clock) as f64 / clock as f64;
            for k in 0..width {
                scratch[k] = taps[k] + frac * (adjacent[k] - taps[k]);
            }
            &scratch
        };
        let first = (center + 1).saturating_sub(half);
        let skip = half.saturating_sub(center + 1);
        let len = (width - skip).min(a.frames() - first);
        let (l, r) = dot(
            &a.left[first..first + len],
            &a.right[first..first + len],
            &h[skip..skip + len],
        );
        ensure!(l.is_finite() && r.is_finite(), "non-finite resampled audio");
        out.left.push(l);
        out.right.push(r);
    }
    Ok(out)
}

#[inline]
fn dot(left: &[f32], right: &[f32], taps: &[f64]) -> (f32, f32) {
    // Independent sums allow vectorization without global fast-math.
    let mut l = [0.; 4];
    let mut r = [0.; 4];
    let n = taps.len() / 4 * 4;
    for ((a, b), h) in left
        .as_chunks::<4>()
        .0
        .iter()
        .zip(right.as_chunks::<4>().0)
        .zip(taps.as_chunks::<4>().0)
    {
        for k in 0..4 {
            l[k] += f64::from(a[k]) * h[k];
            r[k] += f64::from(b[k]) * h[k];
        }
    }
    for k in n..taps.len() {
        l[0] += f64::from(left[k]) * taps[k];
        r[0] += f64::from(right[k]) * taps[k];
    }
    (l.iter().sum::<f64>() as f32, r.iter().sum::<f64>() as f32)
}
