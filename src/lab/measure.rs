//! Offline reductions on a single measured stream. The caller chooses the
//! source (raw samples or DSP output), channel and time range.
use super::{Band, Peak, check_finite, check_rate, db};
use anyhow::{Result, ensure};
use rustfft::{FftPlanner, num_complex::Complex64};
use serde_json::{Value, json};
use std::{f64::consts::TAU, sync::OnceLock};

#[derive(Default)]
pub struct StreamStats {
    frames: usize,
    sum: f64,
    squares: f64,
    peak: Peak,
    min: f32,
    max: f32,
    step: Peak,
    third: Peak,
    last: f64,
    prev_step: f64,
    prev_second: f64,
}

impl StreamStats {
    /// The difference history and absolute peak positions span every read.
    pub fn push(&mut self, samples: &[f32]) -> Result<()> {
        check_finite(samples)?;
        for &sample in samples {
            let i = self.frames;
            let x = f64::from(sample);
            self.sum += x;
            self.squares += x * x;
            self.peak.track(i, x.abs());
            self.min = if i == 0 { sample } else { self.min.min(sample) };
            self.max = if i == 0 { sample } else { self.max.max(sample) };
            let step = x - self.last;
            let second = step - self.prev_step;
            if i >= 1 {
                self.step.track(i, step.abs());
            }
            if i >= 3 {
                self.third.track(i, (second - self.prev_second).abs());
            }
            self.last = x;
            self.prev_step = step;
            self.prev_second = second;
            self.frames += 1;
        }
        Ok(())
    }

    fn rms(&self) -> f64 {
        (self.squares / self.frames as f64).sqrt()
    }

    pub fn report(&self, rate: u32, reference: Option<&Self>) -> Result<Value> {
        check_rate(rate)?;
        let n = self.frames;
        ensure!(n >= 4, "measure needs at least four samples");
        let frame = (self.peak.value > 0.).then_some(self.peak.frame);
        let rms = self.rms();
        let mut v = json!({
            "sample_rate":rate, "frames":n, "mean":self.sum/n as f64, "sum":self.sum,
            "min":self.min,"max":self.max, "last":self.last as f32, "peak":self.peak.value,"peak_frame":frame,
            "rms":rms, "rms_dbfs":db(rms),
            "max_step":edge(&self.step,reference.map(|r|&r.step),rate),
            "max_third_difference":edge(&self.third,reference.map(|r|&r.third),rate),
        });
        if let Some(r) = reference {
            ensure!(r.frames == n, "reference length mismatch");
            v["reference_rms"] = json!(r.rms());
            v["gain_db"] = json!(db(rms / r.rms()));
        }
        Ok(v)
    }
}

fn edge(x: &Peak, reference: Option<&Peak>, rate: u32) -> Value {
    let frame = (x.value > 0.).then_some(x.frame);
    let mut v =
        json!({"delta":x.value, "frame":frame, "at_s":frame.map(|i|i as f64 / rate as f64)});
    if let Some(r) = reference {
        v["reference_delta"] = json!(r.value);
        v["ratio"] = json!((r.value > 0.).then(|| x.value / r.value));
    }
    v
}

