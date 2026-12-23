//! Continuous multiresolution spectrogram for display. The numeric grid is separate.
use super::{Heatmap, WIDTH, projection::Probe};
use rustfft::{FftPlanner, num_complex::Complex64};

fn limits(rate: usize) -> (usize, usize) {
    let min = (rate / 100).next_power_of_two().clamp(128, 4096);
    (min, (min * 32).min(65536))
}

/// A time selection moves the viewport. It must not introduce a step to
/// silence at each end of an otherwise continuous waveform. Read at most
/// half the longest window on either side, only for the display transform.
pub(super) fn selected(
    map: &Heatmap,
    file: &std::path::Path,
    window: crate::audio::Window,
    expected_rate: u32,
    channel: &str,
    signal: &[f32],
    right: Option<&[f32]>,
) -> anyhow::Result<Vec<f64>> {
    use crate::audio::{Audio, Input};
    use anyhow::ensure;
    let mut input = Input::open(file)?;
    let range = input.range(Some(window))?;
    let rate = input.rate();
    ensure!(
        range.len() == signal.len() && rate == expected_rate,
        "audio changed during analysis"
    );
    let base = (map.nyq * 2.) as usize;
    let radius = (limits(base).1 * rate as usize).div_ceil(2 * base);
    let total = input.frames();
    let mut read = |slice: std::ops::Range<usize>| -> anyhow::Result<_> {
        let mut block = Audio {
            left: vec![],
            right: vec![],
            rate,
        };
        if !slice.is_empty() {
            input.read(slice, &mut block)?;
        }
        Ok(block)
    };
    let before = read(range.start.saturating_sub(radius)..range.start)?;
    let after = read(range.end..(range.end + radius).min(total))?;
    let (a, ar) = super::view::channels(&before, channel)?;
    let (b, br) = super::view::channels(&after, channel)?;
    let end = a.len() + signal.len();
    Ok(project(map, rate, a.len()..end, end + b.len(), |i| {
        let (left, other, j) = if i < a.len() {
            (a, ar, i)
        } else if i < end {
            (signal, right, i - a.len())
        } else {
            (b, br, i - end)
        };
        (left[j] as f64, other.unwrap_or(left)[j] as f64)
    }))
}

struct Row {
    y: usize,
    weight: f64,
}

/// At 48 kHz the bank spans 512 to 16384 samples. Pick adjacent transforms
/// in log frequency, then crossfade *power* to avoid octave seams. Each
/// transform processes both channels in one complex FFT. Storage is bounded
/// by the image and one transform, independent of the audio duration.
pub(in crate::plots) fn adaptive(
    map: &Heatmap,
    rate: u32,
    len: usize,
    sample: impl Fn(usize) -> (f64, f64),
) -> Vec<f64> {
    project(map, rate, 0..len, len, sample)
}

