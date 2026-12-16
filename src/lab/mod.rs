//! Offline, reproducible signal measurements. Never call these from an audio callback.
//! See docs/ANALYSIS.md for conventions and tests.

use std::borrow::Cow;

use anyhow::{Result, ensure};
use ebur128::{EbuR128, Mode};
use serde_json::{Value, json};

mod bands;
mod difference;
mod dynamics;
mod focus;
mod spectral;
mod temporal;
mod tones;

pub use difference::{DifferenceMap, difference_map, supported_delta};
pub use dynamics::{compare_window, meter_history};
pub use focus::{Band, compare_bands, focus_stats, isolate};
pub use spectral::{
    STEREO_FIELDS, TimeDetail, TimePage, TimeQuery, response, spectrogram, spectrum,
    stereo_spectrum, time_map,
};
pub use temporal::period_metrics;
pub use tones::{carriers, harmonics};

#[cfg(test)]
mod tests;

/// dB relative to amplitude 1. Undefined magnitudes are represented as JSON null.
pub fn db(amplitude: f64) -> Option<f64> {
    (amplitude > 0.0 && amplitude.is_finite()).then(|| 20.0 * amplitude.log10())
}

fn finite(x: f64) -> Option<f64> {
    x.is_finite().then_some(x)
}

// The continuous K weighting filter can report a finite level thousands
// of dB below full scale long after the last sample. Keep a real tail at
// an empty window boundary, and even extremely quiet nonzero signals.
fn window_loudness(lufs: f64, left: &[f32], right: &[f32], width: usize) -> Option<f64> {
    let value = finite(lufs)?;
    if value < -144. {
        let start = left.len() - width;
        if left[start..]
            .iter()
            .chain(&right[start..])
            .all(|&s| s == 0.)
        {
            return None;
        }
    }
    Some(value)
}

fn check_rate(rate: u32) -> Result<()> {
    ensure!(
        (8_000..=384_000).contains(&rate),
        "sample rate must be 8000..384000 Hz"
    );
    Ok(())
}

fn check_stereo(left: &[f32], right: &[f32], rate: u32) -> Result<()> {
    check_rate(rate)?;
    ensure!(!left.is_empty(), "empty audio");
    ensure!(left.len() == right.len(), "mismatched channel lengths");
    Ok(())
}

fn check_finite(samples: &[f32]) -> Result<()> {
    ensure!(
        samples.iter().all(|s| s.is_finite()),
        "non-finite input samples (run analyze for a count)"
    );
    Ok(())
}

fn clean<'a>(samples: &'a [f32], non_finite: &mut usize) -> Cow<'a, [f32]> {
    if samples.iter().all(|s| s.is_finite()) {
        return Cow::Borrowed(samples);
    }
    let mut copy = samples.to_vec();
    for sample in &mut copy {
        if !sample.is_finite() {
            *sample = 0.;
            *non_finite += 1;
        }
    }
    Cow::Owned(copy)
}

#[derive(Default)]
struct Channel {
    peak: f64,
    peak_frame: usize,
    sum: f64,
    energy: f64,
    max_step: f64,
    previous: f64,
    clipped: usize,
    over: usize,
}

impl Channel {
    fn push(&mut self, frame: usize, x: f64) {
        let mag = x.abs();
        if mag > self.peak {
            self.peak = mag;
            self.peak_frame = frame;
        }
        self.sum += x;
        self.energy += x * x;
        self.clipped += usize::from(mag >= 1.);
        self.over += usize::from(mag > 1.);
        if frame > 0 {
            self.max_step = self.max_step.max((x - self.previous).abs());
        }
        self.previous = x;
    }
}