pub fn measure(
    samples: &[f32],
    reference: Option<&[f32]>,
    rate: u32,
    freq: Option<f64>,
    guard_hz: Option<f64>,
    bands: &[Band],
) -> Result<Value> {
    let n = samples.len();
    let mut data = StreamStats::default();
    data.push(samples)?;
    let mut dry = StreamStats::default();
    if let Some(x) = reference {
        dry.push(x)?;
    }
    let mut v = data.report(rate, reference.map(|_| &dry))?;
    let sr = f64::from(rate);
    let bin = sr / n as f64;
    let guard = guard_hz.unwrap_or(4. * bin);
    if let Some(f) = freq {
        ensure!(
            f > 0. && f <= sr / 4.,
            "choose a positive --freq with at least four samples per cycle"
        );
        ensure!(
            f / bin >= 9. && n >= 128,
            "select at least nine complete cycles and 128 samples for --freq"
        );
        ensure!(
            guard >= bin && guard < f * 0.5,
            "use --guard-hz of at least one bin ({bin:.4} Hz) and below half the fundamental"
        );
    } else {
        ensure!(guard_hz.is_none(), "--guard-hz requires --freq");
    }
    ensure!(bands.len() <= 32, "use at most 32 bands");
    for &Band(lo, hi) in bands {
        ensure!(
            lo >= 0. && lo < hi && hi <= sr * 0.5,
            "each band must lie between DC and Nyquist"
        );
        ensure!(
            (lo / bin).ceil() <= (hi / bin).floor(),
            "no FFT bin in {lo}..{hi} Hz. Widen the band or select a longer window"
        );
    }

    if freq.is_none() && bands.is_empty() {
        return Ok(v);
    }

    // Use the actual record length: bin centres and guard widths must not
    // move when the same data is presented with different display options.
    ensure!(
        (16..=1_048_576).contains(&n),
        "select 16..1048576 frames with --window for a spectral measurement"
    );
    let fft = FftPlanner::<f64>::new().plan_fft_forward(n);
    let power = |x: &[f32]| {
        let mut bins: Vec<_> = x
            .iter()
            .enumerate()
            .map(|(i, &a)| {
                let w = blackman_harris(i as f64 / (n - 1) as f64);
                Complex64::new(w * f64::from(a), 0.)
            })
            .collect();
        fft.process(&mut bins);
        Spectrum::new(&bins, bin)
    };
    let p = power(samples);
    let total = p.total;
    v["bin_hz"] = json!(bin);
    let mut harmonics = None;
    if let Some(f) = freq {
        let outside: f64 = p
            .power
            .iter()
            .enumerate()
            .filter(|(i, _)| {
                let hz = *i as f64 * bin;
                (hz - (hz / f).round() * f).abs() > guard
            })
            .map(|(_, power)| power)
            .sum();
        let (mut report, cycle) = periods(samples, sr / f);
        report["freq_hz"] = json!(f);
        report["guard_hz"] = json!(guard);
        report["off_harmonic_fraction"] = json!((total > 0.).then(|| outside / total));
        report["off_harmonic_db"] = json!(db((outside / total).sqrt()));
        v["periodic"] = report;
        if !bands.is_empty() {
            let mut bins: Vec<_> = cycle.into_iter().map(|a| Complex64::new(a, 0.)).collect();
            FftPlanner::<f64>::new()
                .plan_fft_forward(bins.len())
                .process(&mut bins);
            harmonics = Some(Spectrum::new(&bins, f));
        }
    }
    if !bands.is_empty() {
        let reference = reference.map(power);
        let mut rows = Vec::new();
        for &band @ Band(lo, hi) in bands {
            let (energy, center) = p.centroid(band);
            let mut row = json!({"low_hz":lo, "high_hz":hi, "centroid_hz":center, "power_pct":(total>0.).then(||100.*energy/total)});
            if let Some(r) = &reference {
                let (_, dry) = r.centroid(band);
                row["reference_centroid_hz"] = json!(dry);
                row["shift_hz"] = json!(center.zip(dry).map(|(a, b)| a - b));
            }
            if let Some(h) = &harmonics {
                row["harmonic_centroid_hz"] = json!(h.centroid(band).1);
            }
            rows.push(row);
        }
        v["bands"] = Value::Array(rows);
    }
    Ok(v)
}

struct Spectrum {
    power: Vec<f64>,
    total: f64,
    spacing: f64,
}

impl Spectrum {
    fn new(bins: &[Complex64], spacing: f64) -> Self {
        let n = bins.len();
        let power: Vec<_> = (0..=n / 2)
            .map(|i| bins[i].norm_sqr() * if i == 0 || i * 2 == n { 1. } else { 2. })
            .collect();
        Self {
            total: power.iter().sum(),
            power,
            spacing,
        }
    }

    fn centroid(&self, Band(lo, hi): Band) -> (f64, Option<f64>) {
        let mut power = 0.;
        let mut moment = 0.;
        let start = (lo / self.spacing).ceil() as usize;
        let end = self
            .power
            .len()
            .min((hi / self.spacing).floor() as usize + 1);
        for i in start..end {
            let level = self.power[i];
            power += level;
            moment += level * (i as f64 * self.spacing);
        }
        // Ignore bands containing only FFT roundoff.
        (power, (power > self.total * 1e-12).then(|| moment / power))
    }
}

