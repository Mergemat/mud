//! Offline, sample-aligned stereo frequency selection. See docs/FOCUS.md.

use std::f64::consts::PI;

use anyhow::{Result, ensure};
use rustfft::{FftPlanner, num_complex::Complex64};
use serde_json::{Value, json};

use super::{check_finite, check_stereo, db};

type Stereo<'a> = (&'a [f32], &'a [f32]);

fn power(left: f32, right: f32) -> f64 {
    (f64::from(left).powi(2) + f64::from(right).powi(2)) * 0.5
}

/// Measure an already selected interval. Times are relative to the first
/// supplied frame. A time crop can gain energy from neighboring samples.
pub fn focus_stats(dry: Stereo<'_>, wet: Stereo<'_>, rate: u32) -> Result<Value> {
    check_stereo(dry.0, dry.1, rate)?;
    check_stereo(wet.0, wet.1, rate)?;
    ensure!(
        dry.0.len() == wet.0.len(),
        "focus intervals differ in length"
    );
    for x in [dry.0, dry.1, wet.0, wet.1] {
        check_finite(x)?;
    }
    let n = dry.0.len();
    let sr = f64::from(rate);
    let width = n.min((rate as usize + 10) / 20);
    let (mut input, mut output) = (0., 0.);
    let (mut peak, mut peak_frame) = (0., None);
    let (mut running, mut loudest, mut start) = (0., 0., 0);
    for i in 0..n {
        input += power(dry.0[i], dry.1[i]);
        let level = wet.0[i].abs().max(wet.1[i].abs());
        if level > peak {
            peak = level;
            peak_frame = Some(i);
        }
        let p = power(wet.0[i], wet.1[i]);
        output += p;
        if i >= width {
            running -= power(wet.0[i - width], wet.1[i - width]);
        }
        running += p;
        if i + 1 >= width && running > loudest * (1. + 1e-12) {
            loudest = running;
            start = i + 1 - width;
        }
    }
    let event = (loudest > 0.).then(|| {
        json!({
            "time_s": (start as f64 + width as f64 * 0.5) / sr,
            "rms_dbfs": db((loudest / width as f64).sqrt()),
        })
    });
    Ok(json!({
        "sample_rate": rate, "frames": n,
        "input_energy": input, "output_energy": output,
        "energy_share": (input > 0.).then(|| output / input),
        "rms_dbfs": db((output / n as f64).sqrt()),
        "peak_dbfs": db(f64::from(peak)), "peak_frame": peak_frame,
        "peak_s": peak_frame.map(|i| i as f64 / sr),
        "loudest": event,
    }))
}

fn raised_cosine(t: f64) -> f64 {
    if t <= 0. {
        0.
    } else if t >= 1. {
        1.
    } else {
        0.5 - 0.5 * (PI * t).cos()
    }
}

fn mask(hz: f64, low: f64, high: f64, lower: f64, upper: f64) -> f64 {
    if hz < low {
        raised_cosine((hz - lower) / (low - lower))
    } else if hz > high {
        raised_cosine((upper - hz) / (upper - high))
    } else {
        1.
    }
}

