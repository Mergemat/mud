//! WAV files, test sources, parameter validation and sample-offset automation.
use crate::{compiler::Compiled, demo, native::Instance};
use anyhow::{Context, Result, bail, ensure};
pub(crate) mod midi;
pub(crate) mod performance;
mod wav;
use serde_json::{Value, json};
use std::{fs, path::Path};
pub(crate) use wav::{Input, Windows};

pub(crate) const MAX_FRAMES: usize = 24_000_000;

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
/// Map a nonnegative time to the closest frame, with ties going to the
/// later frame. Compare in the original units. Multiplication alone can
/// move a tie (e.g. .175 s at 44100 Hz) or an adjacent time across it.
pub(crate) fn nearest_frame(seconds: f64, rate: u32) -> usize {
    let hz = f64::from(rate);
    let left = (seconds * hz) as usize;
    let midpoint = (left as f64 + 0.5) / hz;
    left.saturating_add(usize::from(seconds >= midpoint))
}

pub fn num_frames(seconds: f64, rate: u32) -> Result<usize> {
    check_rate(rate)?;
    let n = nearest_frame(seconds, rate);
    ensure!(
        (1..=MAX_FRAMES).contains(&n),
        "duration must correspond to 1..{MAX_FRAMES} frames"
    );
    Ok(n)
}

pub(crate) const MAX_WINDOWS: usize = 16;

/// A half-open interval in seconds. Round the endpoints independently so
/// adjacent windows always meet at exactly the same sample, at every rate.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Window {
    pub(crate) start: f64,
    pub(crate) end: f64,
}

impl std::str::FromStr for Window {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let error = "expected START..END in seconds with 0 <= START < END";
        let (start, end) = value.split_once("..").ok_or(error)?;
        let start = start.trim().parse::<f64>().map_err(|_| error)?;
        let end = end.trim().parse::<f64>().map_err(|_| error)?;
        if !(start >= 0. && start < end && end.is_finite()) {
            return Err(error.into());
        }
        Ok(Self { start, end })
    }
}

impl Window {
    pub(crate) fn frames(&self, rate: u32) -> Result<std::ops::Range<usize>> {
        ensure!(
            self.start >= 0. && self.start < self.end && self.end.is_finite(),
            "expected 0 <= start < end in seconds"
        );
        let end = num_frames(self.end, rate)?;
        let start = nearest_frame(self.start, rate);
        ensure!(start < end, "window contains no samples at {rate} Hz");
        Ok(start..end)
    }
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
    pub fn selected(path: &Path, window: Option<Window>) -> Result<Self> {
        let Some(window) = window else {
            return Self::read(path);
        };
        let mut input = wav::Input::open(path)?;
        let span = input.selection(Some(window))?;
        let mut audio = Self {
            rate: input.rate(),
            left: Vec::new(),
            right: Vec::new(),
        };
        input.read(span, &mut audio)?;
        Ok(audio)
    }
    /// Reject oversized bundled assets before allocating their channel data.
    pub fn read_bundled(path: &Path, limit: usize) -> Result<Self> {
        let mut input = wav::Input::open(path)?;
        let frames = input.frames();
        ensure!(
            frames <= limit,
            "bundled sample {} exceeds the remaining {limit} frames",
            path.display()
        );
        let mut audio = Self {
            rate: input.rate(),
            left: Vec::new(),
            right: Vec::new(),
        };
        input.read(0..frames, &mut audio)?;
        Ok(audio)
    }

    pub fn read(path: &Path) -> Result<Self> {
        Self::read_region(path, 0., None, |_, _| (0, 0)).map(|(audio, _)| audio)
    }

    /// Only decode frames that overlap the main selection. A key ending
    /// before the selected start behaves like a disconnected input.
    pub fn read_key(path: &Path, rate: u32, offset: f64, frames: usize) -> Result<Self> {
        let mut input = wav::Input::open(path)?;
        ensure!(input.rate() == rate, "sidechain and input rates must match");
        ensure!(offset.is_finite() && offset >= 0., "invalid offset");
        let start = nearest_frame(offset, rate);
        let mut key = Self {
            left: Vec::new(),
            right: Vec::new(),
            rate,
        };
        if start < input.frames() && frames != 0 {
            input.read(start..(start + frames).min(input.frames()), &mut key)?;
        }
        Ok(key)
    }