/// Combined stereo RMS and sample/true peak, gated loudness, correlation, width,
/// channel levels and energy centroid. Non-finite samples are counted then muted.
pub fn analyze(left: &[f32], right: &[f32], rate: u32) -> Result<Value> {
    check_stereo(left, right, rate)?;
    let mut non_finite = 0;
    let left = clean(left, &mut non_finite);
    let right = clean(right, &mut non_finite);
    let frames = left.len();
    let n = frames as f64;
    let mut l = Channel::default();
    let mut r = Channel::default();
    let mut mid_energy = 0.;
    let mut side_energy = 0.;

    for (i, (&x, &y)) in left.iter().zip(right.iter()).enumerate() {
        let (x, y) = (f64::from(x), f64::from(y));
        l.push(i, x);
        r.push(i, y);
        mid_energy += (x + y) * (x + y) * 0.25;
        side_energy += (x - y) * (x - y) * 0.25;
    }

    let rms = ((l.energy + r.energy) / (2. * n)).sqrt();
    let peak = l.peak.max(r.peak);
    let dc_l = l.sum / n;
    let dc_r = r.sum / n;
    // Computing centered sums directly avoids catastrophic cancellation with DC.
    let (mut l_var, mut r_var, mut cov) = (0., 0., 0.);
    for (&x, &y) in left.iter().zip(right.iter()) {
        let (x, y) = (f64::from(x) - dc_l, f64::from(y) - dc_r);
        l_var += x * x;
        r_var += y * y;
        cov += x * y;
    }
    let correlation = coefficient(cov, l_var, r_var);
    let block = (rate as usize + 5) / 10;
    let long = frames >= 30 * block;
    let mode = Mode::I | Mode::TRUE_PEAK | if long { Mode::LRA } else { Mode::empty() };
    let mut meter = EbuR128::new(2, rate, mode)?;
    meter.add_frames_planar_f32(&[&left, &right])?;
    let lufs = finite(meter.loudness_global()?);
    let momentary = if frames >= 4 * block {
        window_loudness(meter.loudness_momentary()?, &left, &right, 4 * block)
    } else {
        None
    };
    let short_term = if long {
        window_loudness(meter.loudness_shortterm()?, &left, &right, 30 * block)
    } else {
        None
    };
    let lra = if long && lufs.is_some() {
        finite(meter.loudness_range()?)
    } else {
        None
    };
    // Drain the interpolation filter only after reading the loudness windows.
    // This catches inter-sample peaks on the very last few input frames.
    let zeros = [0.; 24];
    meter.add_frames_planar_f32(&[&zeros, &zeros])?;
    let tp_l = meter.true_peak(0)?;
    let tp_r = meter.true_peak(1)?;
    let true_peak = tp_l.max(tp_r);
    let shape = spectral::summary(&left, &right, rate);
    let peak_frame = if l.peak > r.peak {
        l.peak_frame
    } else if r.peak > l.peak {
        r.peak_frame
    } else {
        l.peak_frame.min(r.peak_frame)
    };
    let mut data = json!({
        "sample_rate": rate,
        "frames": frames,
        "seconds": n / f64::from(rate),
        "peak": peak, "rms": rms,
        "peak_dbfs": db(peak), "rms_dbfs": db(rms),
        "peak_frame": (peak > 0.).then_some(peak_frame),
        "peak_channels": [l.peak, r.peak],
        "rms_channels": [(l.energy / n).sqrt(), (r.energy / n).sqrt()],
        "max_step": l.max_step.max(r.max_step),
        "dc": (dc_l + dc_r) * 0.5, "dc_channels": [dc_l, dc_r],
        "crest_db": db(peak / rms),
        "mid_rms": (mid_energy / n).sqrt(),
        "side_rms": (side_energy / n).sqrt(),
        "width": finite((side_energy / (mid_energy + side_energy)).sqrt()),
        "correlation": correlation,
        "centroid_hz": shape.map(|s| s.centroid_hz),
        "clipped_samples": l.clipped + r.clipped, "over_samples": l.over + r.over,
        "non_finite": non_finite
    });
    data["flatness"] = json!(shape.map(|s| s.flatness));
    data["rolloff_95_hz"] = json!(shape.map(|s| s.rolloff_95_hz));
    data["band_edges_hz"] = json!(spectral::EDGES);
    data["band_power_fractions"] = json!(shape.map(|s| s.bands));
    data["lufs"] = json!(lufs);
    data["momentary_lufs"] = json!(momentary);
    data["short_term_lufs"] = json!(short_term);
    data["lra_lu"] = json!(lra);
    data["true_peak"] = json!(true_peak);
    data["true_peak_dbtp"] = json!(db(true_peak));
    data["true_peak_channels"] = json!([tp_l, tp_r]);
    data["dynamics"] = dynamics::profile(&left, &right, rate);
    Ok(data)
}

