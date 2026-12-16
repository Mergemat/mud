//! Stereo before/after spectra and a bounded residual spectrogram.
//! See docs/DIFFERENCE.md for windowing, support and selector conventions.

use super::{check_finite, check_stereo};
use anyhow::{Result, ensure};
use rustfft::{Fft, FftPlanner, num_complex::Complex64};
use serde_json::{Value, json};
use std::{f64::consts::PI, sync::Arc};

const WIDTH: usize = 1050;
const HEIGHT: usize = 350;
const FLOOR: f64 = -160.;
pub(super) const INPUT_GATE: f64 = -120.;
const SUPPORT: f64 = -96.;
type Stereo<'a> = (&'a [f32], &'a [f32]);

/// Frequency arrays include DC and Nyquist. Cells are row-major in ascending
/// log frequency, with the first sample at the left and DC at the bottom.
pub struct DifferenceMap {
    pub summary: Value,
    pub hz: Vec<f64>,
    pub a_dbfs: Vec<f64>,
    pub b_dbfs: Vec<f64>,
    pub residual_dbfs: Vec<f64>,
    pub delta_db: Vec<Option<f64>>,
    pub width: usize,
    pub height: usize,
    pub cells: Vec<f32>,
}

impl DifferenceMap {
    /// A stored level can be a display floor. Report complete cuts as an
    /// upper bound instead of presenting a clamped delta as a measurement.
    pub fn bin(&self, k: usize) -> Value {
        let mut point = json!({"hz":self.hz[k],"bin":k,"a_dbfs":self.a_dbfs[k],"b_dbfs":self.b_dbfs[k],
            "residual_dbfs":self.residual_dbfs[k],"delta_db":self.delta_db[k]});
        if self.b_dbfs[k] <= FLOOR && self.delta_db[k].is_some() {
            point["delta_upper_bound"] = Value::Bool(true);
        }
        point
    }
}

/// Unfloored spectrum ratios require measured energy on both sides.
/// Absolute levels are available even when the ratio has no support.
pub fn supported_delta(reference: Option<f64>, level: Option<f64>) -> Option<f64> {
    let (a, b) = reference.zip(level)?;
    (a >= INPUT_GATE && b >= INPUT_GATE).then_some(b - a)
}

pub fn difference_map(a: Stereo<'_>, b: Stereo<'_>, rate: u32) -> Result<DifferenceMap> {
    check_stereo(a.0, a.1, rate)?;
    check_stereo(b.0, b.1, rate)?;
    ensure!(a.0.len() == b.0.len(), "comparison requires equal lengths");
    for samples in [a.0, a.1, b.0, b.1] {
        check_finite(samples)?;
    }
    let frames = a.0.len();
    let long = (rate as usize / 2).next_power_of_two().clamp(8192, 65536);
    let short = (rate as usize / 32).next_power_of_two().clamp(512, 8192);
    let size = frames.next_power_of_two().max(16);
    let mut planner = FftPlanner::new();
    let mut map = spectrum(a, b, rate, Grid::new(size.min(long), &mut planner));
    heat(
        a,
        b,
        rate,
        Grid::new(size.min(short), &mut planner),
        &mut map,
    );
    Ok(map)
}

fn level(power: f64) -> f64 {
    if power <= 1e-16 {
        FLOOR
    } else {
        10. * power.log10()
    }
}

struct Grid {
    size: usize,
    fft: Arc<dyn Fft<f64>>,
    scratch: Vec<Complex64>,
    window: Vec<f64>,
}

impl Grid {
    fn new(size: usize, planner: &mut FftPlanner<f64>) -> Self {
        let fft = planner.plan_fft_forward(size);
        let scratch = vec![Complex64::default(); fft.get_inplace_scratch_len()];
        let window = (0..size)
            .map(|i| (PI * (i as f64 + 0.5) / size as f64).sin().powi(2))
            .collect();
        Self {
            size,
            fft,
            scratch,
            window,
        }
    }