    /// Read only the selection and its filter context. The callback takes
    /// the rate and first selected frame, and returns (leading, trailing)
    /// padding in frames. The returned range excludes the padding.
    pub fn read_region(
        path: &Path,
        offset: f64,
        seconds: Option<f64>,
        padding: impl FnOnce(u32, usize) -> (usize, usize),
    ) -> Result<(Self, std::ops::Range<usize>)> {
        let mut input = wav::Input::open(path)?;
        let total = input.frames();
        let rate = input.rate();
        ensure!(offset.is_finite() && offset >= 0., "invalid offset");
        let start = nearest_frame(offset, rate);
        ensure!(start < total, "offset exceeds input duration");
        let count = match seconds {
            Some(t) => num_frames(t, rate)?.min(total - start),
            None => total - start,
        };
        ensure!(
            count <= MAX_FRAMES,
            "input must contain 1..{MAX_FRAMES} frames"
        );
        let (before, after) = padding(rate, start);
        let first = start.saturating_sub(before);
        let end = (start + count + after).min(total);
        let wanted = start - first..start - first + count;
        let mut audio = Self {
            left: Vec::new(),
            right: Vec::new(),
            rate,
        };
        input.read(first..end, &mut audio)?;
        Ok((audio, wanted))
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
    /// Inspect the entire extension backwards. Silence can separate two echoes.
    /// Preserve all original frames, even a completely silent source.
    pub fn trim_tail(&mut self, original: usize, db: f64) -> Value {
        let padded = self.frames() - original;
        let threshold = 10f64.powf(db / 20.);
        let last = self.left[original..]
            .iter()
            .zip(&self.right[original..])
            .rposition(|(&l, &r)| f64::from(l.abs().max(r.abs())) > threshold);
        let guard = nearest_frame(0.25, self.rate);
        let target = last.map_or(0, |idx| idx + 1 + guard);
        let kept = padded.min(target);
        self.left.truncate(original + kept);
        self.right.truncate(original + kept);
        json!({"input_frames":original,"padded_frames":padded,"kept_frames":kept,
            "threshold_dbfs":db,"last_above_frame":last.map(|i|original+i),
            "guard_frames":guard,"guard_clipped":target>padded})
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
    if !p.choices.is_empty() {
        let num = raw.parse::<f32>().ok();
        let choice = p
            .choices
            .iter()
            .find(|c| c.label == raw || Some(c.value) == num)
            .with_context(|| {
                format!(
                    "{id} expects {}",
                    p.choices
                        .iter()
                        .map(|c| format!("{} ({})", c.label, c.value))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            })?;
        return Ok((i, choice.value));
    }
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
    let step = p.mapping.step;
    let value = if step > 0. {
        (p.min + ((value - p.min) / step).round() * step).clamp(p.min, p.max)
    } else {
        value
    };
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
    Midi(u16, f32),
    Position(f64),
    Bar(f64),
    Playing(bool),
    Meter(u8, u8),
    Loop(f64, f64),
}
pub type Event = (usize, Change);
/// Render from the live preset without modifying it. Remap control automation
/// as well as initial values. Each event reads the original source once.
pub fn apply_offline(c: &Compiled, params: &mut [f32], events: &mut Vec<Event>) {
    use crate::compiler::QualityValue;
    if c.offline_quality.is_empty() {
        return;
    }
    let index = |id: &str| c.params.iter().position(|p| p.id == id).unwrap();
    let initial = params.to_vec();
    let mut routes = Vec::new();
    for (id, value) in &c.offline_quality {
        let i = index(id);
        params[i] = match value {
            QualityValue::Fixed(n) => *n as f32,
            QualityValue::Param(source) => {
                let j = index(source);
                routes.push((j, i));
                initial[j]
            }
        };
    }
    for event in std::mem::take(events) {
        if let (at, Change::Control(i, v)) = event {
            for &(source, target) in &routes {
                if source == i {
                    events.push((at, Change::Control(target, v)));
                }
            }
            if c.offline_quality.contains_key(&c.params[i].id) {
                continue;
            }
        }
        events.push(event);
    }
}
fn musical_event(c: &Compiled, assignment: &str) -> Result<Change> {
    let (key, value) = assignment
        .split_once('=')
        .context("expected @note60=100 or @ppq=8")?;
    let ppq = |s: &str| -> Result<f64> {
        let v = s.parse::<f64>()?;
        ensure!(
            v.abs() <= 1e9,
            "expected a finite position within ±1 billion quarter notes"
        );
        Ok(v)
    };
    match key {
        "@ppq" => return Ok(Change::Position(ppq(value)?)),
        "@barStart" => return Ok(Change::Bar(ppq(value)?)),
        "@playing" => return Ok(Change::Playing(value.parse::<bool>()?)),
        "@meter" => {
            let (top, bottom) = value.split_once('/').context("expected @meter=7/8")?;
            let (top, bottom) = (top.parse::<u8>()?, bottom.parse::<u8>()?);
            ensure!(
                top > 0 && bottom.is_power_of_two(),
                "invalid time signature"
            );
            return Ok(Change::Meter(top, bottom));
        }
        "@loop" => {
            if value == "off" {
                return Ok(Change::Loop(0., 0.));
            }
            let (start, end) = value
                .split_once("..")
                .context("expected @loop=4..8 or @loop=off")?;
            let (start, end) = (ppq(start)?, ppq(end)?);
            ensure!(end > start, "loop end must follow start");
            return Ok(Change::Loop(start, end));
        }
        _ => {}
    }
    ensure!(c.midi, "processor does not read MIDI");
    let (key, ch) = key.split_once('/').unwrap_or((key, "1"));
    let ch = ch.parse::<u16>()?;
    ensure!((1..=16).contains(&ch), "MIDI channel must be 1..16");
    let index = (ch - 1) * 512;
    if key == "@bend" {
        let bend = value.parse::<i16>()?;
        ensure!(
            (-8192..=8191).contains(&bend),
            "MIDI bend must be -8192..8191"
        );
        return Ok(Change::Midi(index + 256, f32::from(bend) / 8192.));
    }
    let v = value.parse::<u8>()?;
    ensure!(v < 128, "MIDI number and value must be 0..127");
    let id = if key == "@pressure" {
        257
    } else {
        let (base, n) = if let Some(n) = key.strip_prefix("@note") {
            (0, n)
        } else if let Some(n) = key.strip_prefix("@cc") {
            (128, n)
        } else if let Some(n) = key.strip_prefix("@poly") {
            (258, n)
        } else {
            bail!("unknown automation event {key}")
        };
        let n = n.parse::<u16>()?;
        ensure!(n < 128, "MIDI number and value must be 0..127");
        base + n
    };
    Ok(Change::Midi(index + id, f32::from(v) / 127.))
}
pub fn events(c: &Compiled, raw: &[String], audio: &Audio) -> Result<Vec<Event>> {
    let mut events = Vec::new();
    for item in raw {
        let (at, set) = item
            .split_once(':')
            .context("expected --at seconds:param=value")?;
        let time = at.parse::<f64>()?;
        let offset = nearest_frame(time, audio.rate);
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
        } else if set.starts_with('@') {
            musical_event(c, set)?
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
    /// Stop the aligned output here. Use any real input through the latency
    /// before padding beyond EOF. A measurement boundary is not a release.
    AlignedUntil(usize),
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
        self.render_with_side(audio, pass, vec![])
    }
    pub fn render_with_side(
        &mut self,
        audio: &mut Audio,
        pass: Pass<'_>,
        side: Vec<Audio>,
    ) -> Result<f64> {
        self.render_tracking(audio, pass, side, &[], &mut Vec::new())
    }
    /// Snapshot scalar observations at display boundaries, without storing
    /// per-sample channels or rendering the processor a second time.
    pub fn render_tracking(
        &mut self,
        audio: &mut Audio,
        pass: Pass<'_>,
        mut side: Vec<Audio>,
        checkpoints: &[usize],
        scalar_frames: &mut Vec<Vec<f32>>,
    ) -> Result<f64> {
        let slots = if checkpoints.is_empty() {
            0
        } else {
            self.read_observations(&mut [])
        };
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
            Timing::Aligned | Timing::AlignedUntil(_) => {
                let end = if let Timing::AlignedUntil(end) = timing {
                    end
                } else {
                    audio.frames()
                };
                ensure!(end <= audio.frames(), "measurement ends past the input");
                let n = end + latency;
                ensure!(
                    n <= MAX_FRAMES,
                    "input plus latency exceeds {MAX_FRAMES} frames"
                );
                audio.left.resize(n, 0.);
                audio.right.resize(n, 0.);
                latency
            }
        };
        for aux in &mut side {
            ensure!(
                aux.rate == audio.rate,
                "sidechain and input rates must match"
            );
            aux.left.resize(audio.frames(), 0.);
            aux.right.resize(audio.frames(), 0.);
        }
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
                    Change::Midi(i, v) => self.midi(i, v),
                    Change::Position(v) => self.position(0, v, 0.),
                    Change::Playing(v) => self.position(1, f64::from(v), 0.),
                    Change::Meter(a, b) => self.position(2, a.into(), b.into()),
                    Change::Loop(a, b) => self.position(3, a, b),
                    Change::Bar(v) => self.position(4, v, 0.),
                }
                next += 1;
            }
            let end = (start + block)
                .min(audio.frames())
                .min(events.get(next).map_or(usize::MAX, |e| e.0));
            let checkpoint = if slots == 0 {
                None
            } else {
                checkpoints.get(scalar_frames.len()).map(|n| n + skip)
            };
            let end = end.min(checkpoint.unwrap_or(usize::MAX));
            ensure!(end > start, "snapshot frames must increase");
            let n = end - start;
            let l = &mut audio.left[start..end];
            let r = &mut audio.right[start..end];
            if let (Some(index), Some((a, b))) = (tap, &mut taps) {
                self.process_with_side(
                    l,
                    r,
                    &params,
                    Some((index, &mut a[..n], &mut b[..n])),
                    &side,
                    start,
                );
                l.copy_from_slice(&a[..n]);
                r.copy_from_slice(&b[..n]);
            } else {
                self.process_with_side(l, r, &params, None, &side, start);
            }
            if self.midi_output.is_some() {
                self.capture_midi(start)?;
            }
            if Some(end) == checkpoint {
                let mut values = vec![0.; slots];
                self.read_observations(&mut values);
                scalar_frames.push(values);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_and_cli_times_select_the_same_sample() {
        for rate in [44100, 48000, 96000, 192000] {
            for i in (0..100_000).step_by(137) {
                let middle = (i as f64 + 0.5) / f64::from(rate);
                for time in [middle.next_down(), middle, middle.next_up()] {
                    let text = time.to_string();
                    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
                    assert_eq!(
                        nearest_frame(json.as_f64().unwrap(), rate),
                        nearest_frame(text.parse().unwrap(), rate),
                        "{text} at {rate} Hz"
                    );
                }
            }
        }
    }

    #[test]
    fn half_frames_distinguish_adjacent_times_at_all_common_rates() {
        for rate in [
            8000, 11025, 22050, 44100, 48000, 88200, 96000, 176400, 192000,
        ] {
            for i in (0..10_000).chain([MAX_FRAMES - 1, MAX_FRAMES, 1_000_000_000]) {
                let middle = (i as f64 + 0.5) / f64::from(rate);
                assert_eq!(nearest_frame(middle.next_down(), rate), i);
                assert_eq!(nearest_frame(middle, rate), i + 1);
                assert_eq!(nearest_frame(middle.next_up(), rate), i + 1);
            }
        }
        for invalid in [0., -1., f64::NAN, f64::INFINITY, f64::MAX] {
            assert!(num_frames(invalid, 48000).is_err());
        }
    }
}
