//! Level-independent spectral changes and bounded stereo lag diagnostics.
//! See docs/BANDS.md for thresholds, sign conventions and limitations.

use std::f64::consts::PI;

use rustfft::{FftPlanner, num_complex::Complex64};
use serde_json::{Value, json};

use super::{db, spectral::DIAGNOSTIC_EDGES_HZ};

const NAMES: [&str; 7] = ["sub", "bass", "low_mid", "mid", "upper_mid", "high", "air"];
const POWER_FLOOR: f64 = 1e-12; // -120 dBFS RMS
const SHARE_FLOOR: f64 = 1e-6; // -60 dB relative to total power
const SALIENT: f64 = 0.01;

type Stereo<'a> = (&'a [f32], &'a [f32]);

fn pack(dst: &mut [Complex64], src: Stereo<'_>, window: &[f64], center: usize) {
    let half = window.len() / 2;
    let first = center.saturating_sub(half);
    let last = (center + half).min(src.0.len());
    let offset = half.saturating_sub(center);
    let end = offset + last - first;
    dst[..offset].fill(Complex64::default());
    dst[end..].fill(Complex64::default());
    for (i, j) in (first..last).zip(offset..end) {
        dst[j] = Complex64::new(f64::from(src.0[i]), f64::from(src.1[i])) * window[j];
    }
}

/// The real part of IFFT(conj(Lₐ+iRₐ) · (Lᵦ+iRᵦ)) correlates like channels.
/// With time padding at least as long as the search, no bin wraps in range.
fn lag(cross: &[Complex64], norm: f64, frames: usize, rate: u32, active: bool) -> Value {
    let search = (rate as usize / 100).min(frames / 4).min(cross.len() / 8);
    let mut result = json!({
        "samples":null, "ms":null, "correlation":null, "confidence":null,
        "search_samples":search, "status":"silent"
    });
    if !active {
        return result;
    }
    if frames < (rate as usize).div_ceil(250) {
        result["status"] = json!("too_short");
        return result;
    }
    let score = |offset: isize| {
        let bin = offset.rem_euclid(cross.len() as isize) as usize;
        (cross[bin].re / norm).clamp(-1., 1.)
    };
    let radius = search as isize;
    let lags = -radius..=radius;
    let best = lags
        .clone()
        .max_by(|&a, &b| score(a).abs().total_cmp(&score(b).abs()))
        .unwrap();
    let peak = score(best);
    // Ignore the local main lobe, but reject equally plausible distant matches
    // (a periodic tone) and opposite-polarity matches of similar strength.
    let guard = (rate as usize / 4000).min(search / 4);
    let runner_up = lags
        .filter(|&i| i.abs_diff(best) > guard)
        .map(|i| score(i).abs())
        .fold(0., f64::max);
    let margin = peak.abs() - runner_up;
    result["confidence"] = json!(margin);
    result["status"] = if peak.abs() < 0.55 {
        json!("weak")
    } else if margin < 0.12 {
        json!("ambiguous")
    } else if best.unsigned_abs() == search {
        json!("boundary")
    } else {
        result["samples"] = json!(best);
        result["ms"] = json!(1000. * best as f64 / f64::from(rate));
        result["correlation"] = json!(peak);
        json!("ok")
    };
    result
}

fn delta(a: f64, b: f64) -> Option<f64> {
    (a >= POWER_FLOOR && b >= POWER_FLOOR).then(|| 10. * (b / a).log10())
}

fn relative(a: f64, b: f64, totals: [f64; 2]) -> Option<f64> {
    let change = delta(a, b)?;
    let level = delta(totals[0], totals[1])?;
    (a >= SHARE_FLOOR * totals[0] && b >= SHARE_FLOOR * totals[1]).then_some(change - level)
}

