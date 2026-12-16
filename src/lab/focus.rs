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

/// Pack stereo into one complex FFT. A real, even frequency mask has a
/// real inverse, so it acts on L and R independently with identical phase.
fn filter(left: &[f32], right: &[f32], gains: &[f64]) -> (Vec<f32>, Vec<f32>) {
    let size = gains.len();
    let hop = size / 4;
    let n = left.len();
    let mut planner = FftPlanner::<f64>::new();
    let forward = planner.plan_fft_forward(size);
    let inverse = planner.plan_fft_inverse(size);
    let scratch_len = forward
        .get_inplace_scratch_len()
        .max(inverse.get_inplace_scratch_len());
    let mut scratch = vec![Complex64::default(); scratch_len];
    let mut bins = vec![Complex64::default(); size];
    let mut accum = vec![Complex64::default(); size];
    let window: Vec<_> = (0..size)
        .map(|i| (PI * (i as f64 + 0.5) / size as f64).sin().powi(2))
        .collect();
    // Four quarter-shifted Hann windows sum to 3/2 after squaring.
    // The inverse FFT also needs its ordinary 1/N normalization.
    let norm = 2. / (3. * size as f64);
    let mut out_l = Vec::with_capacity(n);
    let mut out_r = Vec::with_capacity(n);

    // Begin three hops before sample zero, zero-padding both edges. Each
    // real sample is analyzed and synthesized in precisely four frames.
    for end in (hop..n + size).step_by(hop) {
        let start = end.saturating_sub(size);
        let stop = n.min(end);
        let first = size.saturating_sub(end);
        bins[..first].fill(Complex64::default());
        for i in start..stop {
            let k = first + i - start;
            bins[k] = Complex64::new(f64::from(left[i]), f64::from(right[i])) * window[k];
        }
        bins[first + stop - start..].fill(Complex64::default());
        forward.process_with_scratch(&mut bins, &mut scratch);
        for (z, &gain) in bins.iter_mut().zip(gains) {
            *z *= gain;
        }
        inverse.process_with_scratch(&mut bins, &mut scratch);
        for i in start..stop {
            let k = first + i - start;
            accum[i & (size - 1)] += bins[k] * (window[k] * norm);
        }
        if end >= size {
            // Future frames can no longer affect this hop. Retain one ring
            // of double precision accumulators regardless of input duration.
            for i in start..n.min(start + hop) {
                let z = std::mem::take(&mut accum[i & (size - 1)]);
                out_l.push(z.re as f32);
                out_r.push(z.im as f32);
            }
        }
    }
    (out_l, out_r)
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
    ensure!(
        (16..=262144).contains(&fft) && fft.is_power_of_two(),
        "fft_size must be a power of two in 16..=262144"
    );
    let nyquist = f64::from(rate) / 2.;
    ensure!(
        0. <= low && low < high && high <= nyquist,
        "focus requires 0 <= low < high <= Nyquist ({nyquist} Hz)"
    );
    check_finite(left)?;
    check_finite(right)?;

    let bin = f64::from(rate) / fft as f64;
    let transition = 4. * bin;
    let lower = (low - transition).max(0.);
    let upper = (high + transition).min(nyquist);
    let passband_bins = (high / bin).floor() as usize + 1 - (low / bin).ceil() as usize;
    let mut warnings = Vec::new();
    if high - low < bin {
        warnings.push("sub_bin_band");
    }
    if left.len() < fft {
        warnings.push("short_input");
    }
    let (l, r) = if low == 0. && high == nyquist {
        (left.to_vec(), right.to_vec())
    } else {
        let gains: Vec<_> = (0..fft)
            .map(|k| mask(k.min(fft - k) as f64 * bin, low, high, lower, upper))
            .collect();
        let (mut l, mut r) = filter(left, right, &gains);
        // Discard complex FFT roundoff on fully silent channels.
        if left.iter().all(|&x| x == 0.) {
            l.fill(0.);
        }
        if right.iter().all(|&x| x == 0.) {
            r.fill(0.);
        }
        (l, r)
    };
    let metrics = focus_stats((left, right), (&l, &r), rate)?;
    let mut result = json!({
        "fft_size": fft, "hop":fft/4, "bin_hz": bin,
        "low_hz": low, "high_hz": high, "transition_hz": transition,
        "passband_hz":[low,high], "stopband_edges_hz":[lower,upper],
        "passband_bins": passband_bins, "warnings":warnings,
    });
    if let Value::Object(metrics) = metrics {
        result.as_object_mut().unwrap().extend(metrics);
    }
    Ok((l, r, result))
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