    // Pack L + iR. For a residual, subtract in f64 before windowing. Padding
    // on both sides keeps the very first and last samples in a main lobe.
    fn run(
        &mut self,
        dst: &mut [Complex64],
        a: Stereo<'_>,
        b: Option<Stereo<'_>>,
        center: usize,
    ) -> f64 {
        let half = self.size / 2;
        let first = center.saturating_sub(half);
        let last = (center + half).min(a.0.len());
        let start = half.saturating_sub(center);
        let end = start + last - first;
        dst[..start].fill(Complex64::default());
        dst[end..].fill(Complex64::default());
        let w = &self.window[start..end];
        let bins = &mut dst[start..end];
        if let Some(b) = b {
            for (i, (z, &weight)) in (first..last).zip(bins.iter_mut().zip(w)) {
                z.re = (f64::from(b.0[i]) - f64::from(a.0[i])) * weight;
                z.im = (f64::from(b.1[i]) - f64::from(a.1[i])) * weight;
            }
        } else {
            for (i, (z, &weight)) in (first..last).zip(bins.iter_mut().zip(w)) {
                z.re = f64::from(a.0[i]) * weight;
                z.im = f64::from(a.1[i]) * weight;
            }
        }
        self.fft.process_with_scratch(dst, &mut self.scratch);
        if w.len() == self.size {
            half as f64
        } else {
            w.iter().sum()
        }
    }
}

// The opposite FFT bins cancel the L/R cross term. After division by
// coherent_gain² this yields the mean squared *peak* amplitude across channels.
#[inline]
fn pair(k: usize, n: usize) -> (usize, f64) {
    if k == 0 || k == n / 2 {
        (k, 0.25)
    } else {
        (n - k, 1.)
    }
}

fn spectrum(a: Stereo<'_>, b: Stereo<'_>, rate: u32, mut grid: Grid) -> DifferenceMap {
    let n = grid.size;
    let bins = n / 2 + 1;
    let mut x = vec![Complex64::default(); n];
    let mut y = x.clone();
    let mut powers = vec![[0.; 3]; bins];
    let mut supported = vec![0usize; bins];
    // A hard transition to zero in a half-window at either file boundary
    // leaks energy across the entire spectrum of even a steady sine. Use only
    // complete Hann windows here. The short transient pass covers endpoints.
    let span = n.min(a.0.len());
    if span < n {
        let start = n / 2 - span / 2;
        for (i, w) in grid.window[start..start + span].iter_mut().enumerate() {
            *w = (PI * (i as f64 + 0.5) / span as f64).sin().powi(2);
        }
    }
    let last_start = a.0.len() - span;
    let intervals = last_start.div_ceil(n / 2);
    let windows = intervals + 1;
    let support_power = 10f64.powf(SUPPORT / 10.);
    let mut norm = 0.;
    for i in 0..windows {
        let center = span / 2 + (i * last_start + intervals / 2) / intervals.max(1);
        let gain = grid.run(&mut x, a, None, center);
        grid.run(&mut y, b, None, center);
        let weight = gain * gain;
        norm += weight;
        for (k, (p, support)) in powers.iter_mut().zip(&mut supported).enumerate() {
            let (j, sided) = pair(k, n);
            let before = (x[k].norm_sqr() + x[j].norm_sqr()) * sided;
            p[0] += before;
            p[1] += (y[k].norm_sqr() + y[j].norm_sqr()) * sided;
            p[2] += ((y[k] - x[k]).norm_sqr() + (y[j] - x[j]).norm_sqr()) * sided;
            *support += usize::from(before >= weight * support_power);
        }
    }
    let step = rate as f64 / n as f64;
    let mut map = DifferenceMap {
        summary: Value::Null,
        hz: Vec::with_capacity(bins),
        a_dbfs: Vec::with_capacity(bins),
        b_dbfs: Vec::with_capacity(bins),
        residual_dbfs: Vec::with_capacity(bins),
        delta_db: Vec::with_capacity(bins),
        width: WIDTH,
        height: HEIGHT,
        cells: Vec::new(),
    };
    let mut strongest = FLOOR;
    for (k, p) in powers.iter().enumerate() {
        let [before, after, residual] = p.map(|v| level(v / norm));
        map.hz.push(k as f64 * step);
        map.a_dbfs.push(before);
        map.b_dbfs.push(after);
        map.residual_dbfs.push(residual);
        map.delta_db
            .push((before >= INPUT_GATE).then_some(after - before));
        strongest = strongest.max(before);
    }
    let gate = SUPPORT.max(strongest - 60.);
    let (gain, loss) = selectors(&map, &powers, &supported, gate);
    map.summary = json!({
        "fft_size":n,"window_frames":span,"bin_hz":step,"windows":windows,
        "floor_dbfs":FLOOR,"input_gate_dbfs":INPUT_GATE,"support_gate_dbfs":gate,
        "window_gate_dbfs":SUPPORT,"gain":gain,"loss":loss
    });
    map
}

