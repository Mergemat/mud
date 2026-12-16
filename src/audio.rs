//! Wave files, test sources, parameter validation and sample-offset automation.
use crate::{compiler::Compiled, demo, native::Instance};
use anyhow::{Context, Result, bail, ensure};
use hound::{SampleFormat, WavReader};
use serde_json::{Value, json};
use std::{fs, path::Path};

const MAX_FRAMES: usize = 24_000_000;

#[derive(Debug, Clone)]
pub struct Audio {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    pub rate: u32,
}
pub fn check_rate(rate: u32) -> Result<()> {
    ensure!(
        (8000..=192000).contains(&rate),
        "sample rate must be 8000..192000 Hz"
    );
    Ok(())
}
pub fn check_block(block: usize) -> Result<()> {
    ensure!(
        (1..=65536).contains(&block),
        "block must be 1..65536 frames"
    );
    Ok(())
}
pub fn check_fft(fft: usize) -> Result<()> {
    ensure!(
        (16..=262144).contains(&fft) && fft.is_power_of_two(),
        "FFT size must be a power of 2 from 16 to 262144"
    );
    Ok(())
}
pub fn num_frames(seconds: f64, rate: u32) -> Result<usize> {
    check_rate(rate)?;
    let n = (seconds * rate as f64).round() as usize;
    ensure!(
        (1..=MAX_FRAMES).contains(&n),
        "duration must correspond to 1..{MAX_FRAMES} frames"
    );
    Ok(n)
}

// Retain the original noise sequence. A separate seed for the right channel
// keeps both channels reproducible even when a render's duration changes.
fn white_noise(mut state: u64) -> impl FnMut() -> f32 {
    move || {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((state >> 40) as f32) * (2.0 / 16_777_216.) - 1.0
    }
}

impl Audio {
    pub fn frames(&self) -> usize {
        self.left.len()
    }
    pub fn read(path: &Path) -> Result<Self> {
        Self::read_region(path, 0., None, |_| 0).map(|(audio, _)| audio)
    }