/// Compute the forward transform of each stereo input once per hop. Each
/// passband owns one overlap-add ring per input. The consumer receives only
/// finalized samples and can accumulate measurements without storing audio.
fn render_bank<const N: usize>(
    inputs: [Stereo<'_>; N],
    size: usize,
    gains: &[&[f64]],
    mut consume: impl FnMut(usize, usize, &[[[f32; 2]; N]]),
) {
    let hop = size / 4;
    let n = inputs[0].0.len();
    let mut planner = FftPlanner::<f64>::new();
    let forward = planner.plan_fft_forward(size);
    let inverse = planner.plan_fft_inverse(size);
    let scratch_len = forward
        .get_inplace_scratch_len()
        .max(inverse.get_inplace_scratch_len());
    let mut scratch = vec![Complex64::default(); scratch_len];
    let mut bins = vec![vec![Complex64::default(); size]; N];
    let mut masked = vec![Complex64::default(); size];
    let mut overlap = vec![vec![Complex64::default(); size]; gains.len() * N];
    let mut block = vec![[[0f32; 2]; N]; hop];
    let silent = inputs.map(|(l, r)| [l, r].map(|samples| samples.iter().all(|&x| x == 0.)));
    let window: Vec<_> = (0..size)
        .map(|i| (PI * (i as f64 + 0.5) / size as f64).sin().powi(2))
        .collect();
    let norm = 2. / (3. * size as f64);
    // Every sample has four contributions, including at both padded edges.
    for end in (hop..n + size).step_by(hop) {
        let start = end.saturating_sub(size);
        let stop = n.min(end);
        let first = size.saturating_sub(end);
        let len = if end >= size { hop.min(n - start) } else { 0 };
        for (frame, (left, right)) in bins.iter_mut().zip(inputs) {
            frame[..first].fill(Complex64::default());
            for i in start..stop {
                let k = first + i - start;
                frame[k] = Complex64::new(f64::from(left[i]), f64::from(right[i])) * window[k];
            }
            frame[first + stop - start..].fill(Complex64::default());
            forward.process_with_scratch(frame, &mut scratch);
        }
        for (band, taps) in gains.iter().enumerate() {
            for (src, spectrum) in bins.iter().enumerate() {
                let accum = &mut overlap[band * N + src];
                for ((z, &x), &gain) in masked.iter_mut().zip(spectrum).zip(*taps) {
                    *z = x * gain;
                }
                inverse.process_with_scratch(&mut masked, &mut scratch);
                for i in start..stop {
                    let k = first + i - start;
                    accum[i & (size - 1)] += masked[k] * (window[k] * norm);
                }
                for (j, sample) in block[..len].iter_mut().enumerate() {
                    let z = std::mem::take(&mut accum[(start + j) & (size - 1)]);
                    // Remove complex FFT roundoff on silent channels.
                    sample[src] = [
                        if silent[src][0] { 0. } else { z.re as f32 },
                        if silent[src][1] { 0. } else { z.im as f32 },
                    ];
                }
            }
            if len != 0 {
                consume(band, start, &block[..len]);
            }
        }
    }
}

fn filter(left: &[f32], right: &[f32], gains: &[f64]) -> (Vec<f32>, Vec<f32>) {
    let mut l = Vec::with_capacity(left.len());
    let mut r = Vec::with_capacity(left.len());
    render_bank([(left, right)], gains.len(), &[gains], |_, _, samples| {
        for &[[x, y]] in samples {
            l.push(x);
            r.push(y);
        }
    });
    (l, r)
}

/// Both focus and compare use the same exact passband and four-bin shoulders.
fn design(rate: u32, fft: usize, low: f64, high: f64, len: usize) -> Result<(Vec<f64>, Value)> {
    ensure!(
        (16..=262144).contains(&fft) && fft.is_power_of_two(),
        "fft_size must be a power of two in 16..=262144"
    );
    let nyquist = f64::from(rate) / 2.;
    ensure!(
        0. <= low && low < high && high <= nyquist,
        "expected 0 <= low < high <= Nyquist ({nyquist} Hz)"
    );
    let bin = f64::from(rate) / fft as f64;
    let transition = 4. * bin;
    let lower = (low - transition).max(0.);
    let upper = (high + transition).min(nyquist);
    let passband_bins = (high / bin).floor() as usize + 1 - (low / bin).ceil() as usize;
    let mut warnings = Vec::new();
    if high - low < bin {
        warnings.push("sub_bin_band");
    }
    if len < fft {
        warnings.push("short_input");
    }
    let gains = if low == 0. && high == nyquist {
        vec![]
    } else {
        (0..fft)
            .map(|k| mask(k.min(fft - k) as f64 * bin, low, high, lower, upper))
            .collect()
    };
    Ok((
        gains,
        json!({
            "fft_size": fft, "hop":fft/4, "bin_hz": bin,
            "low_hz": low, "high_hz": high, "transition_hz": transition,
            "passband_hz":[low,high], "stopband_edges_hz":[lower,upper],
            "passband_bins":passband_bins, "warnings":warnings,
        }),
    ))
}

/// Select `[low, high]` Hz in a stereo signal without shifting its timeline.
/// Four-bin cosine shoulders extend outward, clipped at DC and Nyquist.
pub fn isolate(
    left: &[f32],
    right: &[f32],
    rate: u32,
    fft: usize,
    low: f64,
    high: f64,
) -> Result<(Vec<f32>, Vec<f32>, Value)> {
    check_stereo(left, right, rate)?;
    check_finite(left)?;
    check_finite(right)?;
    let (gains, mut result) = design(rate, fft, low, high, left.len())?;
    let (l, r) = if gains.is_empty() {
        (left.to_vec(), right.to_vec())
    } else {
        filter(left, right, &gains)
    };
    let metrics = focus_stats((left, right), (&l, &r), rate)?;
    if let Value::Object(metrics) = metrics {
        result.as_object_mut().unwrap().extend(metrics);
    }
    Ok((l, r, result))
}

/// Passband edges in Hz, inclusive. Adjacent masks overlap in their skirts.
#[derive(Clone, Copy, Debug)]
pub struct Band(pub f64, pub f64);

impl std::str::FromStr for Band {
    type Err = &'static str;

    fn from_str(value: &str) -> std::result::Result<Self, Self::Err> {
        let error = "expected LOW..HIGH in Hz with 0 <= LOW < HIGH";
        let (lo, hi) = value.split_once("..").ok_or(error)?;
        let band = Band(
            lo.trim().parse().map_err(|_| error)?,
            hi.trim().parse().map_err(|_| error)?,
        );
        (0. <= band.0 && band.0 < band.1 && band.1.is_finite())
            .then_some(band)
            .ok_or(error)
    }
}

/// Measure both sides of a comparison through the same filters as focus.
/// Filter before slicing so a transient just outside a time selection is
/// treated identically to the corresponding part of the audition clip.
/// A ratio requires at least -120 dBFS RMS on both sides, independently
/// per component. Correlation requires the same support in stereo RMS.
pub fn compare_bands(
    a: Stereo<'_>,
    b: Stereo<'_>,
    rate: u32,
    fft: usize,
    bands: &[Band],
    windows: &[std::ops::Range<usize>],
) -> Result<Vec<Value>> {
    use super::{
        difference::INPUT_GATE,
        dynamics::{Pair, pair_report},
    };
    check_stereo(a.0, a.1, rate)?;
    check_stereo(b.0, b.1, rate)?;
    let n = a.0.len();
    ensure!(n == b.0.len(), "comparison requires equal lengths");
    ensure!((1..=16).contains(&bands.len()), "choose 1 to 16 passbands");
    let entire = 0..n;
    let windows = if windows.is_empty() {
        std::slice::from_ref(&entire)
    } else {
        windows
    };
    ensure!(
        windows.len() <= 16 && windows.iter().all(|w| w.start < w.end && w.end <= n),
        "choose up to 16 nonempty windows within both inputs"
    );
    for samples in [a.0, a.1, b.0, b.1] {
        check_finite(samples)?;
    }
    let designs = bands
        .iter()
        .map(|&Band(low, high)| design(rate, fft, low, high, n))
        .collect::<Result<Vec<_>>>()?;
    let mut pairs = vec![vec![Pair::default(); windows.len()]; bands.len()];
    let active: Vec<_> = designs
        .iter()
        .enumerate()
        .filter_map(|(i, (g, _))| (!g.is_empty()).then_some(i))
        .collect();
    // Bound the overlap rings at 32 MiB even at the largest FFT.
    for group in active.chunks(1_048_576 / fft) {
        let gains: Vec<_> = group.iter().map(|&i| designs[i].0.as_slice()).collect();
        render_bank([a, b], fft, &gains, |slot, start, samples| {
            for (w, pair) in windows.iter().zip(&mut pairs[group[slot]]) {
                let first = w.start.saturating_sub(start);
                let end = w.end.saturating_sub(start).min(samples.len());
                if first < end {
                    for &[x, y] in &samples[first..end] {
                        pair.push(x, y);
                    }
                }
            }
        });
    }
    let mut rows = Vec::with_capacity(bands.len() * windows.len());
    for ((gains, spec), results) in designs.into_iter().zip(pairs) {
        for (pair, window) in results.into_iter().zip(windows) {
            let pair = if gains.is_empty() {
                Pair::measure(a, b, window.clone())
            } else {
                pair
            };
            let mut row = pair_report(pair, rate, window.clone(), Some(INPUT_GATE))?;
            row["gain_gate_dbfs"] = json!(INPUT_GATE);
            row.as_object_mut()
                .unwrap()
                .extend(spec.as_object().unwrap().clone());
            rows.push(row);
        }
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    const RATE: u32 = 48000;

    fn signal(n: usize, f: impl Fn(f64) -> f64) -> Vec<f32> {
        (0..n)
            .map(|i| f(TAU * i as f64 / f64::from(RATE)) as f32)
            .collect()
    }

    fn near(v: &Value, expected: f64, tolerance: f64) {
        let actual = v.as_f64().unwrap();
        assert!(
            (actual - expected).abs() < tolerance,
            "{actual} != {expected} ± {tolerance}"
        );
    }

    fn check(a: &[f32], b: &[f32], tolerance: f32) {
        assert_eq!(a.len(), b.len());
        for (i, (x, y)) in a.iter().zip(b).enumerate() {
            assert!((x - y).abs() < tolerance, "frame {i}: {x} vs {y}");
        }
    }

    #[test]
    fn band_comparisons_match_filtered_samples_at_any_offset() {
        for n in [1, 13, 128, 9295] {
            let mut dry = signal(n, |w| 0.2 * (3700. * w).sin() + 0.02);
            dry[n - 1] += 0.5;
            let zero = vec![0.; n];
            let wet = signal(n, |w| -0.3 * (476. * w).cos());
            let bands = [
                Band(3000., 5000.),
                Band(0., 24000.),
                Band(0., 40.),
                Band(22000., 24000.),
            ];
            let windows = [0..n, n - 1..n, n / 4..(n / 2 + 1).min(n), 0..1];
            let rows =
                compare_bands((&dry, &zero), (&wet, &dry), RATE, 128, &bands, &windows).unwrap();
            assert_eq!(rows.len(), bands.len() * windows.len());
            for (group, Band(low, high)) in bands.into_iter().enumerate() {
                let (al, ar, _) = isolate(&dry, &zero, RATE, 128, low, high).unwrap();
                let (bl, br, _) = isolate(&wet, &dry, RATE, 128, low, high).unwrap();
                for (slot, w) in windows.iter().enumerate() {
                    let mut expected =
                        crate::lab::compare_window((&al, &ar), (&bl, &br), RATE, w.clone())
                            .unwrap();
                    // The raw time-domain oracle has no filter support gate.
                    // Apply the published cutoff to its independent readings.
                    for (ratio, level) in [
                        ("gain_db", "rms_dbfs"),
                        ("correlation", "rms_dbfs"),
                        ("left_gain_db", "left_dbfs"),
                        ("right_gain_db", "right_dbfs"),
                        ("mid_gain_db", "mid_dbfs"),
                        ("side_gain_db", "side_dbfs"),
                    ] {
                        if ["a", "b"]
                            .iter()
                            .any(|&k| expected[k][level].as_f64().is_none_or(|x| x < -120.))
                        {
                            expected[ratio] = Value::Null;
                        }
                    }
                    let actual = &rows[group * windows.len() + slot];
                    for (key, value) in expected.as_object().unwrap() {
                        assert_eq!(
                            &actual[key], value,
                            "{n} frames, {low}..{high}, {w:?}, {key}"
                        );
                    }
                    assert!(actual["right_gain_db"].is_null());
                    assert_eq!(actual["low_hz"], low);
                }
            }
        }
    }

    #[test]
    fn support_is_independent_for_stereo_channels_and_mid_side() {
        let measure = |[l, r]: [f32; 2], [x, y]: [f32; 2]| {
            compare_bands(
                (&[l; 64], &[r; 64]),
                (&[x; 64], &[y; 64]),
                RATE,
                64,
                &[Band(0., 24000.)],
                &[],
            )
            .unwrap()
            .pop()
            .unwrap()
        };
        let row = measure([1e-7, 0.5], [0.01, 0.25]);
        assert!(row["left_gain_db"].is_null());
        assert!(row["a"]["left_dbfs"].as_f64().unwrap() < -120.);
        near(&row["right_gain_db"], -20. * 2f64.log10(), 1e-12);
        assert!(row["gain_db"].is_number() && row["correlation"].is_number());
        for sign in [-1., 1.] {
            let row = measure([0.25, 0.5], [0.25000006, sign * 0.25]);
            assert_eq!(row["side_gain_db"].is_null(), sign > 0.);
            assert_eq!(row["mid_gain_db"].is_null(), sign < 0.);
        }
        let unsupported = measure([0.9e-6; 2], [2.2e-6; 2]);
        assert!(unsupported["gain_db"].is_null() && unsupported["correlation"].is_null());
        let supported = measure([1.1e-6; 2], [2.2e-6; 2]);
        near(&supported["gain_db"], 20. * 2f64.log10(), 1e-12);
        near(&supported["correlation"], 1., 1e-12);
        // An explicit raw interval retains the exact mathematical ratio.
        let quiet = &[0.9e-6; 64][..];
        let raw = crate::lab::compare_window((quiet, quiet), (quiet, quiet), RATE, 0..64).unwrap();
        near(&raw["gain_db"], 0., 1e-12);
        near(&raw["correlation"], 1., 1e-12);
    }

    #[test]
    fn silent_and_invalid_bands_are_not_misreported_as_zero_db_gain() {
        let z = [0.; 9];
        let a = (&z[..], &z[..]);
        let rows = compare_bands(a, a, RATE, 16, &[Band(400., 600.)], &[]).unwrap();
        assert!(rows[0]["gain_db"].is_null());
        assert!(rows[0]["a"]["rms_dbfs"].is_null());
        assert_eq!(rows[0]["warnings"], json!(["sub_bin_band", "short_input"]));
        assert!(compare_bands(a, a, RATE, 16, &[Band(0., 24001.)], &[]).is_err());
        assert!(compare_bands(a, a, RATE, 0, &[Band(0., 1200.)], &[]).is_err());
        assert!(compare_bands(a, a, RATE, 16, &[Band(0., 1200.); 17], &[]).is_err());
        assert!(compare_bands(a, a, RATE, 16, &[Band(0., 1200.)], &[0..8, 8..10]).is_err());
    }

    #[test]
    fn four_way_overlap_reconstructs_every_frame_including_edges() {
        for (size, n) in [
            (16, 1),
            (16, 3),
            (16, 4),
            (16, 5),
            (64, 64),
            (128, 157),
            (4096, 9117),
        ] {
            let l = signal(n, |w| 0.6 * (w * 426.71).cos() + 0.12);
            let r = signal(n, |w| (w * 1133.17).sin() - 0.03);
            // Exercise the synthesis path directly, bypassing the public
            // fast path that copies a full-band input bit for bit.
            let (a, b) = filter(&l, &r, &vec![1.; size]);
            check(&l, &a, 1e-7);
            check(&r, &b, 1e-7);
            let (a, b, v) = isolate(&l, &r, RATE, size, 0., 24000.).unwrap();
            assert_eq!(l, a);
            assert_eq!(r, b);
            near(&v["energy_share"], 1., 1e-12);
        }
    }

    #[test]
    fn time_domain_convolution_matches_packed_fft_and_taper() {
        // Independent reference: directly synthesize a real circular
        // impulse kernel with a two-sided cosine series. A 32-point FFT
        // at 8 kHz gives 250 Hz bins and four-bin shoulders.
        let n = 83;
        let l = signal(n, |w| (w * 3217.4).sin() + 0.1);
        let r = signal(n, |w| 0.5 * (w * 9117.8).cos());
        let (a, b, v) = isolate(&l, &r, 8000, 32, 1250., 2500.).unwrap();
        near(&v["transition_hz"], 1000., 1e-12);
        assert_eq!(v["stopband_edges_hz"], json!([250., 3500.]));
        assert_eq!(v["passband_bins"], 6);
        let kernel: Vec<f64> = (0..32)
            .map(|t| {
                (0..32)
                    .map(|k| {
                        let bin: usize = k.min(32 - k);
                        let dist = bin.abs_diff(bin.clamp(5, 10)) as f64;
                        let gain = (PI * dist.min(4.) / 8.).cos().powi(2);
                        gain * (TAU * (k * t) as f64 / 32.).cos() / 32.
                    })
                    .sum()
            })
            .collect();
        let window = |k: usize| 0.5 - 0.5 * (TAU * (k as f64 + 0.5) / 32.).cos();
        for (source, actual) in [(&l, &a), (&r, &b)] {
            let mut expected = vec![0.; n];
            for start in (-24isize..n as isize).step_by(8) {
                for i in 0..32 {
                    let out = (start + i as isize) as usize;
                    if out >= n {
                        continue;
                    }
                    for j in 0..32 {
                        let input = (start + j as isize) as usize;
                        if input < n {
                            expected[out] += f64::from(source[input])
                                * window(j)
                                * kernel[(i + 32 - j) % 32]
                                * window(i)
                                / 1.5;
                        }
                    }
                }
            }
            let reference: Vec<_> = expected.into_iter().map(|x| x as f32).collect();
            check(actual, &reference, 1e-7);
        }
    }

    #[test]
    fn narrow_selection_retains_quadrature_and_rejects_the_other_tone() {
        let size = 4096;
        let n = 7 * size + 71;
        let l = signal(n, |w| 0.6 * (3000. * w).cos() + 0.3 * (15000. * w).sin());
        let r = signal(n, |w| 0.8 * (3000. * w).sin() - 0.1 * (15000. * w).cos());
        let (a, b, s) = isolate(&l, &r, RATE, size, 2988., 3012.).unwrap();
        assert_eq!(s["passband_bins"], 3);
        assert_eq!(s["warnings"], json!([]));
        assert!(s["energy_share"].as_f64().unwrap() < 1.);
        let inner = size..n - size;
        check(
            &a[inner.clone()],
            &signal(n, |w| 0.6 * (3000. * w).cos())[inner.clone()],
            2e-7,
        );
        check(
            &b[inner.clone()],
            &signal(n, |w| 0.8 * (3000. * w).sin())[inner],
            2e-7,
        );
        let (a, b, s) = isolate(&l, &r, RATE, size, 3000.2, 3000.3).unwrap();
        assert_eq!(s["passband_bins"], 0);
        assert_eq!(s["warnings"], json!(["sub_bin_band"]));
        // No exact bin lies in this very narrow request. Its smooth
        // shoulders retain nearby energy, without flipping phase.
        assert!(a[size] > 0.54 && a[size] < 0.6);
        assert!(b[size + 4] > 0.72 && b[size + 4] < 0.8);
    }

    #[test]
    fn an_impulse_at_either_edge_keeps_its_frame_and_center_gain() {
        let mut expected: Option<f32> = None;
        for t in [0, 1, 255, 256, 1029, 3558, 3559] {
            let mut x = vec![0.; 3560];
            x[t] = 1.;
            let zeros = vec![0.; x.len()];
            let (l, r, s) = isolate(&x, &zeros, RATE, 1024, 1500., 6000.).unwrap();
            assert_eq!(s["peak_frame"], t);
            near(&s["peak_s"], t as f64 / 48000., 1e-12);
            assert_eq!(r, zeros);
            assert!(l.iter().all(|x| x.is_finite()));
            assert!((l[t] - *expected.get_or_insert(l[t])).abs() < 1e-7);
            // Bins 32..128 and three fractional bins on each side of each lobe.
            assert!((l[t] - 200. / 1024.).abs() < 1e-7);
        }
    }

    #[test]
    fn padded_context_crop_matches_full_file_sample_for_sample() {
        let size = 512;
        let hop = size / 4;
        let l = signal(size * 16, |w| {
            0.5 * (411. * w).sin() + 0.1 * (12345. * w).cos()
        });
        let r: Vec<_> = l.iter().map(|v| -v).collect();
        let (a, b, _) = isolate(&l, &r, RATE, size, 100., 1100.).unwrap();
        let (start, stop) = (1939, 5925);
        let offset = (start - size) / hop * hop;
        let slice = offset..stop + size;
        let (c, d, _) = isolate(&l[slice.clone()], &r[slice], RATE, size, 100., 1100.).unwrap();
        let region = start - offset..stop - offset;
        assert_eq!(a[start..stop], c[region.clone()]);
        assert_eq!(b[start..stop], d[region]);
        assert!(a.iter().zip(&b).all(|(x, y)| (x + y).abs() < 1e-7));
    }

    #[test]
    fn level_energy_and_loudest_are_relative_to_measurement_start() {
        let dry = vec![0.5; 10000];
        let mut x = vec![0.; 10000];
        let silence = vec![0.; 10000];
        x[4000..6400].fill(0.5);
        let v = focus_stats((&dry, &dry), (&silence, &x), RATE).unwrap();
        near(&v["input_energy"], 2500., 1e-12);
        near(&v["output_energy"], 300., 1e-12);
        near(&v["energy_share"], 0.12, 1e-12);
        near(&v["rms_dbfs"], 10. * 0.03f64.log10(), 1e-10);
        near(&v["peak_dbfs"], 20. * 0.5f64.log10(), 1e-10);
        assert_eq!(v["peak_frame"], 4000);
        near(&v["peak_s"], 4000. / 48000., 1e-12);
        near(&v["loudest"]["time_s"], 5200. / 48000., 1e-12);
        near(&v["loudest"]["rms_dbfs"], 10. * 0.125f64.log10(), 1e-10);
        let region = focus_stats((&silence, &silence), (&dry, &dry), RATE).unwrap();
        assert!(region["energy_share"].is_null());
        let region = focus_stats((&x, &x), (&dry, &dry), RATE).unwrap();
        assert!(region["energy_share"].as_f64().unwrap() > 1.);
    }

    #[test]
    fn silence_and_single_sample_cases_are_well_defined() {
        let (a, b, s) = isolate(&[0.], &[0.], RATE, 256, 2000., 6000.).unwrap();
        assert_eq!(s["warnings"], json!(["short_input"]));
        assert_eq!(a, vec![0.]);
        assert_eq!(b, vec![0.]);
        for key in [
            "peak_frame",
            "peak_dbfs",
            "peak_s",
            "rms_dbfs",
            "energy_share",
            "loudest",
        ] {
            assert_eq!(s.get(key), Some(&Value::Null));
        }
        let (a, b, s) = isolate(&[0.], &[0.25], RATE, 256, 0., 6000.).unwrap();
        assert_eq!(a, vec![0.]);
        assert!(b[0] > 0. && b[0] < 0.25);
        assert_eq!(s["peak_frame"], 0);
        assert_eq!(s["stopband_edges_hz"], json!([0., 6750.]));
    }

    #[test]
    fn rejects_invalid_ranges_and_nonfinite_audio_before_transform() {
        let x = [0., 1.];
        for (lo, hi) in [
            (0., 0.),
            (1., 0.),
            (-1., 100.),
            (0., 24001.),
            (f64::NAN, 100.),
            (0., f64::INFINITY),
        ] {
            assert!(isolate(&x, &x, RATE, 16, lo, hi).is_err());
        }
        for invalid in [0, 8, 19, 524288, usize::MAX] {
            assert!(isolate(&x, &x, RATE, invalid, 20., 4000.).is_err());
        }
        assert!(isolate(&[], &[], RATE, 16, 0., 2000.).is_err());
        assert!(isolate(&x, &[0.], RATE, 16, 0., 2000.).is_err());
        assert!(isolate(&x, &[0., f32::NAN], RATE, 16, 0., 2000.).is_err());
        assert!(isolate(&x, &x, 1, 16, 0., 0.5).is_err());
        assert!(focus_stats((&x, &x), (&[0.], &[0.]), RATE).is_err());
        assert!(focus_stats((&x, &x), (&x, &[0., f32::INFINITY]), RATE).is_err());
    }

    #[test]
    #[ignore = "local performance measurement, run explicitly with --release"]
    fn release_benchmark() {
        use std::{hint::black_box, time::Instant};
        let l = signal(480000, |w| 0.4 * (997. * w).sin() + 0.2 * (4971. * w).sin());
        let r = signal(480000, |w| 0.4 * (997. * w).cos() + 0.2 * (4971. * w).cos());
        let run = || isolate(&l, &r, RATE, 4096, 2000., 6000.).unwrap();
        for _ in 0..3 {
            black_box(run());
        }
        let mut measurements: Vec<_> = (0..31)
            .map(|_| {
                let start = Instant::now();
                let result = black_box(run());
                let elapsed = start.elapsed().as_nanos();
                black_box(result);
                elapsed
            })
            .collect();
        measurements.sort_unstable();
        println!(
            "{}",
            json!({
                "sample_rate":RATE,"frames":l.len(),"fft_size":4096,
                "optimized":!cfg!(debug_assertions),"warmups":3,"iterations":31,
                "p50_ns":measurements[15],"p95_ns":measurements[29],
                "min_ns":measurements[0],"max_ns":measurements[30]
            })
        );
    }
}
