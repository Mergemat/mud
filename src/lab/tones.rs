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
fn solve(n: usize, freq: &[f64], rhs: &mut [f64], sign: f64) -> Result<Vec<f64>> {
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
    Ok(lower)
}

/// Energy of the fitted columns from `first` onward. Since XᵀX = LLᵀ,
/// ||Xβ||² = ||Lᵀβ||². This accounts for non-orthogonal partials over
/// fractional cycles and reuses the small factors from the original fit.
fn fitted_energy(lower: &[f64], coefficients: &[f64], first: usize) -> f64 {
    let d = coefficients.len();
    if first >= d {
        return 0.;
    }
    (0..d)
        .map(|column| {
            (first.max(column)..d)
                .map(|row| lower[row * d + column] * coefficients[row])
                .sum::<f64>()
                .powi(2)
        })
        .sum()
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

fn summary(
    freq: &[f64],
    sr: f64,
    amp: impl Fn(usize) -> f64,
    aliases: &[usize],
    residual_rms: f64,
    warnings: &[&str],
) -> Value {
    let h = freq.len() - 1 - aliases.len();
    let primary = amp(1);
    let group = |first: usize| {
        db((first..=h)
            .step_by(2)
            .map(|k| (amp(k) / primary).powi(2))
            .sum::<f64>()
            .sqrt())
    };
    // Keep roundoff out of the short rankings. Preserve every fitted value
    // in the full tables and in the integrated distortion measures.
    let visible = |k: usize| amp(k) >= primary * 1e-7;
    let mut orders: Vec<_> = (2..=h).filter(|&k| visible(k)).collect();
    orders.sort_by(|&a, &b| amp(b).total_cmp(&amp(a)));
    let strongest: Vec<_> = orders.into_iter().take(6).map(|k| {
        json!({"order": k, "hz": freq[k]*sr, "dbc": db(amp(k)/primary), "dbfs": db(amp(k))})
    }).collect();
    let strongest_alias = (h + 1..freq.len())
        .filter(|&k| visible(k))
        .max_by(|&a, &b| amp(a).total_cmp(&amp(b)))
        .map(|k| {
            json!({
                "order":aliases[k-h-1], "hz":freq[k]*sr, "dbc":db(amp(k)/primary)
            })
        });
    json!({
        "odd_dbc": group(3), "even_dbc": group(2), "strongest": strongest,
        "residual_dbfs": db(residual_rms), "strongest_alias": strongest_alias,
        "warnings": warnings,
    })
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
    let real_factor = solve(n, &freq, &mut re, 1.)?;
    let imag_factor = solve(n, &freq[1..], &mut im[1..], -1.)?;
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
    // The full least-squares residual is orthogonal to all fitted columns.
    // Subtract the energy of all secondary components from the measured
    // residual, then add back only the folded candidates. They can contain
    // unrelated material and do not count as measured in-band harmonics.
    let energy_from = |first: usize| {
        fitted_energy(&real_factor, &re, first) + fitted_energy(&imag_factor, &im[1..], first - 1)
    };
    let other_power = residual_rms.powi(2) - (energy_from(2) - energy_from(h + 1)) / n as f64;
    let limited = (h + 1) as f64 * f < 0.5;
    let mut warnings = Vec::new();
    if primary < 1e-5 || thdn > 1. {
        warnings.push("weak_primary");
    }
    if other_power > 0.5 * (0.01 * primary).powi(2) {
        warnings.push("large_nonharmonic");
    }
    if !unresolved.is_empty() {
        warnings.push("unresolved_alias_orders");
    }
    if limited {
        warnings.push("order_limited");
    }
    if h == 1 {
        warnings.push("no_inband_harmonics");
    }

    let report = summary(&freq, sr, amp, &aliases, residual_rms, &warnings);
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
        "order_limited": limited, "summary": report,
        "alias_candidates": folded, "unresolved_alias_orders": unresolved,
        "alias_candidate_dbc": alias_ratio.and_then(db)
    }))
}