    /// Read only the selected frames and optional filter context. The returned
    /// range indexes the selected frames in the decoded audio, excluding guards.
    pub fn read_region(
        path: &Path,
        offset: f64,
        seconds: Option<f64>,
        padding: impl FnOnce(u32) -> usize,
    ) -> Result<(Self, std::ops::Range<usize>)> {
        let mut f =
            WavReader::open(path).with_context(|| format!("opening WAV {}", path.display()))?;
        let s = f.spec();
        check_rate(s.sample_rate)?;
        ensure!(
            s.channels == 1 || s.channels == 2,
            "expected a mono or stereo WAV"
        );
        let total = f.duration() as usize;
        ensure!(total > 0, "input WAV is empty");
        let ch = s.channels as usize;
        ensure!(f.len() as usize == total * ch, "incomplete WAV frames");
        ensure!(offset.is_finite() && offset >= 0., "invalid offset");
        let start = (offset * s.sample_rate as f64).round() as usize;
        ensure!(start < total, "offset exceeds input duration");
        let count = match seconds {
            Some(t) => num_frames(t, s.sample_rate)?.min(total - start),
            None => total - start,
        };
        ensure!(
            count <= MAX_FRAMES,
            "input must contain 1..{MAX_FRAMES} frames"
        );
        let pad = padding(s.sample_rate);
        let first = start.saturating_sub(pad);
        let n = (start + count + pad).min(total) - first;
        let wanted = start - first..start - first + count;
        // Hound's seek assumes valid bits == storage width. In particular
        // 24 valid bits can occupy either three or four bytes in WAVE_EXTENSIBLE.
        let skip = if first == 0 || !matches!(s.bits_per_sample, 16 | 32) {
            first * ch
        } else {
            f.seek(u32::try_from(first)?)?;
            0
        };
        let mut left = Vec::with_capacity(n);
        let mut right = Vec::with_capacity(n);
        let mut put = |i: usize, v: f32| -> Result<()> {
            ensure!(
                v.is_finite(),
                "non-finite audio at sample {}",
                first * ch + i
            );
            if s.channels == 1 || i.is_multiple_of(2) {
                left.push(v)
            } else {
                right.push(v)
            }
            Ok(())
        };
        match s.sample_format {
            SampleFormat::Float => {
                for (i, x) in f.samples::<f32>().skip(skip).take(n * ch).enumerate() {
                    put(i, x?)?;
                }
            }
            SampleFormat::Int => {
                ensure!(
                    (1..=32).contains(&s.bits_per_sample),
                    "unsupported PCM bit depth"
                );
                let scale = 2f32.powi(1 - s.bits_per_sample as i32);
                for (i, x) in f.samples::<i32>().skip(skip).take(n * ch).enumerate() {
                    put(i, x? as f32 * scale)?;
                }
            }
        }
        if s.channels == 1 {
            right.clone_from(&left);
        }
        ensure!(right.len() == n && left.len() == n, "incomplete WAV frames");
        Ok((
            Self {
                left,
                right,
                rate: s.sample_rate,
            },
            wanted,
        ))
    }
    pub fn write(&self, path: &Path) -> Result<()> {
        ensure!(
            path.extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("wav")),
            "audio output needs a .wav extension"
        );
        ensure!(
            self.left.len() == self.right.len(),
            "unbalanced channel sizes"
        );
        let parent = parent_dir(path);
        fs::create_dir_all(parent)?;
        let tmp = tempfile::NamedTempFile::new_in(parent)?;
        // Plain IEEE_FLOAT (format 3) keeps legacy WAV readers interoperable.
        // Lengths are bounded by MAX_FRAMES. Float samples retain headroom over 0 dBFS.
        use std::io::Write;
        let frames = u32::try_from(self.frames())?;
        let bytes = frames.checked_mul(8).context("WAV too large")?;
        let mut f = std::io::BufWriter::with_capacity(65536, tmp.as_file());
        f.write_all(b"RIFF")?;
        f.write_all(&(50 + bytes).to_le_bytes())?;
        f.write_all(b"WAVEfmt ")?;
        f.write_all(&18u32.to_le_bytes())?;
        f.write_all(&3u16.to_le_bytes())?;
        f.write_all(&2u16.to_le_bytes())?;
        f.write_all(&self.rate.to_le_bytes())?;
        f.write_all(&(self.rate * 8).to_le_bytes())?;
        f.write_all(&8u16.to_le_bytes())?;
        f.write_all(&32u16.to_le_bytes())?;
        f.write_all(&0u16.to_le_bytes())?;
        f.write_all(b"fact")?;
        f.write_all(&4u32.to_le_bytes())?;
        f.write_all(&frames.to_le_bytes())?;
        f.write_all(b"data")?;
        f.write_all(&bytes.to_le_bytes())?;
        for (&l, &r) in self.left.iter().zip(&self.right) {
            ensure!(l.is_finite() && r.is_finite(), "non-finite output");
            f.write_all(&l.to_le_bytes())?;
            f.write_all(&r.to_le_bytes())?;
        }
        f.flush()?;
        drop(f);
        tmp.persist(path)?;
        Ok(())
    }

    pub fn generate(
        signal: &str,
        seconds: f64,
        rate: u32,
        freq: f64,
        amp: f32,
        seed: u64,
    ) -> Result<Self> {
        use std::f64::consts::TAU;
        let n = num_frames(seconds, rate)?;
        ensure!(
            amp.is_finite() && (0.0..=16.0).contains(&amp),
            "amplitude must be 0..16"
        );
        let sr = rate as f64;
        let mut audio = match signal {
            "demo" => {
                let (left, right) = demo::demo(n, rate);
                Self { left, right, rate }
            }
            "silence" | "noise" | "stereo-noise" | "sine" | "impulse" | "sweep" | "square"
            | "two-tone" | "pink" => {
                if matches!(signal, "sine" | "square" | "two-tone") {
                    ensure!(
                        freq > 0. && freq * (if signal == "two-tone" { 1.2 } else { 1. }) < sr / 2.,
                        "oscillator must be above DC and below Nyquist"
                    );
                }
                let mut noise = white_noise(seed);
                let mut pink = [0.; 5];
                let k = (f64::min(20_000., sr * 0.475) / 20.).ln() / (n as f64 / sr);
                let mut left = Vec::with_capacity(n);
                for i in 0..n {
                    let t = i as f64 / sr;
                    let ph = TAU * freq * t;
                    left.push(match signal {
                        "impulse" => f32::from(i == 0),
                        "noise" | "stereo-noise" => noise(),
                        "pink" => {
                            let w = noise();
                            for (y, r) in pink.iter_mut().zip([0.998, 0.989, 0.95, 0.8, 0.3]) {
                                *y = r * *y + (1f32 - r * r).sqrt() * w;
                            }
                            pink.iter().sum::<f32>() * 0.15
                        }
                        "sweep" => (TAU * 20. * (k * t).exp_m1() / k).sin() as f32,
                        "sine" => ph.sin() as f32,
                        "square" => {
                            if (freq * t).fract() < 0.5 {
                                1.
                            } else {
                                -1.
                            }
                        }
                        "two-tone" => ((ph.sin() + (ph * 1.2).sin()) * 0.5) as f32,
                        _ => 0.,
                    });
                }
                let right = if signal == "stereo-noise" {
                    std::iter::repeat_with(white_noise(seed ^ 0x9e37_79b9_7f4a_7c15))
                        .take(n)
                        .collect()
                } else {
                    left.clone()
                };
                Self { left, right, rate }
            }
            _ => bail!(
                "unknown signal {signal}. Try sine, impulse, sweep, noise, stereo-noise, pink, square, two-tone, silence or demo"
            ),
        };
        audio.scale(amp)?;
        Ok(audio)
    }
    pub fn scale(&mut self, value: f32) -> Result<()> {
        ensure!(value.is_finite(), "invalid gain");
        for x in self.left.iter_mut().chain(&mut self.right) {
            *x *= value;
        }
        Ok(())
    }
    pub fn tail(&mut self, seconds: f64) -> Result<()> {
        if seconds == 0. {
            return Ok(());
        }
        let n = self.frames() + num_frames(seconds, self.rate)?;
        ensure!(
            n <= MAX_FRAMES,
            "input plus tail exceeds {MAX_FRAMES} frames"
        );
        self.left.resize(n, 0.);
        self.right.resize(n, 0.);
        Ok(())
    }
    pub fn summary(&self) -> Value {
        json!({"frames":self.frames(),"rate":self.rate,"seconds":self.frames() as f64/self.rate as f64})
    }
}
pub fn parent_dir(p: &Path) -> &Path {
    p.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}