// Pick a local maximum of the amplitude change. Otherwise the biggest dB
// ratio of a narrow cut can land on an almost-empty sidelobe.
fn selectors(
    map: &DifferenceMap,
    powers: &[[f64; 3]],
    counts: &[usize],
    gate: f64,
) -> (Value, Value) {
    // Rank local maxima by energy. DC and Nyquist have no negative
    // frequency partner, so RMS equals peak there. This keeps an endpoint
    // tone from being misidentified as its first Hann sidelobe.
    let amplitude = |k: usize| {
        let weight = if k == 0 || k + 1 == powers.len() {
            std::f64::consts::SQRT_2
        } else {
            1.
        };
        weight * (powers[k][0].sqrt() - powers[k][1].sqrt()).abs()
    };
    let mut peaks: [Option<(usize, f64)>; 2] = [None, None];
    for (k, d) in map.delta_db.iter().enumerate() {
        let Some(d) = *d else {
            continue;
        };
        if d.abs() < 0.1 || map.a_dbfs[k] < gate {
            continue;
        }
        let score = amplitude(k);
        if k > 0 && score < amplitude(k - 1) || k + 1 < powers.len() && score < amplitude(k + 1) {
            continue;
        }
        let best = &mut peaks[usize::from(d < 0.)];
        if best.is_none_or(|(idx, db)| {
            d.abs() > db + 0.01 || (d.abs() - db).abs() <= 0.01 && score > amplitude(idx)
        }) {
            *best = Some((k, d.abs()));
        }
    }
    let row = |peak: Option<(usize, f64)>| {
        let Some((k, _)) = peak else {
            return Value::Null;
        };
        let mut row = map.bin(k);
        row["support_windows"] = json!(counts[k]);
        row
    };
    (row(peaks[0]), row(peaks[1]))
}

// Return the exact sample of a solitary impulse. For sustained audio
// report the analysis center, since no individual sample represents a tone.
fn peak_frame(a: Stereo<'_>, b: Stereo<'_>, center: usize, size: usize) -> usize {
    let first = center.saturating_sub(size / 2);
    let end = (center + size / 2).min(a.0.len());
    let mut energy = 0.;
    let mut maximum = 0.;
    let mut pos = center;
    for i in first..end {
        let l = f64::from(b.0[i]) - f64::from(a.0[i]);
        let r = f64::from(b.1[i]) - f64::from(a.1[i]);
        let p = l * l + r * r;
        energy += p;
        if p > maximum {
            maximum = p;
            pos = i;
        }
    }
    if maximum * 2. > energy { pos } else { center }
}

