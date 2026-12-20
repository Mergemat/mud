//! Offline display analysis. Fixed grids preserve the exact requested cells.
//! Automatic displays use long windows for bass and short ones for attacks.
mod edges;
use super::*;
use heatmap::WIDTH;
use rustfft::{FftPlanner, num_complex::Complex64};
use std::f64::consts::TAU;

pub fn spectrogram(
    v: &Value,
    dest: &Path,
    signal: &[f32],
    right: Option<&[f32]>,
    multiscale: bool,
) -> Result<Value> {
    let rate = num(&v["sample_rate"]);
    let mut fig = Figure::new("Spectrogram", 680);
    let map = Heatmap::new(28., 540, rate / 2.);
    let mut measured = [true; WIDTH];
    let power = if multiscale {
        adaptive(&map, signal.len(), |i| {
            let l = signal[i] as f64;
            (l, right.map_or(l, |r| r[i] as f64))
        })
    } else {
        fixed(&map, v, signal.len(), &mut measured)
    };
    map.draw(&mut fig, signal.len() as f64 / rate, &power)?;
    if measured.contains(&false) {
        fig.0.push_str(r##"<defs><pattern id="gap" patternUnits="userSpaceOnUse" width="6" height="6"><rect width="6" height="6" fill="#312c36"/><path d="M0 6L6 0" stroke="#856657" stroke-width="1"/></pattern></defs>"##);
        let mut x = 0;
        while x < WIDTH {
            if measured[x] {
                x += 1;
                continue;
            }
            let start = x;
            while x < WIDTH && !measured[x] {
                x += 1
            }
            let _ = write!(
                fig.0,
                r#"<rect x="{}" y="{}" width="{}" height="{}" fill="url(#gap)"/>"#,
                L + start as f64 / 2.,
                map.top,
                (x - start) as f64 / 2.,
                map.rows
            );
        }
    }
    let edge = edges::draw(&mut fig, rate, signal, right);
    fig.export(dest, heatmap::encode)?;
    Ok(edge)
}

// Use the same centers as --at and preserve sparse hops and uncovered tails.
// Pool every cell by maximum, including bins narrower than one output pixel.
fn fixed(map: &Heatmap, v: &Value, len: usize, measured: &mut [bool]) -> Vec<f64> {
    let rows = array(&v["dbfs"]);
    let bins = num(&v["bins"]) as usize;
    let h = map.rows * 2;
    let mut power = vec![0.; WIDTH * h];
    let project =
        |b: f64| (h as f64 * map.freq(map.nyq * b.max(0.) / (bins - 1) as f64)).round() as usize;
    let ranges = (0..bins)
        .map(|i| {
            let lo = project(i as f64 - 0.5).min(h - 1);
            let hi = project(i as f64 + 0.5).clamp(lo + 1, h);
            h - hi..h - lo
        })
        .collect::<Vec<_>>();
    let width = num(&v["window_frames"]);
    let hop = num(&v["hop"]);
    let leading = num(&v["leading_frames"]);
    let end = len - num(&v["unused_tail_frames"]) as usize;
    let x = |f: f64| (f * WIDTH as f64 / len as f64).round() as usize;
    measured.fill(false);
    for (i, row) in rows.iter().enumerate() {
        let start = i as f64 * hop - leading;
        let pad = (width - hop).max(0.) * 0.5;
        let left = if i == 0 {
            0
        } else {
            x(start + pad).min(WIDTH - 1)
        };
        let right = if i + 1 == rows.len() {
            x(end as f64)
        } else {
            x(start + width - pad)
        };
        let right = right.clamp(left + 1, WIDTH);
        measured[left..right].fill(true);
        for (range, cell) in ranges.iter().zip(array(row)) {
            let Some(db) = cell.as_f64() else { continue };
            let value = 10f64.powf(db / 10.);
            for y in range.clone() {
                for p in &mut power[y * WIDTH + left..y * WIDTH + right] {
                    *p = f64::max(*p, value)
                }
            }
        }
    }
    power
}

struct Row {
    y: usize,
    weight: f64,
}

/// At 48 kHz the bank spans 512 to 16384 samples. Pick adjacent transforms
/// in log frequency, then crossfade *power* to avoid octave seams. Each
/// transform processes both channels in one complex FFT. Storage is bounded
/// by the image and one transform, independent of the audio duration.
pub(super) fn adaptive(
    map: &Heatmap,
    len: usize,
    sample: impl Fn(usize) -> (f64, f64),
) -> Vec<f64> {
    let rate = map.nyq * 2.;
    let min = (rate as usize / 100).next_power_of_two().clamp(128, 4096);
    let max = (min * 32).min(65536).min(len.next_power_of_two().max(16));
    let min = min.min(max);
    let h = map.rows * 2;
    let mut out = vec![0.; h * WIDTH];
    let mut planner = FftPlanner::new();
    for n in std::iter::successors(Some(min), |n| (n < &max).then_some(n * 2)) {
        let rows = (0..h)
            .filter_map(|y| {
                let hz = map.hz(1. - (y as f64 + 0.5) / h as f64);
                let target = (rate * 78. / hz).clamp(min as f64, max as f64);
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
        let fft = planner.plan_fft_forward(n);
        let mut buffer = vec![Complex64::default(); n];
        let mut scratch = vec![Complex64::default(); fft.get_inplace_scratch_len()];
        // Blackman-Harris suppresses sidelobes from loud partials.
        let window = (0..n)
            .map(|j| {
                let a = TAU * (j as f64 + 0.5) / n as f64;
                0.35875 - 0.48829 * a.cos() + 0.14128 * (2. * a).cos() - 0.01168 * (3. * a).cos()
            })
            .collect::<Vec<_>>();
        // Window derivative divided by 2π/N. Its complex cross spectrum
        // gives the instantaneous frequency offset in FFT bins.
        let derivative = (0..n)
            .map(|j| {
                let a = TAU * (j as f64 + 0.5) / n as f64;
                0.48829 * a.sin() - 2. * 0.14128 * (2. * a).sin() + 3. * 0.01168 * (3. * a).sin()
            })
            .collect::<Vec<_>>();
        let mut diff = buffer.clone();
        let norm = 1. / (n as f64 * window.iter().map(|w| w * w).sum::<f64>());
        let mut column = vec![0.; h];
        let bins_per_hz = n as f64 / rate;
        let top = rows[0].y;
        let bottom = rows.last().unwrap().y + 1;
        let edge = |y| map.hz(1. - y as f64 / h as f64) * bins_per_hz;
        let low = (edge(bottom) as usize).saturating_sub(5);
        let high = (edge(top).ceil() as usize + 5).min(n / 2);
        let mut previous = vec![0.; rows.len()];
        let mut band = vec![0f64; rows.len() * WIDTH];
        let mut last_x = 0;
        // At least 75% overlap even on long captures. Oversample short
        // transients, and keep maxima when frames land on the same pixel.
        let hop = (len / WIDTH).clamp(n / 10, n / 4).max(1);
        let last = len - 1;
        for center in (0..last).step_by(hop).chain(std::iter::once(last)) {
            let first = center.saturating_sub(n / 2);
            let offset = (n / 2).saturating_sub(center);
            let end = (center + n / 2).min(len);
            buffer.fill(Complex64::default());
            diff.fill(Complex64::default());
            for (j, i) in (first..end).enumerate() {
                let (l, r) = sample(i);
                buffer[offset + j] = Complex64::new(l, r) * window[offset + j];
                diff[offset + j] = Complex64::new(l, r) * derivative[offset + j];
            }
            fft.process_with_scratch(&mut buffer, &mut scratch);
            fft.process_with_scratch(&mut diff, &mut scratch);
            column.fill(0.);
            for k in low..=high {
                let mirror = (n - k) % n;
                let power = buffer[k].norm_sqr() + buffer[mirror].norm_sqr();
                if power == 0. {
                    continue;
                }
                // The negative-frequency partner rotates in reverse. Packing
                // L+iR cancels cross terms even for opposite polarity audio.
                let cross = |j: usize| (buffer[j].conj() * diff[j]).im;
                let shift = (cross(mirror) - cross(k)) / power;
                // Near a null the phase derivative is ill-conditioned.
                // Keep that energy local rather than drawing distant specks.
                let bin = k as f64 + if shift.abs() < 4. { 0.9 * shift } else { 0. };
                let pos = (1. - map.freq((bin / bins_per_hz).clamp(0., map.nyq))) * h as f64 - 0.5;
                let pos = pos.clamp(0., (h - 1) as f64);
                let y = pos as usize;
                let p = power * norm * if k == mirror { 0.25 } else { 1. };
                column[y] += p * (1. - pos.fract());
                if y + 1 < h {
                    column[y + 1] += p * pos.fract();
                }
            }
            let x = (center as f64 * (WIDTH - 1) as f64 / last.max(1) as f64).round() as usize;
            for ((row, old), line) in rows
                .iter()
                .zip(&mut previous)
                .zip(band.as_chunks_mut::<WIDTH>().0)
            {
                // Filter the reassigned points over one pixel to limit aliasing.
                let p = 0.68 * column[row.y]
                    + 0.16 * (column[row.y.saturating_sub(1)] + column[(row.y + 1).min(h - 1)]);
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