pub fn write_file(path: &Path, data: impl AsRef<[u8]>) -> Result<()> {
    use std::io::Write;
    let parent = parent_dir(path);
    fs::create_dir_all(parent)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(data.as_ref())?;
    tmp.persist(path)?;
    Ok(())
}

pub fn assignment(c: &Compiled, s: &str) -> Result<(usize, f32)> {
    let (id, raw) = s.split_once('=').context("expected parameter=value")?;
    let i = c.params.iter().position(|p| p.id == id).with_context(|| {
        format!(
            "unknown parameter {id}. Choices: {}",
            c.params
                .iter()
                .map(|p| p.id.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )
    })?;
    let p = &c.params[i];
    let value = raw
        .parse::<f32>()
        .with_context(|| format!("invalid value for {id}"))?;
    ensure!(
        value.is_finite() && (p.min..=p.max).contains(&value),
        "{id} must be {}..{} {}",
        p.min,
        p.max,
        p.unit
    );
    Ok((i, value))
}

pub fn settings(c: &Compiled, sets: &[String]) -> Result<Vec<f32>> {
    let mut params: Vec<_> = c.params.iter().map(|p| p.default).collect();
    for set in sets {
        let (i, v) = assignment(c, set)?;
        params[i] = v;
    }
    Ok(params)
}

pub fn tempo_value(s: &str) -> std::result::Result<f64, String> {
    s.parse::<f64>()
        .ok()
        .filter(|v| (1.0..=1000.0).contains(v))
        .ok_or_else(|| "tempo must be 1..1000 BPM".to_owned())
}
#[derive(Clone, Copy)]
pub enum Change {
    Control(usize, f32),
    Tempo(Option<f64>),
}
pub type Event = (usize, Change);
pub fn events(c: &Compiled, raw: &[String], audio: &Audio) -> Result<Vec<Event>> {
    let mut events = Vec::new();
    for item in raw {
        let (at, set) = item
            .split_once(':')
            .context("expected --at seconds:param=value")?;
        let time = at.parse::<f64>()?;
        let offset = (time * audio.rate as f64).round() as usize;
        ensure!(
            time >= 0. && offset < audio.frames(),
            "automation time outside render"
        );
        let change = if let Some(value) = set.strip_prefix("@bpm=") {
            Change::Tempo(if value == "off" {
                None
            } else {
                Some(tempo_value(value).map_err(anyhow::Error::msg)?)
            })
        } else {
            let (i, v) = assignment(c, set)?;
            Change::Control(i, v)
        };
        events.push((offset, change));
    }
    events.sort_by_key(|event| event.0);
    Ok(events)
}
/// How an offline pass accounts for algorithmic latency. All event offsets
/// are on the original input timeline, including with compensation.
#[derive(Default, Clone, Copy)]
pub enum Timing {
    #[default]
    Raw,
    /// Finite source. Continue with silence for the declared latency.
    Aligned,
    /// The probe already includes extra excitation through the latency.
    Sustained,
}
impl Timing {
    pub fn align(yes: bool) -> Self {
        if yes { Self::Aligned } else { Self::Raw }
    }
}

/// One independent pass over stereo audio. The same prepared DSP can be
/// reused across settings. No caller has to reset state between passes.
pub struct Pass<'a> {
    pub params: Vec<f32>,
    pub block: usize,
    pub bpm: Option<f64>,
    pub events: &'a [Event],
    pub tap: Option<usize>,
    pub timing: Timing,
}
impl Default for Pass<'_> {
    fn default() -> Self {
        Self {
            params: Vec::new(),
            block: 128,
            bpm: None,
            events: &[],
            tap: None,
            timing: Timing::Raw,
        }
    }
}