/// Inputs have passed the same-length, finite, nonempty checks in lab::compare.
/// All storage is bounded by the transform size, independent of clip length.
pub(super) fn compare(a: Stereo<'_>, b: Stereo<'_>, rate: u32) -> Value {
    let frames = a.0.len();
    let size = (rate as usize / 12).next_power_of_two().clamp(1024, 16384);
    let width = size - size / 8;
    let hop = width / 2;
    let bin_hz = f64::from(rate) / size as f64;
    // Half-overlap sine-of-squared-sine windows satisfy w²[i]+w²[i+hop]=1.
    // Include leading and trailing zero padding so Parseval counts every sample
    // exactly once, even if all the energy is in an endpoint impulse.
    let window: Vec<_> = (0..width)
        .map(|i| {
            let theta = PI * (i as f64 + 0.5) / width as f64;
            (0.5 * PI * theta.sin().powi(2)).sin()
        })
        .collect();
    let mut planner = FftPlanner::<f64>::new();
    let fft = planner.plan_fft_forward(size);
    let inverse = planner.plan_fft_inverse(size);
    let mut scratch = vec![
        Complex64::default();
        fft.get_inplace_scratch_len()
            .max(inverse.get_inplace_scratch_len())
    ];
    let mut x = vec![Complex64::default(); size];
    let mut y = x.clone();
    let mut cross = x.clone();
    let mut bins = vec![[0.; 2]; size];
    let mut windows = 0;
    for center in (0..frames + hop).step_by(hop) {
        pack(&mut x, a, &window, center);
        pack(&mut y, b, &window, center);
        fft.process_with_scratch(&mut x, &mut scratch);
        fft.process_with_scratch(&mut y, &mut scratch);
        for i in 0..size {
            bins[i][0] += x[i].norm_sqr();
            bins[i][1] += y[i].norm_sqr();
            cross[i] += x[i].conj() * y[i];
        }
        windows += 1;
    }
    let nyquist = f64::from(rate) / 2.;
    let edges = &DIAGNOSTIC_EDGES_HZ[..DIAGNOSTIC_EDGES_HZ.partition_point(|&hz| hz < nyquist)];
    let mut powers = [[0.; 2]; NAMES.len()];
    // Folding positive and negative frequencies cancels cross-channel terms
    // from the complex stereo packing. DC and Nyquist are counted only once.
    for i in 1..size / 2 {
        let other = bins[size - i];
        bins[i][0] += other[0];
        bins[i][1] += other[1];
    }
    let folded = &bins[..=size / 2];
    for (i, pair) in folded.iter().enumerate() {
        let hz = i as f64 * bin_hz;
        let band = edges.partition_point(|&edge| hz >= edge);
        powers[band][0] += pair[0];
        powers[band][1] += pair[1];
    }
    let scale = size as f64 * 2. * frames as f64;
    let mut totals = [0.; 2];
    let mut high = [0.; 2];
    for (i, pair) in powers.iter_mut().enumerate() {
        for c in 0..2 {
            pair[c] /= scale;
            totals[c] += pair[c];
            if i >= 4 {
                high[c] += pair[c];
            }
        }
    }
    let rms_delta = delta(totals[0], totals[1]);
    let bin_variation = rms_delta.map(|_| {
        let sa = 1. / (totals[0] * scale);
        let sb = 1. / (totals[1] * scale);
        let sum = folded
            .iter()
            .map(|[a, b]| (a * sa - b * sb).abs())
            .sum::<f64>();
        (sum * 0.5).min(1.)
    });
    let balance = relative(high[0], high[1], totals)
        .zip(relative(totals[0] - high[0], totals[1] - high[1], totals))
        .map(|(treble, bass)| treble - bass);
    let mut bands = Vec::new();
    let mut largest = Value::Null;
    let mut max_shift = 0.;
    let mut variation = 0.;
    let mut low_hz = 0.;
    for (i, &high_hz) in edges.iter().chain([&nyquist]).enumerate() {
        let [pa, pb] = powers[i];
        let fa = (totals[0] >= POWER_FLOOR).then(|| pa / totals[0]);
        let fb = (totals[1] >= POWER_FLOOR).then(|| pb / totals[1]);
        let shift = fa.zip(fb).map(|(x, y)| y - x);
        let delta_db = delta(pa, pb);
        let relative_db = relative(pa, pb, totals);
        let id = NAMES[i];
        bands.push(json!({
            "band":id, "low_hz":low_hz, "high_hz":high_hz,
            "a_fraction":fa, "b_fraction":fb, "delta_fraction":shift,
            "a_rms_dbfs":db(pa.sqrt()), "b_rms_dbfs":db(pb.sqrt()),
            "delta_db":delta_db, "relative_db":relative_db
        }));
        if let Some(change) = shift {
            variation += change.abs();
            if change.abs() > max_shift && change.abs() >= SALIENT && frames >= width {
                max_shift = change.abs();
                largest = json!({"band":id,"delta_fraction":change,"delta_db":delta_db,"relative_db":relative_db});
            }
        }
        low_hz = high_hz;
    }
    inverse.process_with_scratch(&mut cross, &mut scratch);
    let norm = scale * (totals[0] * totals[1]).sqrt();
    json!({
        "bands":bands, "rms_delta_db":rms_delta, "balance_delta_db":balance,
        "redistributed_fraction":rms_delta.map(|_| (0.5 * variation).min(1.)),
        "bin_redistributed_fraction":bin_variation,
        "largest_shift":largest, "lag":lag(&cross, norm, frames, rate, rms_delta.is_some()),
        "fft_size":size, "bin_hz":bin_hz, "windows":windows,
        "window_frames":width, "short_clip":frames < width
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    const RATE: u32 = 48_000;
    const N: usize = RATE as usize;

    fn noise(mut seed: u32) -> Vec<f32> {
        (0..N)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                (seed as i32) as f32 / i32::MAX as f32
            })
            .collect()
    }

    fn near(value: &Value, expected: f64, tolerance: f64) {
        let actual = value.as_f64().unwrap();
        assert!(
            (actual - expected).abs() <= tolerance,
            "got {actual}, expected {expected}"
        );
    }

    #[test]
    fn gain_changes_rms_but_preserves_every_share() {
        let l = noise(215);
        let r = noise(324);
        let l2: Vec<_> = l.iter().map(|x| 2. * x).collect();
        let r2: Vec<_> = r.iter().map(|x| 2. * x).collect();
        let m = compare((&l, &r), (&l2, &r2), RATE);
        let gain = 20. * 2f64.log10();
        near(&m["rms_delta_db"], gain, 1e-10);
        near(&m["redistributed_fraction"], 0., 1e-10);
        near(&m["balance_delta_db"], 0., 1e-10);
        assert!(m["largest_shift"].is_null());
        assert_eq!(m["lag"]["samples"], 0);
        near(&m["lag"]["correlation"], 1., 1e-10);
        for band in m["bands"].as_array().unwrap() {
            near(&band["delta_db"], gain, 1e-10);
            near(&band["relative_db"], 0., 1e-10);
            near(&band["delta_fraction"], 0., 1e-10);
        }
    }

    #[test]
    fn moving_average_matches_the_analytic_response() {
        let input = |i: isize| {
            let angle = TAU * i as f64 / f64::from(RATE);
            (0.4 * ((angle * 375.).sin() + (angle * 18_000.).sin())) as f32
        };
        let a: Vec<_> = (0..N as isize).map(input).collect();
        let b: Vec<_> = (0..N as isize)
            .map(|i| (input(i) + input(i - 1)) * 0.5)
            .collect();
        let m = compare((&a, &a), (&b, &b), RATE);
        let gain = |f: f64| 20. * (PI * f / f64::from(RATE)).cos().log10();
        let expected = gain(18_000.) - gain(375.);
        let low = &m["bands"][2];
        let high = &m["bands"][6];
        near(&low["a_fraction"], 0.5, 0.002);
        near(&high["a_fraction"], 0.5, 0.002);
        near(&low["delta_db"], gain(375.), 0.01);
        near(&high["delta_db"], gain(18_000.), 0.01);
        near(&m["balance_delta_db"], expected, 0.01);
        assert!(low["relative_db"].as_f64().unwrap() > 2.);
        assert!(high["relative_db"].as_f64().unwrap() < -5.);
        assert!(m["largest_shift"]["delta_fraction"].as_f64().unwrap().abs() > 0.36);
        near(&m["redistributed_fraction"], 0.3722, 0.002);
    }

    #[test]
    fn within_band_change_survives_stereo_spectrum_folding() {
        let quadrature = |hz: f64| -> (Vec<f32>, Vec<f32>) {
            (0..N)
                .map(|i| {
                    let phase = TAU * hz * i as f64 / f64::from(RATE);
                    (phase.cos() as f32, phase.sin() as f32)
                })
                .unzip()
        };
        let (l, r) = quadrature(1000.);
        let (u, v) = quadrature(1500.);
        let swapped = compare((&l, &r), (&r, &l), RATE);
        near(&swapped["bin_redistributed_fraction"], 0., 1e-10);
        let moved = compare((&l, &r), (&u, &v), RATE);
        assert!(moved["bin_redistributed_fraction"].as_f64().unwrap() > 0.99);
        assert!(moved["redistributed_fraction"].as_f64().unwrap() < 0.001);
        assert!(moved["largest_shift"].is_null());
    }

    #[test]
    fn polarity_and_channel_swaps_do_not_masquerade_as_eq() {
        let x = noise(99);
        let inverse: Vec<_> = x.iter().map(|v| -v).collect();
        let zero = vec![0.; N];
        let m = compare((&x, &inverse), (&inverse, &x), RATE);
        near(&m["redistributed_fraction"], 0., 1e-10);
        near(&m["lag"]["correlation"], -1., 1e-10);
        let swap = compare((&x, &zero), (&zero, &x), RATE);
        near(&swap["redistributed_fraction"], 0., 1e-10);
        assert_eq!(swap["lag"]["status"], "weak");
        assert!(swap["lag"]["samples"].is_null());
        let mono = compare((&x, &x), (&zero, &x), RATE);
        near(&mono["rms_delta_db"], -10. * 2f64.log10(), 1e-10);
        near(&mono["redistributed_fraction"], 0., 1e-10);
    }

    #[test]
    fn broadband_lag_reports_direction_and_inverted_polarity() {
        let x = noise(8845);
        let y: Vec<_> = x.iter().map(|v| -v).collect();
        let delay = |v: &[f32], k: usize| {
            let mut delayed = vec![0.; N];
            delayed[k..].copy_from_slice(&v[..N - k]);
            delayed
        };
        let u = delay(&y, 137);
        let v = delay(&x, 137);
        let forward = compare((&x, &y), (&u, &v), RATE);
        let backward = compare((&u, &v), (&x, &y), RATE);
        assert_eq!(forward["lag"]["samples"], 137);
        assert_eq!(backward["lag"]["samples"], -137);
        near(&forward["lag"]["ms"], 137. / 48., 1e-12);
        assert!(forward["lag"]["correlation"].as_f64().unwrap() < -0.95);
        assert!(forward["lag"]["confidence"].as_f64().unwrap() > 0.9);
        let boundary = delay(&x, 480);
        let m = compare((&x, &x), (&boundary, &boundary), RATE);
        assert_eq!(m["lag"]["status"], "boundary");
        assert!(m["lag"]["samples"].is_null());
    }

    #[test]
    fn unclear_lag_does_not_yield_a_delay_claim() {
        let tone: Vec<_> = (0..N)
            .map(|i| (TAU * i as f64 / 48.).sin() as f32)
            .collect();
        let m = compare((&tone, &tone), (&tone, &tone), RATE);
        assert_eq!(m["lag"]["status"], "ambiguous");
        assert!(m["lag"]["samples"].is_null());
        let x = noise(89);
        let y = noise(91);
        let m = compare((&x, &x), (&y, &y), RATE);
        assert_eq!(m["lag"]["status"], "weak");
        assert!(m["lag"]["ms"].is_null());
    }

    #[test]
    fn endpoint_impulses_conserve_energy_even_for_partial_windows() {
        for n in [1, 1791, 1792, 1793, 3584, 3585, 9197] {
            let mut first = vec![0.; n];
            let mut last = first.clone();
            first[0] = 1.;
            last[n - 1] = 0.5;
            let m = compare((&first, &first), (&last, &last), RATE);
            let bands = m["bands"].as_array().unwrap();
            let db_power = |key: &str| {
                bands
                    .iter()
                    .map(|b| 10f64.powf(b[key].as_f64().unwrap() / 10.))
                    .sum::<f64>()
            };
            assert!((db_power("a_rms_dbfs") * n as f64 - 1.).abs() < 1e-11);
            assert!((db_power("b_rms_dbfs") * n as f64 - 0.25).abs() < 1e-11);
            near(&m["redistributed_fraction"], 0., 1e-10);
            if n == 1 {
                assert_eq!(m["lag"]["status"], "too_short");
                assert_eq!(m["short_clip"], true);
            }
        }
    }

    #[test]
    fn nyquist_edges_and_silence_are_explicit() {
        let x = [1., -1., 1., -1.];
        let zero = [0.; 4];
        for (rate, count) in [(8000, 5), (12000, 5), (16000, 6), (24000, 6), (192000, 7)] {
            let m = compare((&x, &x), (&zero, &zero), rate);
            let bands = m["bands"].as_array().unwrap();
            assert_eq!(bands.len(), count);
            near(&bands.last().unwrap()["high_hz"], rate as f64 / 2., 0.);
            let sum = bands
                .iter()
                .map(|b| b["a_fraction"].as_f64().unwrap())
                .sum::<f64>();
            assert!((sum - 1.).abs() < 1e-12);
            for band in bands {
                assert!(band["b_fraction"].is_null() && band["relative_db"].is_null());
                assert!(band["b_rms_dbfs"].is_null() && band["delta_db"].is_null());
            }
        }
        for amplitude in [0., 1e-10] {
            let quiet = [amplitude; 4];
            let m = compare((&quiet, &quiet), (&quiet, &quiet), RATE);
            for key in [
                "rms_delta_db",
                "balance_delta_db",
                "redistributed_fraction",
                "bin_redistributed_fraction",
                "largest_shift",
            ] {
                assert!(m[key].is_null());
            }
            assert_eq!(m["lag"]["status"], "silent");
        }
    }
}