fn project(
    map: &Heatmap,
    source_rate: u32,
    span: std::ops::Range<usize>,
    available: usize,
    sample: impl Fn(usize) -> (f64, f64),
) -> Vec<f64> {
    // Work on the slower sample clock. Both recordings get the same
    // window lengths and hops in seconds, directly on their native samples.
    let rate = map.nyq * 2.;
    let ratio = source_rate as f64 / rate;
    let len = ((span.len() as f64 / ratio).round() as usize).max(1);
    let available_ticks = (available as f64 / ratio).round() as usize;
    let (min, longest) = limits(rate as usize);
    let max = longest.min(available_ticks.next_power_of_two().max(16));
    let min = min.min(max);
    let h = map.rows * 2;
    let mut out = vec![0.; h * WIDTH];
    let mut planner = FftPlanner::new();
    for n in std::iter::successors(Some(min), |n| (n < &max).then_some(n * 2)) {
        let rows = (0..h)
            .filter_map(|y| {
                let hz = map.hz(1. - (y as f64 + 0.5) / h as f64);
                let target = (rate * (65. / hz + 0.006)).clamp(min as f64, max as f64);
                let weight = 1. - (target / n as f64).log2().abs();
                if weight <= 0. {
                    return None;
                }
                Some(Row {
                    y,
                    weight: weight * weight * (3. - 2. * weight),
                })
            })
            .collect::<Vec<_>>();
        if rows.is_empty() {
            continue;
        }
        let hop = (len / WIDTH).clamp(n / 20, n / 6).max(1);
        // Round to an even window at the actual rate. Pad to at least
        // twice its length for smooth sampling between adjacent bins.
        let seconds = n as f64 / rate;
        let width = n as f64 * ratio;
        let n = 2 * (width * 0.5).round() as usize;
        let size = n.next_power_of_two() * 2;
        let pad = (size - n) / 2;
        let fft = planner.plan_fft_forward(size);
        let mut buffer = vec![Complex64::default(); size];
        let mut scratch = vec![Complex64::default(); fft.get_inplace_scratch_len()];
        // Blackman-Harris suppresses sidelobes from loud partials.
        let window = (0..n)
            .map(|j| mud::lab::blackman_harris(0.5 + (j as f64 + 0.5 - n as f64 / 2.) / width))
            .collect::<Vec<_>>();
        // Coherent gain gives a bin-centred sine the same peak level
        // across windows, independent of the selected display range.
        let norm = window.iter().sum::<f64>().recip().powi(2);
        let bins_per_hz = size as f64 / source_rate as f64;
        let hz_at = |y: f64| map.hz(1. - y / h as f64);
        let mut probes = Vec::new();
        let projection = rows
            .iter()
            .map(|row| {
                let y = row.y as f64;
                let (lo, hi) = (hz_at(y + 1.), hz_at(y));
                let count = ((hi - lo) * seconds).ceil().max(1.) as usize;
                let start = probes.len();
                for i in 0..count {
                    let hz = hz_at(y + (i as f64 + 0.5) / count as f64);
                    probes.push(Probe::new(hz * bins_per_hz, size));
                }
                start..probes.len()
            })
            .collect::<Vec<_>>();
        let mut previous = vec![0.; rows.len()];
        let mut band = vec![0f64; rows.len() * WIDTH];
        let mut last_x = 0;
        let last = len - 1;
        for time in (0..last).step_by(hop).chain(std::iter::once(last)) {
            let center = span.start + ((time as f64 * ratio).round() as usize).min(span.len() - 1);
            let first = center.saturating_sub(n / 2);
            let offset = (n / 2).saturating_sub(center);
            let end = (center + n / 2).min(available);
            buffer.fill(Complex64::default());
            for (j, i) in (first..end).enumerate() {
                let (l, r) = sample(i);
                buffer[pad + offset + j] = Complex64::new(l, r) * window[offset + j];
            }
            fft.process_with_scratch(&mut buffer, &mut scratch);
            let x = (time as f64 * (WIDTH - 1) as f64 / last.max(1) as f64).round() as usize;
            for ((range, old), line) in projection
                .iter()
                .zip(&mut previous)
                .zip(band.as_chunks_mut::<WIDTH>().0)
            {
                let p = probes[range.clone()]
                    .iter()
                    .map(|probe| probe.power(&buffer))
                    .fold(0., f64::max)
                    * norm;
                if last == 0 {
                    line.fill(p);
                    continue;
                }
                for (col, dst) in line.iter_mut().enumerate().take(x).skip(last_x + 1) {
                    let t = (col - last_x) as f64 / (x - last_x) as f64;
                    *dst = *old * (1. - t) + p * t;
                }
                line[x] = line[x].max(p);
                *old = p;
            }
            last_x = x;
        }
        for (r, line) in rows.iter().zip(band.as_chunks::<WIDTH>().0) {
            for (dst, &val) in out[r.y * WIDTH..][..WIDTH].iter_mut().zip(line) {
                *dst += r.weight * val;
            }
        }
    }
    out
}
