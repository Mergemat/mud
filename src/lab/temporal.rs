//! Time-local levels and timing measurements over the complete impulse.

use super::{Channel, check_finite, check_stereo, db, spectral};
use anyhow::Result;
use serde_json::{Value, json};

/// The level and brightness subset of analyze, without loudness, true peak,
/// the meter history or a file round trip. Peak position is local to this slice.
pub fn period_metrics(left: &[f32], right: &[f32], rate: u32) -> Result<Value> {
    check_stereo(left, right, rate)?;
    check_finite(left)?;
    check_finite(right)?;
    let mut l = Channel::default();
    let mut r = Channel::default();
    for (i, (&x, &y)) in left.iter().zip(right).enumerate() {
        l.push(i, f64::from(x));
        r.push(i, f64::from(y));
    }
    let energy = (l.energy + r.energy) * 0.5;
    let rms = (energy / left.len() as f64).sqrt();
    let (peak, frame) = l.peak.stereo(&r.peak);
    let side = if energy == 0. {
        None
    } else if l.energy > r.energy {
        Some("L")
    } else if l.energy < r.energy {
        Some("R")
    } else {
        Some("both")
    };
    let centroid = if peak > 0. {
        spectral::summary(left, right, rate).map(|s| s.centroid_hz)
    } else {
        None
    };
    Ok(json!({
        "energy":energy,"rms_dbfs":db(rms),"peak_dbfs":db(peak),
        "peak_frame":(peak>0.).then_some(frame),"crest_db":db(peak/rms),
        "balance_db":db((r.energy/l.energy).sqrt()), "side":side, "centroid_hz":centroid
    }))
}

#[derive(Default)]
struct Fit {
    count: usize,
    x: f64,
    y: f64,
    xx: f64,
    yy: f64,
    xy: f64,
    min: f64,
    max: f64,
}

impl Fit {
    fn add(&mut self, t: f64, level: f64) {
        if self.count == 0 {
            self.min = level;
            self.max = level;
        }
        self.count += 1;
        let (dx, dy) = (t - self.x, level - self.y);
        self.x += dx / self.count as f64;
        self.y += dy / self.count as f64;
        self.xx += dx * (t - self.x);
        self.yy += dy * (level - self.y);
        self.xy += dx * (level - self.y);
        self.min = self.min.min(level);
        self.max = self.max.max(level);
    }

    fn estimate(&self, span: f64) -> (Option<f64>, Option<f64>) {
        if self.count < 16 || self.max - self.min < 0.95 * span || self.xy >= 0. {
            return (None, None);
        }
        let r_squared = (self.xy * self.xy / (self.xx * self.yy)).clamp(0., 1.);
        let duration = (r_squared >= 0.98).then(|| -60. * self.xx / self.xy);
        (duration, Some(r_squared))
    }
}

/// Return conservative broadband decay estimates. A single tap, an echo train
/// with only a few steps, or a flat noisy tail need not have a meaningful fit.
pub(super) fn measure(ir: &[f32], rate: u32) -> Value {
    let sr = f64::from(rate);
    let (mut peak, mut peak_frame) = (0., 0);
    for (i, &s) in ir.iter().enumerate() {
        if s.abs() > peak {
            peak = s.abs();
            peak_frame = i;
        }
    }
    let threshold = f64::from(peak) * 1e-4;
    let mut total = 0.;
    let mut moment = 0.;
    let mut onset = None;
    let mut last = None;
    for (i, &sample) in ir.iter().enumerate() {
        let x = f64::from(sample);
        if x.abs() > threshold {
            onset.get_or_insert(i);
            last = Some(i);
        }
        total += x * x;
        moment += x * x * i as f64;
    }
    let ((duration20, r20), (duration30, r30)) =
        fits(ir.iter().rev().map(|&x| f64::from(x).powi(2)), total, sr);
    json!({
        "frames": ir.len(),
        "onset_threshold_db": -80.,
        "onset_samples": onset, "onset_ms": onset.map(|i| 1000.*i as f64/sr),
        "peak_frame": onset.map(|_|peak_frame), "last_active_frame": last,
        "energy_centroid_samples": super::finite(moment / total),
        "t20_seconds": duration20, "t20_r_squared": r20,
        "t30_seconds": duration30, "t30_r_squared": r30
    })
}

type Estimate = (Option<f64>, Option<f64>);

pub(super) fn fits(
    reversed: impl Iterator<Item = f64>,
    total: f64,
    sr: f64,
) -> (Estimate, Estimate) {
    let mut t20 = Fit::default();
    let mut t30 = Fit::default();
    if total > 0. {
        // Reverse integration avoids subtracting a large direct arrival from
        // total energy when measuring a much quieter tail.
        let mut tail = 0.;
        for (i, energy) in reversed.enumerate() {
            tail += energy;
            let fraction = tail / total;
            // 10^(-35/10) ... 10^(-5/10). Evaluate log only in the fit band.
            if fraction > 0.316227766016838 {
                break;
            }
            if fraction >= 0.00031622776601683794 {
                let level = 10. * fraction.log10();
                let t = -(i as f64) / sr;
                t30.add(t, level);
                if level >= -25. {
                    t20.add(t, level);
                }
            }
        }
    }
    (t20.estimate(20.), t30.estimate(30.))
}