pub fn blackman_harris(phase: f64) -> f64 {
    let w = TAU * phase;
    0.35875 - 0.48829 * w.cos() + 0.14128 * (2. * w).cos() - 0.01168 * (3. * w).cos()
}

// Fractional periods need the same phase grid for every cycle. Nearest
// samples can masquerade as both modulation and distortion on a clean sine.
// Reuse the two neighboring fractional-delay kernels for each interpolation.
const RADIUS: usize = 24;
const PHASES: usize = 2048;
type Kernel = [f64; 2 * RADIUS];

fn kernels() -> &'static [Kernel] {
    static TABLE: OnceLock<Vec<Kernel>> = OnceLock::new();
    TABLE.get_or_init(|| {
        (0..=PHASES)
            .map(|i| {
                let frac = i as f64 / PHASES as f64;
                let mut taps: Kernel = std::array::from_fn(|k| {
                    let d = (k + 1) as f64 - RADIUS as f64 - frac;
                    let x = d * std::f64::consts::PI;
                    if x == 0. {
                        1.
                    } else {
                        x.sin() / x * blackman_harris(0.5 + 0.5 * d / RADIUS as f64)
                    }
                });
                let sum: f64 = taps.iter().sum();
                for t in &mut taps {
                    *t /= sum;
                }
                taps
            })
            .collect()
    })
}

fn interpolate(samples: &[f32], frame: f64) -> f64 {
    let at = frame as usize;
    let base = f64::from(samples[at]);
    if frame.fract() == 0. {
        return base;
    }
    let phase = frame.fract() * PHASES as f64;
    let i = phase as usize;
    let table = kernels();
    let (a, b) = (&table[i], &table[i + 1]);
    let start = at + 1 - RADIUS;
    let mut value = base;
    for (k, &x) in samples[start..start + 2 * RADIUS].iter().enumerate() {
        let w = a[k] + phase.fract() * (b[k] - a[k]);
        value += w * (f64::from(x) - base);
    }
    value
}

// Fold complete periods only. Online variance across each phase gives
// residual energy without subtracting nearly equal large spectral powers.
fn periods(samples: &[f32], period: f64) -> (Value, Vec<f64>) {
    let margin = if period.fract() == 0. { 0 } else { RADIUS };
    let count = ((samples.len() - 2 * margin) as f64 / period).floor() as usize;
    let points = period.ceil() as usize;
    let mut cycle = vec![0.; points];
    let mut residual = 0.;
    let mut levels = Vec::with_capacity(count);
    for j in 0..count {
        let mut mean = 0.;
        let mut energy = 0.;
        for (k, avg) in cycle.iter_mut().enumerate() {
            let pos = margin as f64 + j as f64 * period + k as f64 * (period / points as f64);
            let x = interpolate(samples, pos);
            let delta = x - *avg;
            *avg += delta / (j + 1) as f64;
            residual += delta * (x - *avg);
            let update = x - mean;
            mean += update / (k + 1) as f64;
            energy += update * (x - mean);
        }
        levels.push((energy / points as f64).sqrt());
    }
    let dc = cycle.iter().sum::<f64>() / points as f64;
    let coherent = cycle.iter().map(|x| (x - dc).powi(2)).sum::<f64>() * count as f64;
    levels.sort_unstable_by(f64::total_cmp);
    let percentile = |q: f64| {
        let t = q * (count - 1) as f64;
        let (a, b) = (levels[t.floor() as usize], levels[t.ceil() as usize]);
        db(a).zip(db(b)).map(|(lo, hi)| lo + t.fract() * (hi - lo))
    };
    let (low, high) = (percentile(0.05), percentile(0.95));
    let fraction = residual / (coherent + residual);
    (
        json!({
            "cycles":count,"margin_frames":margin, "residual_fraction":super::finite(fraction),
            "residual_db":db(fraction.sqrt()),"level_p05_dbfs":low,"level_p95_dbfs":high,
            "level_range_db":low.zip(high).map(|(a,b)|b-a),
            "silent_cycles":levels.iter().take_while(|&&x|x==0.).count(),
        }),
        cycle,
    )
}
