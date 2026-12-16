//! Coherent sinusoidal regression at exact frequencies. Centering time makes
//! the even (cosine) and odd (sine) bases orthogonal for any record length.
//! Their separate normal matrices are small and independent of the input.

use std::f64::consts::{PI, TAU};

use anyhow::{Result, ensure};
use serde_json::{Value, json};

use super::{check_finite, check_rate, db};

const PARTIALS: usize = 64;
const ALIAS_ORDERS: usize = 16;

fn dirichlet(cycles: f64, n: usize) -> f64 {
    let x = PI * cycles;
    if x == 0. {
        n as f64
    } else {
        (x * n as f64).sin() / x.sin()
    }
}

/// Evaluate both inner products in N/2 iterations. Periodic refresh bounds
/// oscillator drift over long files. Input frequency is in cycles per sample.
fn project(samples: &[f32], freq: f64) -> (f64, f64) {
    let omega = TAU * freq;
    let (step_sin, step_cos) = omega.sin_cos();
    let half = samples.len() / 2;
    let even = samples.len().is_multiple_of(2);
    let first = if even { 0.5 } else { 1. };
    let mut re = if even { 0. } else { f64::from(samples[half]) };
    let mut im = 0.;
    let (mut s, mut c) = (0., 0.);
    let pairs = samples[..half]
        .iter()
        .rev()
        .zip(&samples[samples.len() - half..]);
    for (i, (&a, &b)) in pairs.enumerate() {
        if i % 4096 == 0 {
            (s, c) = (omega * (first + i as f64)).sin_cos();
        }
        let (a, b) = (f64::from(a), f64::from(b));
        re += c * (a + b);
        im += s * (b - a);
        (s, c) = (s * step_cos + c * step_sin, c * step_cos - s * step_sin);
    }
    (re, im)
}

/// In-place forward/back substitutions against the Cholesky factor of the
/// Gram matrix. sign = +1 for cosine, -1 for sine. Include DC only in cosine.
fn solve(n: usize, freq: &[f64], rhs: &mut [f64], sign: f64) -> Result<()> {
    let d = freq.len();
    let mut lower = vec![0.; d * d];
    for i in 0..d {
        for j in 0..=i {
            let mut v =
                0.5 * (dirichlet(freq[i] - freq[j], n) + sign * dirichlet(freq[i] + freq[j], n));
            for k in 0..j {
                v -= lower[i * d + k] * lower[j * d + k];
            }
            lower[i * d + j] = if i == j {
                ensure!(
                    v > 1e-10 * n as f64,
                    "unresolved tones, use a longer measurement"
                );
                v.sqrt()
            } else {
                v / lower[j * d + j]
            };
        }
        for j in 0..i {
            rhs[i] -= lower[i * d + j] * rhs[j];
        }
        rhs[i] /= lower[i * d + i];
    }
    for i in (0..d).rev() {
        for j in i + 1..d {
            rhs[i] -= lower[j * d + i] * rhs[j];
        }
        rhs[i] /= lower[i * d + i];
    }
    Ok(())
}

/// Remove only the fitted fundamental and DC. Accumulating residuals directly
/// preserves the noise floor of nearly pure tones without subtracting energies.
fn residual(samples: &[f32], freq: f64, dc: f64, a: f64, b: f64) -> f64 {
    let omega = TAU * freq;
    let (step_sin, step_cos) = omega.sin_cos();
    let mid = (samples.len() - 1) as f64 * 0.5;
    let (mut s, mut c) = (0., 0.);
    let mut power = 0.;
    for (i, &x) in samples.iter().enumerate() {
        if i % 4096 == 0 {
            (s, c) = (omega * (i as f64 - mid)).sin_cos();
        }
        power += (f64::from(x) - dc - a * c - b * s).powi(2);
        (s, c) = (s * step_cos + c * step_sin, c * step_cos - s * step_sin);
    }
    (power / samples.len() as f64).sqrt()
}