impl Instance<'_> {
    /// Time in the processing loop only. File I/O, setup and latency
    /// compensation are outside the interval.
    pub fn render(&mut self, audio: &mut Audio, pass: Pass<'_>) -> Result<f64> {
        let Pass {
            mut params,
            block,
            bpm,
            events,
            tap,
            timing,
        } = pass;
        check_block(block)?;
        ensure!(
            audio.left.len() == audio.right.len(),
            "unequal channel lengths"
        );
        self.start(audio.rate, bpm)?;
        let latency = self.latency_samples();
        let skip = match timing {
            Timing::Raw => 0,
            Timing::Aligned => {
                if latency > 0 {
                    let n = audio.frames() + latency;
                    ensure!(
                        n <= MAX_FRAMES,
                        "input plus latency exceeds {MAX_FRAMES} frames"
                    );
                    audio.left.resize(n, 0.);
                    audio.right.resize(n, 0.);
                }
                latency
            }
            Timing::Sustained => {
                ensure!(
                    audio.frames() > latency,
                    "stimulus shorter than processor latency"
                );
                latency
            }
        };
        let mut taps = tap.map(|_| (vec![0.; block], vec![0.; block]));
        let t = std::time::Instant::now();
        let mut start = 0;
        let mut next = 0;
        while start < audio.frames() {
            while let Some(&(offset, change)) = events.get(next) {
                if offset > start {
                    break;
                }
                match change {
                    Change::Control(i, v) => params[i] = v,
                    Change::Tempo(bpm) => self.set_tempo(bpm)?,
                }
                next += 1;
            }
            let end = (start + block)
                .min(audio.frames())
                .min(events.get(next).map_or(usize::MAX, |e| e.0));
            let n = end - start;
            let l = &mut audio.left[start..end];
            let r = &mut audio.right[start..end];
            if let (Some(index), Some((a, b))) = (tap, &mut taps) {
                self.process(l, r, &params, Some((index, &mut a[..n], &mut b[..n])));
                l.copy_from_slice(&a[..n]);
                r.copy_from_slice(&b[..n]);
            } else {
                self.process(l, r, &params, None);
            }
            start = end;
        }
        let elapsed = t.elapsed().as_secs_f64() * 1000.;
        if skip != 0 {
            for ch in [&mut audio.left, &mut audio.right] {
                ch.copy_within(skip.., 0);
                ch.truncate(ch.len() - skip);
            }
        }
        Ok(elapsed)
    }
}