fn heat(a: Stereo<'_>, b: Stereo<'_>, rate: u32, mut grid: Grid, map: &mut DifferenceMap) {
    let n = grid.size;
    let hop = n / 8;
    map.summary["time_fft_size"] = json!(n);
    map.summary["hop_frames"] = json!(hop);
    map.summary["peak"] = Value::Null;
    if a == b {
        map.cells = vec![FLOOR as f32; WIDTH * HEIGHT];
        return;
    }
    let nyq = rate as f64 * 0.5;
    let step = rate as f64 / n as f64;
    let pos = |k: f64| {
        ((HEIGHT - 1) as f64 * (k.max(0.) * step / 50.).ln_1p() / (nyq / 50.).ln_1p() + 0.5)
            as usize
    };
    let ranges = (0..=n / 2)
        .map(|k| {
            let lo = pos(k as f64 - 0.5).min(HEIGHT - 1);
            let hi = pos(k as f64 + 0.5).clamp(pos(k as f64) + 1, HEIGHT);
            lo..hi
        })
        .collect::<Vec<_>>();
    let mut x = vec![Complex64::default(); n];
    let mut power = vec![0.; WIDTH * HEIGHT];
    let last = a.0.len() - 1;
    let mut peak = 0.;
    let mut peak_energy = 0.;
    let mut peak_center = 0;
    let mut peak_hz = None;
    let norm = 1. / (n as f64 / 2.).powi(2);
    for center in (0..last).step_by(hop).chain(std::iter::once(last)) {
        let left = center.saturating_sub(1) / hop * hop;
        let right = (center + hop).min(last);
        let mut col = [0f64; HEIGHT];
        grid.run(&mut x, a, Some(b), center);
        let mut sum = 0.;
        let mut max = 0.;
        let mut index = 0;
        for (k, rows) in ranges.iter().enumerate() {
            let (j, sided) = pair(k, n);
            let value = (x[k].norm_sqr() + x[j].norm_sqr()) * sided;
            // Compare bin energy but display the calibrated peak level.
            let energy = if j == k { 2. * value } else { value };
            sum += energy;
            if energy > max {
                max = energy;
                index = k;
            }
            for v in &mut col[rows.clone()] {
                *v = v.max(value);
            }
        }
        if max > peak_energy {
            peak_energy = max;
            peak = if index == 0 || index == n / 2 {
                0.5 * max
            } else {
                max
            };
            peak_center = center;
            // Broadband clicks have no single meaningful frequency. A tonal
            // peak needs 3% of the bin power and 16x the average bin power.
            let tone = max > 0.03 * sum && max * ranges.len() as f64 > 16. * sum;
            peak_hz = tone.then(|| {
                // Three-bin Hann main-lobe estimate on complete windows.
                let delta = if index > 1
                    && index + 1 < n / 2
                    && center >= n / 2
                    && center + n / 2 <= last + 1
                {
                    let magnitude = |k: usize| (x[k].norm_sqr() + x[n - k].norm_sqr()).sqrt();
                    let (l, r) = (magnitude(index - 1), magnitude(index + 1));
                    (2. * (r - l) / (l + 2. * max.sqrt() + r)).clamp(-0.5, 0.5)
                } else {
                    0.
                };
                step * (index as f64 + delta)
            });
        }
        let boundary = |i: usize, j: usize| {
            ((i + j) as f64 * 0.5 * (WIDTH - 1) as f64 / last.max(1) as f64 + 0.5) as usize
        };
        let lo = boundary(left, center).min(WIDTH - 1);
        let hi = if center == last {
            WIDTH
        } else {
            boundary(center, right).max(boundary(center, center) + 1)
        };
        for (row, &v) in power.as_chunks_mut::<WIDTH>().0.iter_mut().zip(&col) {
            for p in &mut row[lo..hi] {
                *p = f64::max(*p, v);
            }
        }
    }
    map.cells = power.into_iter().map(|v| level(v * norm) as f32).collect();
    if level(peak * norm) > FLOOR {
        let frame = peak_frame(a, b, peak_center, n);
        map.summary["peak"] = json!({"frame":frame,"at_s":frame as f64/rate as f64,
            "window_center_frame":peak_center, "hz":peak_hz, "dbfs":level(peak*norm)});
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{f64::consts::TAU, hint::black_box, time::Instant};

    const RATE: u32 = 48000;
    fn tone(hz: f64, level: f64, frames: usize) -> Vec<f32> {
        (0..frames)
            .map(|i| (level * (TAU * hz * i as f64 / RATE as f64).sin()) as f32)
            .collect()
    }

    #[test]
    #[ignore = "release benchmark for a 10 s stereo pair"]
    fn benchmark() {
        let frames = RATE as usize * 10;
        let mut seed = 42u32;
        let mut signal = || {
            (0..frames)
                .map(|_| {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    seed as i32 as f32 / 2147483648.
                })
                .collect::<Vec<_>>()
        };
        let (l, r) = (signal(), signal());
        let distort = |s: &[f32]| s.iter().map(|x| (2. * x).tanh() * 0.5).collect::<Vec<_>>();
        let (u, v) = (distort(&l), distort(&r));
        let mut times = Vec::new();
        for _ in 0..9 {
            let t = Instant::now();
            let m = difference_map((&l, &r), (&u, &v), RATE).unwrap();
            times.push(t.elapsed().as_secs_f64() * 1e3);
            black_box(m);
        }
        times.sort_unstable_by(f64::total_cmp);
        eprintln!(
            "10s 48kHz map, ms including FFT setup, median {:.3}: {:?}",
            times[times.len() / 2],
            times
        );
    }

    #[test]
    fn steady_sine_has_no_artificial_broadband_skirt() {
        for frames in [4095, 8193, 32768, 48000, 89919] {
            let src = tone(16000., 0.5, frames);
            let x = difference_map((&src, &src), (&src, &src), RATE).unwrap();
            let k = (9000. / x.hz[1]).round() as usize;
            assert!(x.a_dbfs[k] < -140., "{frames} frames {} dB", x.a_dbfs[k]);
            assert!(x.delta_db[k].is_none());
            assert_eq!(x.summary["window_frames"], frames.min(32768));
        }
    }

    #[test]
    fn narrow_removal() {
        let retained = tone(1000., 0.5, 48000 * 2);
        let removed = tone(16000., 0.2, 48000 * 2);
        let mixed = retained
            .iter()
            .zip(&removed)
            .map(|(&x, &y)| x + y)
            .collect::<Vec<_>>();
        let m = difference_map((&mixed, &mixed), (&retained, &retained), RATE).unwrap();
        let loss = &m.summary["loss"];
        assert!((loss["hz"].as_f64().unwrap() - 16000.).abs() < 1.);
        assert!(loss["delta_db"].as_f64().unwrap() < -70.);
        assert!(m.summary["gain"].is_null());
    }

    fn near(v: f64, expected: f64, eps: f64) {
        assert!((v - expected).abs() < eps, "{v} vs {expected} ± {eps}");
    }

    #[test]
    fn rejects_malformed_audio() {
        let a = &[0.1f32, 0.2, 0.3][..];
        for bad in [
            &[][..],
            &a[..1],
            &[0., 1., f32::NAN],
            &[0., 1., f32::INFINITY],
        ] {
            assert!(difference_map((a, a), (a, bad), RATE).is_err());
            assert!(difference_map((bad, bad), (a, a), RATE).is_err());
        }
        assert!(difference_map((a, a), (a, a), 0).is_err());
    }

    #[test]
    fn silence_unity_and_low_support() {
        let zero = vec![0f32; 10001];
        let m = difference_map((&zero, &zero), (&zero, &zero), RATE).unwrap();
        assert_eq!((m.width, m.height, m.cells.len()), (1050, 350, 367500));
        assert!(m.cells.iter().all(|x| *x == -160.));
        assert!(m.delta_db.iter().all(Option::is_none));
        assert_eq!(m.hz[0], 0.);
        assert_eq!(*m.hz.last().unwrap(), 24000.);
        for key in ["peak", "gain", "loss"] {
            assert!(m.summary[key].is_null());
        }
        let tone = tone(1234., 0.6, zero.len());
        let m = difference_map((&tone, &zero), (&tone, &zero), RATE).unwrap();
        assert!(m.delta_db.iter().flatten().all(|d| *d == 0.));
        assert!(m.residual_dbfs.iter().all(|d| *d == FLOOR));
        assert!(m.summary["peak"].is_null());
        let tiny = vec![1e-9f32; zero.len()];
        let m = difference_map((&tiny, &tiny), (&tone, &tone), RATE).unwrap();
        assert!(m.delta_db.iter().all(Option::is_none));
        assert!(m.summary["gain"].is_null());
        near(m.summary["peak"]["hz"].as_f64().unwrap(), 1234., 0.02);
    }

    #[test]
    fn fixed_gain_stereo_polarity_and_dc() {
        let x = tone(3000., 0.5, 32768);
        let minus = x.iter().map(|v| -v).collect::<Vec<_>>();
        let double = x.iter().map(|v| v * 2.).collect::<Vec<_>>();
        let zero = vec![0f32; x.len()];
        let center = 2048;
        let m = difference_map((&x, &minus), (&minus, &x), RATE).unwrap();
        near(m.a_dbfs[center], -6.0206, 0.001);
        near(m.residual_dbfs[center], 0., 0.001);
        near(m.delta_db[center].unwrap(), 0., 1e-9);
        assert!(m.summary["loss"].is_null() && m.summary["gain"].is_null());
        near(m.summary["peak"]["dbfs"].as_f64().unwrap(), 0., 1e-5);
        let m = difference_map((&x, &zero), (&double, &zero), RATE).unwrap();
        near(m.a_dbfs[center], -9.0309, 0.001);
        near(m.summary["gain"]["hz"].as_f64().unwrap(), 3000., 0.001);
        near(
            m.summary["gain"]["delta_db"].as_f64().unwrap(),
            6.0206,
            1e-5,
        );
        assert_eq!(m.summary["gain"]["support_windows"], m.summary["windows"]);
        assert!(m.summary["loss"].is_null());
        let m = difference_map((&double, &zero), (&x, &zero), RATE).unwrap();
        near(
            m.summary["loss"]["delta_db"].as_f64().unwrap(),
            -6.0206,
            1e-5,
        );
        assert!(m.summary["gain"].is_null());
        let dc = vec![0.5f32; 2048];
        let nyq = (0..2048)
            .map(|i| if i % 2 == 0 { 1. } else { -1. })
            .collect::<Vec<_>>();
        let m = difference_map((&dc, &dc), (&nyq, &nyq), RATE).unwrap();
        near(m.a_dbfs[0], -6.0206, 1e-5);
        near(*m.b_dbfs.last().unwrap(), 0., 1e-8);
    }

    #[test]
    fn transient_endpoints_and_single_frame_cover_all_rows() {
        for (n, j) in [
            (1, 0),
            (36, 35),
            (8193, 0),
            (8193, 4192),
            (8193, 8192),
            (301111, 191999),
        ] {
            let z = vec![0f32; n];
            let mut impulse = z.clone();
            impulse[j] = 0.8;
            let m = difference_map((&z, &z), (&z, &impulse), RATE).unwrap();
            assert_eq!(m.summary["peak"]["frame"], j, "{}", m.summary);
            near(
                m.summary["peak"]["at_s"].as_f64().unwrap(),
                j as f64 / RATE as f64,
                1e-9,
            );
            assert!(m.summary["peak"]["hz"].is_null());
            let col = (j as f64 * (WIDTH - 1) as f64 / (n - 1).max(1) as f64).round() as usize;
            assert!(
                m.cells
                    .as_chunks::<WIDTH>()
                    .0
                    .iter()
                    .all(|row| row[col] > -100.),
                "n={n} j={j}"
            );
            // Endpoints of a long Hann window are effectively nulled. The
            // time map above must still report them, including the last frame.
            if n == 8193 && (j == 0 || j == n - 1) {
                assert!(m.residual_dbfs.iter().all(|x| *x == FLOOR));
            } else {
                assert!(m.residual_dbfs.iter().all(|x| *x > FLOOR));
            }
            let peak = m.cells.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            near(
                m.summary["peak"]["dbfs"].as_f64().unwrap(),
                peak as f64,
                1e-5,
            );
        }
    }

    #[test]
    fn all_pixels_receive_data_and_extremes_remain_finite() {
        for rate in [8000, 44100, 48000, 192000, 384000] {
            let mut rng = 742u32;
            let noise = (0..5621)
                .map(|_| {
                    rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
                    rng as i32 as f32 / 2147483648.
                })
                .collect::<Vec<_>>();
            let z = vec![0f32; noise.len()];
            let m = difference_map((&z, &z), (&noise, &noise), rate).unwrap();
            assert!(m.cells.iter().all(|x| x.is_finite() && *x > FLOOR as f32));
            assert!(m.summary["peak"]["hz"].is_null());
            assert_eq!(*m.hz.last().unwrap(), rate as f64 * 0.5);
        }
        let huge = [f32::MAX; 128];
        let tiny = [f32::MIN; 128];
        let m = difference_map((&huge, &tiny), (&tiny, &huge), RATE).unwrap();
        assert!(m.cells.iter().all(|x| x.is_finite()));
        assert!(
            m.a_dbfs
                .iter()
                .chain(&m.b_dbfs)
                .chain(&m.residual_dbfs)
                .all(|x| x.is_finite())
        );
    }

    #[test]
    fn close_tones_and_endpoint_tones_are_distinguished() {
        let sr = RATE as usize;
        for freq in [1010., 16003.] {
            let keep = tone(freq - 10., 0.3, 2 * sr);
            let target = tone(freq, 0.2, 2 * sr);
            let mixed = keep
                .iter()
                .zip(&target)
                .map(|(x, y)| x + y)
                .collect::<Vec<_>>();
            let m = difference_map((&mixed, &mixed), (&keep, &keep), RATE).unwrap();
            assert!(
                (m.summary["loss"]["hz"].as_f64().unwrap() - freq).abs() < 1.,
                "{}",
                m.summary
            );
            assert!(
                m.summary["loss"]["delta_db"].as_f64().unwrap() < -10.,
                "{}",
                m.summary
            );
        }
        let silence = vec![0f32; sr];
        for f in [0., 24000.] {
            let probe = (0..sr)
                .map(|i| (TAU * f * i as f64 / RATE as f64).cos() as f32)
                .collect::<Vec<_>>();
            let m = difference_map((&probe, &probe), (&silence, &silence), RATE).unwrap();
            assert_eq!(m.summary["peak"]["hz"], f, "{}", m.summary);
            assert_eq!(m.summary["loss"]["hz"], f, "{}", m.summary);
        }
    }
}
