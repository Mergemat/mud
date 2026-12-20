//! Offline diagnostics for a captured room impulse. Work backwards so that
//! octave filter ringing cannot extend a short impulse into a fictitious tail.
use super::{check_finite, check_stereo, temporal::fits};
use anyhow::Result;
use rustfft::num_complex::Complex64;
use serde_json::{Value, json};
use std::f64::consts::{PI, SQRT_2};

#[derive(Clone, Copy, Default)]
struct Section {
    gain: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Section {
    fn tick(&mut self, input: f64) -> f64 {
        let x = self.gain * input;
        let y = x + self.z1;
        self.z1 = self.z2 - self.a1 * y;
        self.z2 = -x - self.a2 * y;
        y
    }
}

// Third-order Butterworth prototype transformed into three bandpass
// biquads. Prewarp both octave edges before the bilinear transform.
fn octave(center: f64, rate: f64) -> [Section; 3] {
    let lo = (PI * center / SQRT_2 / rate).tan();
    let hi = (PI * center * SQRT_2 / rate).tan();
    let mid = (lo * hi).sqrt();
    let z = Complex64::from_polar(1., -2. * mid.atan());
    let pole = Complex64::from_polar((hi - lo) / 2., 2. * PI / 3.);
    let delta = (pole * pole - mid * mid).sqrt();
    let real = (lo - hi) / 2.;
    // For the real prototype pole the two roots need not be conjugates
    // at very high frequencies. Transform their quadratic directly.
    let denom = 1. - 2. * real + mid * mid;
    let mut sections = [Section::default(); 3];
    sections[0].a1 = 2. * (mid * mid - 1.) / denom;
    sections[0].a2 = (1. + 2. * real + mid * mid) / denom;
    for (s, p) in sections[1..].iter_mut().zip([pole + delta, pole - delta]) {
        let q = (1. + p) / (1. - p);
        s.a1 = -2. * q.re;
        s.a2 = q.norm_sqr();
    }
    for s in &mut sections {
        s.gain = ((1. + s.a1 * z + s.a2 * z * z) / (1. - z * z)).norm();
    }
    sections
}

fn arrival(samples: &[f32], rate: u32) -> Value {
    let peak = samples.iter().map(|x| x.abs()).fold(0., f32::max);
    let frame = samples.iter().position(|x| x.abs() > peak * 1e-4);
    json!({"frame":frame,"ms":frame.map(|i|1000.*i as f64/rate as f64)})
}

/// Fit T20 and T30 to integrated stereo energy. Neither a silent channel nor
/// equal and opposite impulses should cancel the energy in the other channel.
pub fn room_decay(left: &[f32], right: &[f32], rate: u32) -> Result<Value> {
    check_stereo(left, right, rate)?;
    check_finite(left)?;
    check_finite(right)?;
    let sr = f64::from(rate);
    let power = |(&l, &r): (&f32, &f32)| f64::from(l).powi(2) + f64::from(r).powi(2);
    let stereo = || left.iter().zip(right);
    let start = stereo()
        .position(|pair| power(pair) > 0.)
        .unwrap_or(left.len());
    let mut energy: Vec<f64> = stereo().skip(start).map(power).collect();
    let measure = |energy: &[f64]| {
        let total = energy.iter().sum::<f64>();
        // Need at least 10 dB of headroom below the fit in the final
        // 50 ms. A truncated capture can otherwise look very linear.
        let end = energy.iter().rev().take(rate as usize / 20).sum::<f64>();
        let ((mut t20, r20), (mut t30, r30)) = fits(energy.iter().rev().copied(), total, sr);
        if end >= total * 10f64.powf(-3.5) {
            t20 = None;
        }
        if end >= total * 10f64.powf(-4.5) {
            t30 = None;
        }
        json!({"t20_seconds":t20, "t30_seconds":t30,"t20_r_squared":r20,"t30_r_squared":r30})
    };
    let broadband = measure(&energy);
    let mut bands = Vec::new();
    for hz in [63, 125, 250, 500, 1000, 2000, 4000, 8000] {
        if f64::from(hz) * SQRT_2 >= sr / 2. {
            break;
        }
        let mut filters = [octave(f64::from(hz), sr); 2];
        for (e, (&l, &r)) in energy.iter_mut().zip(stereo().skip(start)).rev() {
            *e = 0.;
            for (filter, x) in filters.iter_mut().zip([l, r]) {
                let y = filter.iter_mut().fold(f64::from(x), |v, s| s.tick(v));
                *e += y * y;
            }
        }
        let mut band = measure(&energy);
        band["hz"] = json!(hz);
        bands.push(band);
    }
    Ok(
        json!({"left":arrival(left,rate),"right":arrival(right,rate),
        "broadband":broadband,"bands":bands}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn octave_edges_and_center() {
        for rate in [8000., 44100., 48000., 192000.] {
            for hz in [63., 1000., 8000.] {
                if hz * SQRT_2 >= rate / 2. {
                    continue;
                }
                let sections = octave(hz, rate);
                for (f, power) in [(hz / SQRT_2, 0.5), (hz * SQRT_2, 0.5)] {
                    let z = Complex64::from_polar(1., -2. * PI * f / rate);
                    let p = sections
                        .iter()
                        .map(|s| {
                            (s.gain * (1. - z * z) / (1. + s.a1 * z + s.a2 * z * z)).norm_sqr()
                        })
                        .product::<f64>();
                    assert!((p - power).abs() < 1e-7, "{hz} {f} {p}");
                }
            }
        }
    }
    #[test]
    fn fitted_decay_survives_opposite_polarity_and_rejects_truncation() {
        let rate = 48000;
        let l: Vec<_> = (0..rate)
            .map(|i| 10f32.powf(-3. * i as f32 / (0.6 * rate as f32)))
            .collect();
        let r: Vec<_> = l.iter().map(|x| -x).collect();
        let full = room_decay(&l, &r, rate).unwrap();
        let short = room_decay(&l[..18000], &r[..18000], rate).unwrap();
        for fit in ["t20_seconds", "t30_seconds"] {
            assert!((full["broadband"][fit].as_f64().unwrap() - 0.6).abs() < 1e-5);
            assert!(short["broadband"][fit].is_null());
        }
    }

    #[test]
    fn octave_bands_resolve_distinct_decay_times() {
        for rate in [44100, 48000] {
            let mix: Vec<_> = (0..rate * 2)
                .map(|i| {
                    let t = f64::from(i) / f64::from(rate);
                    let tone =
                        |hz: f64, rt: f64| (2. * PI * hz * t).cos() * 10f64.powf(-3. * t / rt);
                    (tone(250., 1.2) + tone(4000., 0.4)) as f32
                })
                .collect();
            let result = room_decay(&mix, &mix, rate).unwrap();
            for (band, expected) in [(2, 1.2), (6, 0.4)] {
                let actual = result["bands"][band]["t30_seconds"].as_f64().unwrap();
                assert!((actual - expected).abs() < 0.005, "{actual} vs {expected}");
            }
        }
    }

    #[test]
    fn reject_short_or_silent_impulses() {
        let mut s = vec![0.; 8000];
        let silent = room_decay(&s, &s, 8000).unwrap();
        assert!(silent["left"]["frame"].is_null());
        assert_eq!(silent["bands"].as_array().unwrap().len(), 6);
        s[300] = 1.;
        let isolated = room_decay(&s, &s, 8000).unwrap();
        assert!(
            isolated["bands"]
                .as_array()
                .unwrap()
                .iter()
                .all(|b| b["t20_seconds"].is_null())
        );
    }
}