/// Least-squares sine coefficients at the requested physical frequencies.
/// Solve all carriers and DC together so one fractional cycle does not leak
/// into an adjacent tone. Phase is in radians relative to the record center.
pub fn carriers(samples: &[f32], rate: u32, hz: &[f64]) -> Result<Vec<(f64, f64)>> {
    check_rate(rate)?;
    check_finite(samples)?;
    ensure!(!hz.is_empty() && hz.len() <= 64, "measure 1..64 tones");
    let n = samples.len();
    ensure!(
        n >= 8 && n > 2 * hz.len(),
        "more samples are needed to separate the tones"
    );
    let mut freq = vec![0.];
    let mut re = vec![samples.iter().map(|&x| x as f64).sum::<f64>()];
    let mut im = vec![];
    for &h in hz {
        let f = h / rate as f64;
        ensure!(
            f * n as f64 >= 3. && (0.5 - f) * n as f64 > 0.5,
            "{h} Hz needs three cycles below Nyquist. Increase --seconds or --rate"
        );
        ensure!(
            freq.iter().all(|&prev| (f - prev).abs() * n as f64 >= 0.5),
            "tones near {h} Hz need a longer measurement or fewer overlapping frequencies"
        );
        freq.push(f);
        let (a, b) = project(samples, f);
        re.push(a);
        im.push(b);
    }
    solve(n, &freq, &mut re, 1.)?;
    solve(n, &freq[1..], &mut im, -1.)?;
    Ok(re[1..]
        .iter()
        .zip(im)
        .map(|(&a, b)| (a.hypot(b), a.atan2(b)))
        .collect())
}

#[cfg(test)]
mod report_tests {
    use super::*;

    const RATE: u32 = 48000;

    fn synth(n: usize, parts: &[(f64, f64)]) -> Vec<f32> {
        (0..n)
            .map(|i| {
                let omega = TAU * i as f64 / f64::from(RATE);
                parts
                    .iter()
                    .map(|&(f, amp)| amp * (f * omega + 0.31).cos())
                    .sum::<f64>() as f32
            })
            .collect()
    }

    #[test]
    fn arbitrary_carriers_are_relative_to_the_capture_center() {
        for n in [4093, 4096, 24001] {
            let hz = [61.05, 1179.25, 1188.5, 13987.713];
            let ph = [-0.9, 0.4, -2.1, 2.9];
            let levels = [0.1, 0.4, 0.025, 0.25];
            let a = (0..n)
                .map(|i| {
                    let t = (i as f64 - (n - 1) as f64 / 2.) / RATE as f64;
                    let mut y = 0.125;
                    for k in 0..hz.len() {
                        y += levels[k] * (TAU * hz[k] * t + ph[k]).sin();
                    }
                    y as f32
                })
                .collect::<Vec<_>>();
            let estimates = carriers(&a, RATE, &hz).unwrap();
            for (i, (amp, p)) in estimates.into_iter().enumerate() {
                assert!((levels[i] - amp).abs() < 1e-7);
                assert!((ph[i] - p).abs() < 1e-6);
            }
            assert!(carriers(&a, RATE, &[801., 801.01]).is_err());
            assert!(carriers(&a, RATE, &[0.]).is_err());
        }
    }
    fn near(value: &Value, expected: f64, tolerance: f64) {
        let actual = value.as_f64().unwrap();
        assert!(
            (actual - expected).abs() < tolerance,
            "{actual} != {expected} ± {tolerance}"
        );
    }

    #[test]
    fn integrated_odd_even_include_all_fitted_orders_and_exclude_carrier() {
        let hz = 1000.42;
        let ratios = [1., 0.04, 0.03, 0.05, 0.06, 0.02, 0.01, 0.007, 0.005, 0.003];
        let parts: Vec<_> = ratios
            .iter()
            .enumerate()
            .map(|(i, &ratio)| (hz * (i + 1) as f64, ratio * 0.4))
            .collect();
        let x = synth(8127, &parts);
        let report = harmonics(&x, RATE, hz).unwrap();
        let s = &report["summary"];
        let odd = 0.03f64.powi(2) + 0.06f64.powi(2) + 0.01f64.powi(2) + 0.005f64.powi(2);
        let even = 0.04f64.powi(2)
            + 0.05f64.powi(2)
            + 0.02f64.powi(2)
            + 0.007f64.powi(2)
            + 0.003f64.powi(2);
        near(&s["odd_dbc"], 10. * odd.log10(), 1e-5);
        near(&s["even_dbc"], 10. * even.log10(), 1e-5);
        near(&report["thd"], (odd + even).sqrt(), 1e-6);
        let residual = synth(x.len(), &parts[1..]);
        let power = residual.iter().map(|&x| f64::from(x).powi(2)).sum::<f64>() / x.len() as f64;
        near(&s["residual_dbfs"], 10. * power.log10(), 1e-5);
        assert_eq!(s["warnings"], json!([]));
        assert_eq!(s["strongest"].as_array().unwrap().len(), 6);
        for (rank, order) in [5, 4, 2, 3, 6, 7].into_iter().enumerate() {
            let row = &s["strongest"][rank];
            assert_eq!(row["order"], order);
            near(&row["hz"], hz * order as f64, 1e-9);
            near(&row["dbc"], 20. * ratios[order - 1].log10(), 1e-5);
            near(&row["dbfs"], 20. * (0.4 * ratios[order - 1]).log10(), 1e-5);
        }
        assert!(s["strongest_alias"].is_null());
    }