/// Fit the in-band harmonics of a known, stationary single tone. THD is a
/// linear ratio of summed harmonic RMS to fundamental RMS. Candidate alias
/// products are separate, since unrelated tones can occupy those frequencies.
pub fn harmonics(samples: &[f32], rate: u32, fundamental: f64) -> Result<Value> {
    check_rate(rate)?;
    let sr = f64::from(rate);
    let f = fundamental / sr;
    ensure!(
        f > 0. && f < 0.5,
        "fundamental must be positive and below Nyquist"
    );
    let n = samples.len();
    ensure!(
        n >= 8 && n as f64 * f >= 3.,
        "at least three cycles and eight samples required"
    );
    check_finite(samples)?;
    let bin = 1. / n as f64;
    ensure!(
        0.5 - f > 0.5 * bin,
        "fundamental too close to Nyquist for this duration"
    );
    let mut freq = vec![0.];
    for i in 1..=PARTIALS {
        let x = i as f64 * f;
        if 0.5 - x <= 0.5 * bin {
            break;
        }
        freq.push(x);
    }
    let h = freq.len() - 1;
    let mut aliases = Vec::new();
    let mut unresolved = Vec::new();
    for i in h + 1..=ALIAS_ORDERS {
        let x = i as f64 * f;
        if x <= 0.5 {
            continue;
        }
        let folded = (x - x.round()).abs();
        if 0.5 - folded < bin || freq.iter().any(|&v| (v - folded).abs() < 2. * bin) {
            unresolved.push(i);
        } else {
            freq.push(folded);
            aliases.push(i);
        }
    }
    let mut re = vec![samples.iter().map(|&x| f64::from(x)).sum::<f64>()];
    let mut im = vec![0.];
    for &x in &freq[1..] {
        let (a, b) = project(samples, x);
        re.push(a);
        im.push(b);
    }
    solve(n, &freq, &mut re, 1.)?;
    solve(n, &freq[1..], &mut im[1..], -1.)?;
    let amp = |k: usize| re[k].hypot(im[k]);
    let primary = amp(1);
    let peak = samples.iter().fold(0f64, |a, &x| a.max(f64::from(x).abs()));
    ensure!(
        primary > peak * 1e-12,
        "fundamental is absent or below numerical resolution"
    );
    let ratio = |orders: std::ops::Range<usize>| {
        orders
            .map(|k| (amp(k) / primary).powi(2))
            .sum::<f64>()
            .sqrt()
    };
    let thd = ratio(2..h + 1);
    let residual_rms = residual(samples, f, re[0], re[1], im[1]);
    let thdn = residual_rms * 2f64.sqrt() / primary;
    let table_row = |i: usize, order: usize| {
        json!({
            "order": order, "hz": freq[i]*sr,
            "amplitude": amp(i), "dbfs": db(amp(i)), "dbc": db(amp(i)/primary)
        })
    };
    let harmonics: Vec<_> = (1..=h).map(|i| table_row(i, i)).collect();
    let folded: Vec<_> = aliases
        .iter()
        .enumerate()
        .map(|(k, &i)| table_row(k + h + 1, i))
        .collect();
    let alias_ratio = (!aliases.is_empty()).then(|| ratio(h + 1..freq.len()));
    Ok(json!({
        "sample_rate": rate, "frames": n, "fundamental_hz": fundamental,
        "fundamental_dbfs": db(primary), "fundamental_amplitude": primary,
        "dc": re[0], "residual_rms": residual_rms,
        "thd": thd, "thd_percent": 100.*thd, "thd_db": db(thd),
        "thdn": thdn, "thdn_percent": 100.*thdn, "thdn_db": db(thdn),
        "harmonics": harmonics, "max_order": h,
        "order_limited": (h+1) as f64 * f < 0.5,
        "alias_candidates": folded, "unresolved_alias_orders": unresolved,
        "alias_candidate_dbc": alias_ratio.and_then(db)
    }))
}