fn coefficient(dot: f64, a_energy: f64, b_energy: f64) -> Option<f64> {
    finite(dot / (a_energy * b_energy).sqrt()).map(|x| x.clamp(-1., 1.))
}

/// Gain in decibels that brings B to the same average level as A, using
/// integrated loudness when available, RMS for short signals.
pub fn match_level(left: &Value, right: &Value) -> (Option<f64>, &'static str) {
    let rms_a = left["rms"].as_f64().unwrap_or(0.);
    let rms_b = right["rms"].as_f64().unwrap_or(0.);
    match (left["lufs"].as_f64(), right["lufs"].as_f64()) {
        (Some(x), Some(y)) => (Some(x - y), "lufs"),
        _ if rms_a > 0. && rms_b > 0. => (db(rms_a / rms_b), "rms"),
        _ => (None, "unavailable"),
    }
}

/// Compare time-aligned stereo signals. Gain adjusts B to match A. Difference
/// statistics always refer to the untouched inputs unless prefixed with matched_.
pub fn compare(a: (&[f32], &[f32]), b: (&[f32], &[f32]), rate: u32) -> Result<Value> {
    check_stereo(a.0, a.1, rate)?;
    check_stereo(b.0, b.1, rate)?;
    ensure!(a.0.len() == b.0.len(), "comparison requires equal lengths");
    let left = analyze(a.0, a.1, rate)?;
    let right = analyze(b.0, b.1, rate)?;
    ensure!(
        left["non_finite"] == 0 && right["non_finite"] == 0,
        "comparison requires finite samples"
    );
    let rms_a = left["rms"].as_f64().unwrap_or(0.);
    let rms_b = right["rms"].as_f64().unwrap_or(0.);
    let (gain_db, method) = match_level(&left, &right);
    let gain = gain_db.map(|x| 10f64.powf(x / 20.));
    let (mut peak, mut energy, mut matched, mut dot) = (0f64, 0., 0., 0.);
    let n = 2. * a.0.len() as f64;
    for (&x, &y) in a.0.iter().chain(a.1).zip(b.0.iter().chain(b.1)) {
        let (x, y) = (f64::from(x), f64::from(y));
        let delta = x - y;
        dot += x * y;
        energy += delta * delta;
        peak = peak.max(delta.abs());
        if let Some(g) = gain {
            matched += (x - g * y).powi(2);
        }
    }
    let rms = (energy / n).sqrt();
    let matched_rms = gain.map(|_| (matched / n).sqrt());
    Ok(json!({
        "sample_rate": rate, "frames": a.0.len(),
        "difference_rms": rms, "difference_dbfs": db(rms),
        "difference_peak": peak, "difference_peak_dbfs": db(peak),
        "correlation": coefficient(dot, n*rms_a*rms_a, n*rms_b*rms_b),
        "match_method": method, "match_gain_db": gain_db, "match_gain": gain,
        "matched_difference_rms": matched_rms,
        "matched_difference_dbfs": matched_rms.and_then(db),
        "changes":dynamics::changes(a,b,rate), "spectral_change":bands::compare(a,b,rate),
        "a": left, "b": right
    }))
}