    #[test]
    fn a_folded_candidate_remains_outside_in_band_totals() {
        let hz = 9012.3;
        let x = synth(4703, &[(hz, 0.5), (2. * hz, 0.025), (3. * hz, 0.05)]);
        let report = harmonics(&x, RATE, hz).unwrap();
        let s = &report["summary"];
        assert_eq!(s["strongest_alias"]["order"], 3);
        near(&s["strongest_alias"]["hz"], 48000. - 3. * hz, 1e-8);
        near(&s["strongest_alias"]["dbc"], -20., 1e-5);
        near(&s["even_dbc"], 20. * 0.05f64.log10(), 1e-5);
        near(&report["thd"], 0.05, 1e-6);
        assert!(s["odd_dbc"].is_null());
        assert_eq!(s["warnings"], json!(["large_nonharmonic"]));
        // A resolved frequency by itself does not imply a visible component.
        let clean = harmonics(&synth(4703, &[(hz, 0.5)]), RATE, hz).unwrap();
        assert!(!clean["alias_candidates"].as_array().unwrap().is_empty());
        assert!(clean["summary"]["strongest_alias"].is_null());
    }

    #[test]
    fn unavailable_higher_orders_and_collisions_have_explicit_warnings() {
        let s = harmonics(&synth(2048, &[(12000., 0.8)]), RATE, 12000.).unwrap()["summary"].take();
        assert_eq!(s["strongest"], json!([]));
        assert_eq!(
            s["warnings"],
            json!(["unresolved_alias_orders", "no_inband_harmonics"])
        );
        for k in ["odd_dbc", "even_dbc", "strongest_alias"] {
            assert_eq!(s.get(k), Some(&Value::Null));
        }
        for hz in [67., 7999.9] {
            let report = harmonics(&synth(4096, &[(hz, 0.7)]), RATE, hz).unwrap();
            assert_eq!(report["order_limited"], true);
            assert!(
                report["summary"]["warnings"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("order_limited"))
            );
        }
    }

    #[test]
    fn distinguishes_weak_carrier_from_unexplained_energy() {
        for (hz, parts) in [
            (1000., vec![(1000., 1e-6)]),
            (
                1000.42,
                vec![(1000.42, 0.1), (2000.84, 0.5), (3001.26, 0.1)],
            ),
        ] {
            let result = harmonics(&synth(477, &parts), RATE, hz).unwrap();
            assert_eq!(result["summary"]["warnings"], json!(["weak_primary"]));
        }

        // Start with a strong fitted harmonic and add an independent tone
        // just above or below 1% RMS relative to the carrier.
        for ratio in [0.0099, 0.0101] {
            let x = synth(4800, &[(1000., 0.4), (2000., 0.3), (1530., 0.4 * ratio)]);
            let s = harmonics(&x, RATE, 1000.).unwrap()["summary"].take();
            let expected = if ratio > 0.01 {
                json!(["large_nonharmonic"])
            } else {
                json!([])
            };
            assert_eq!(s["warnings"], expected);
        }
    }

    #[test]
    fn modeled_energy_matches_direct_fractional_cycle_synthesis() {
        let n = 413;
        let freq = [0., 0.0137, 0.0274, 0.0411, 0.0548];
        let cos = [0.1, 0.2, -0.4, 0.3, 0.1];
        let sin = [-0.1, 0.8, 0.2, -0.2];
        let re = solve(n, &freq, &mut [0.; 5], 1.).unwrap();
        let im = solve(n, &freq[1..], &mut [0.; 4], -1.).unwrap();
        for first in 1..=freq.len() {
            let expected: f64 = (0..n)
                .map(|i| {
                    let t = TAU * (i as f64 - (n - 1) as f64 / 2.);
                    (first..freq.len())
                        .map(|k| {
                            let (s, c) = (t * freq[k]).sin_cos();
                            c * cos[k] + s * sin[k - 1]
                        })
                        .sum::<f64>()
                        .powi(2)
                })
                .sum();
            let measured = fitted_energy(&re, &cos, first) + fitted_energy(&im, &sin, first - 1);
            assert!((measured - expected).abs() < 1e-10);
        }
    }
}
