//! FFT-derived measurements. The analysis windows are for measuring tone levels.
//! An impulse response must be transformed directly, without a window or gain correction.

use std::f64::consts::PI;
use std::sync::Arc;

use anyhow::{Result, ensure};
use rustfft::{Fft, FftPlanner, num_complex::Complex64};
use serde_json::{Value, json};

use super::{check_finite, check_rate, db};

#[path = "spectral_reports.rs"]
mod reports;
#[path = "stereo.rs"]
mod stereo;
pub use stereo::STEREO_FIELDS;
#[path = "spectral_response.rs"]
mod transfer;

const MAX_FFT: usize = 262_144;
const MAX_CELLS: usize = 2_000_000;

fn validate(samples: &[f32], rate: u32, size: usize) -> Result<()> {
    validate_grid(samples.len(), rate, size, MAX_FFT)?;
    check_finite(samples)
}
fn validate_grid(len: usize, rate: u32, size: usize, limit: usize) -> Result<()> {
    check_rate(rate)?;
    ensure!(len > 0, "empty audio");
    ensure!(
        (16..=limit).contains(&size) && size.is_power_of_two(),
        "fft_size must be a power of two in 16..={limit}"
    );
    Ok(())
}

/// Reuse scratch and bins across windows. Pack stereo into a complex FFT for
/// centroid analysis so opposite-polarity signals contribute rather than cancel.
struct Transform {
    fft: Arc<dyn Fft<f64>>,
    bins: Vec<Complex64>,
    scratch: Vec<Complex64>,
}

impl Transform {
    fn new(size: usize) -> Self {
        let fft = FftPlanner::<f64>::new().plan_fft_forward(size);
        let scratch = vec![Complex64::default(); fft.get_inplace_scratch_len()];
        Self {
            fft,
            bins: vec![Complex64::default(); size],
            scratch,
        }
    }

    fn run(&mut self) {
        self.fft
            .process_with_scratch(&mut self.bins, &mut self.scratch);
    }

    fn stereo(&mut self, left: &[f32], right: &[f32], window: &[f64], start: usize) {
        for (i, &w) in window.iter().enumerate() {
            self.bins[i] = Complex64::new(
                f64::from(left[start + i]) * w,
                f64::from(right[start + i]) * w,
            );
        }
        self.bins[window.len()..].fill(Complex64::default());
        self.run();
    }

    fn mono(&mut self, frame: &[f32], window: &[f64]) {
        for ((z, &x), &w) in self.bins.iter_mut().zip(frame).zip(window) {
            *z = Complex64::new(f64::from(x) * w, 0.);
        }
        self.bins[frame.len()..].fill(Complex64::default());
        self.run();
    }
}

/// Half-sample centered Hann, so even an isolated edge impulse has nonzero energy.
fn hann(n: usize) -> Vec<f64> {
    if n <= 2 {
        return vec![1.; n];
    }
    (0..n)
        .map(|i| (PI * (i as f64 + 0.5) / n as f64).sin().powi(2))
        .collect()
}

// Include a final, possibly overlapping full frame. No artificial decay from
// padding the final window with zeros. Every observation has the same duration.
fn starts(n: usize, width: usize) -> impl Iterator<Item = usize> {
    let hop = (width / 2).max(1);
    let last = n - width;
    (0..last).step_by(hop).chain(std::iter::once(last))
}

#[derive(Clone, Copy)]
pub(super) struct Summary {
    pub centroid_hz: f64,
    pub rolloff_95_hz: f64,
    pub flatness: f64,
    pub bands: [f64; 5],
}

pub(super) const EDGES: [f64; 4] = [80., 250., 2000., 6000.];
/// Additional detail for spectrum, spectrogram and comparison reports.
pub(super) const DIAGNOSTIC_EDGES_HZ: [f64; 6] = [80., 250., 500., 2000., 6000., 12000.];

// A complete cycle can be joined without introducing the artificial step
// of zero padding. Reject a join whose second difference exceeds the range
// measured inside the adjacent blocks. Exclude the endpoint samples from
// that reference, so two unrelated edge clicks cannot validate one another.
fn smooth_join(x: &[f32], reach: usize) -> bool {
    let n = x.len();
    if n < 5 {
        return false;
    }
    let bend = |a: f32, b: f32, c: f32| (f64::from(a) - 2. * f64::from(b) + f64::from(c)).abs();
    let seam = bend(x[n - 2], x[n - 1], x[0]).max(bend(x[n - 1], x[0], x[1]));
    let inside = &x[1..n - 1];
    let width = reach.min(inside.len());
    inside[..width]
        .windows(3)
        .chain(inside[inside.len() - width..].windows(3))
        .any(|w| bend(w[0], w[1], w[2]) >= seam)
}

/// Folded power for whole-clip statistics, separate from the calibrated Hann
/// tone display. Divide the clip into almost equal hops, each covered by two
/// complementary ramps. Each sample contributes its energy once, even at
/// the endpoints or when the last hop would otherwise be nearly empty.
pub(super) fn shape_power(left: &[f32], right: &[f32]) -> Vec<f64> {
    let n = left.len();
    let size = n.min(4096).next_power_of_two().max(16);
    let hops = n.div_ceil(size / 2);
    let width = n / hops;
    let extra = n % hops;
    let boundary = |i: usize| i * width + i.min(extra);
    // For a block of length h, rise²[i] + rise²[h - 1 - i] = 1.
    let ramps = [width, width + 1].map(|h| {
        (0..h)
            .map(|i| {
                let theta = PI * 0.5 * (i as f64 + 0.5) / h as f64;
                (PI * 0.5 * theta.sin().powi(2)).sin()
            })
            .collect::<Vec<_>>()
    });
    let mut fft = Transform::new(size);
    let mut power = vec![0.; size / 2 + 1];
    let mut add = |rise: std::ops::Range<usize>, fall: std::ops::Range<usize>| {
        let middle = rise.len();
        let end = middle + fall.len();
        for (slice, span) in [(0..middle, rise), (middle..end, fall)] {
            if span.is_empty() {
                continue;
            }
            let ramp = &ramps[span.len() - width];
            for (i, k) in slice.zip(span) {
                let weight = ramp[if i < middle { i } else { end - 1 - i }];
                fft.bins[i] = Complex64::new(left[k] as f64, right[k] as f64) * weight;
            }
        }
        fft.bins[end..].fill(Complex64::default());
        fft.run();
        // For z = L+iR, opposite frequencies cancel the cross term.
        power[0] += fft.bins[0].norm_sqr();
        power[size / 2] += fft.bins[size / 2].norm_sqr();
        for (i, p) in power.iter_mut().enumerate().take(size / 2).skip(1) {
            *p += fft.bins[i].norm_sqr() + fft.bins[size - i].norm_sqr();
        }
    };
    for i in 1..hops {
        add(boundary(i - 1)..boundary(i), boundary(i)..boundary(i + 1));
    }
    let first = 0..boundary(1);
    let last = boundary(hops - 1)..n;
    if hops > 1 && smooth_join(left, width) && smooth_join(right, width) {
        add(last, first);
    } else {
        add(last, 0..0);
        add(0..0, first);
    }
    power
}

pub(super) fn summary(left: &[f32], right: &[f32], rate: u32) -> Option<Summary> {
    let power = shape_power(left, right);
    let size = (power.len() - 1) * 2;
    let total = power.iter().sum::<f64>();
    if total == 0. {
        return None;
    }
    let bin_hz = f64::from(rate) / size as f64;
    let mut centroid_hz = 0.;
    let mut rolloff_95_hz = 0.;
    let mut cumulative = 0.;
    let mut log_sum = 0.;
    let mut bands = [0.; 5];
    for (i, p) in power.iter().copied().enumerate() {
        let hz = i as f64 * bin_hz;
        if cumulative < 0.95 * total {
            rolloff_95_hz = hz;
        }
        cumulative += p;
        centroid_hz += hz * p;
        log_sum += p.ln();
        bands[EDGES.partition_point(|&edge| hz >= edge)] += p;
    }
    let count = power.len() as f64;
    Some(Summary {
        centroid_hz: centroid_hz / total,
        rolloff_95_hz,
        flatness: ((log_sum / count).exp() / (total / count)).clamp(0., 1.),
        bands: bands.map(|p| p / total),
    })
}

fn amplitude(mag: f64, bin: usize, size: usize, coherent_sum: f64) -> f64 {
    let sided = if bin == 0 || bin == size / 2 { 1. } else { 2. };
    sided * mag / coherent_sum
}

/// Fit a Hann main lobe and compensate the scalloping loss at a fractional bin.
fn interpolate_hann(l: f64, m: f64, r: f64, level: f64) -> (f64, f64) {
    let delta = (2. * (r - l) / (l + 2. * m + r)).clamp(-0.5, 0.5);
    if delta.abs() <= 1e-12 {
        return (delta, level);
    }
    (
        delta,
        level * ((PI * delta) * (1. - delta * delta) / (PI * delta).sin()),
    )
}

/// Three samples on a padded grid span less than two natural bins. Fit a
/// parabola in log amplitude, then remove its bias for a Hann main lobe.
/// This matters most for slight padding, where an uncorrected fit can
/// overshoot by 0.32 dB just before switching to the full-window estimator.
fn interpolate_padded(l: f64, m: f64, r: f64, level: f64, spacing: f64) -> (f64, f64) {
    let offset = |l: f64, m: f64, r: f64| {
        let (a, b) = ((l / m).ln(), (r / m).ln());
        (0.5 * (a - b) / (a + b)).clamp(-0.5, 0.5)
    };
    // H(x) = sinc(x)/(1-x²) for the same Hann model as interpolate_hann.
    // Evaluate around the nearer removable singularity at x = 0 or x = 1.
    let hann = |x: f64| {
        let x = x.abs() * spacing;
        let (z, divisor) = if x < 0.5 {
            (x, 1. - x * x)
        } else {
            (1. - x, x * (1. + x))
        };
        let angle = PI * z;
        let sinc = if z == 0. { 1. } else { angle.sin() / angle };
        sinc / divisor
    };
    let measured = offset(l, m, r);
    let mut delta = measured;
    // Invert the fitted offset of an isolated tone with a bounded number
    // of corrections. Dense padding needs essentially no correction.
    for _ in 0..3 {
        let predicted = offset(hann(1. + delta), hann(delta), hann(1. - delta));
        let correction = measured - predicted;
        delta = (delta + correction).clamp(-0.5, 0.5);
        if correction.abs() < 1e-10 {
            break;
        }
    }
    (delta, level / hann(delta))
}

/// One-sided, coherent-gain-corrected RMS of per-window peak amplitudes.
/// The peak estimate interpolates an isolated sinusoid's Hann main lobe.
pub fn spectrum(samples: &[f32], rate: u32, fft_size: usize) -> Result<Value> {
    spectrum_impl(samples, None, rate, fft_size, true)
}

pub fn stereo_spectrum(left: &[f32], right: &[f32], rate: u32, fft_size: usize) -> Result<Value> {
    spectrum_impl(left, Some(right), rate, fft_size, true)
}

fn spectrum_impl(
    samples: &[f32],
    right: Option<&[f32]>,
    rate: u32,
    fft_size: usize,
    dense: bool,
) -> Result<Value> {
    if let Some(r) = right {
        ensure!(samples.len() == r.len(), "mismatched channel lengths");
        check_finite(r)?;
    }
    validate_grid(samples.len(), rate, fft_size, 4_194_304)?;
    check_finite(samples)?;
    spectrum_from(&mut Channels(samples, right), rate, fft_size, dense)
}

/// Scan overlapping windows with bounded storage even for a multi-hour WAV.
pub fn spectrum_from(
    source: &mut impl WindowSource,
    rate: u32,
    fft_size: usize,
    dense: bool,
) -> Result<Value> {
    let len = source.frames();
    validate_grid(len, rate, fft_size, 4_194_304)?;
    let width = fft_size.min(len);
    let window = hann(width);
    let coherent_sum = window.iter().sum();
    let mut fft = Transform::new(fft_size);
    let mut powers = vec![0.; fft_size / 2 + 1];
    let mut maxima = if dense {
        vec![0.0_f64; powers.len()]
    } else {
        Vec::new()
    };
    let tracking = len > width;
    let mut frame = if tracking {
        vec![0.; powers.len()]
    } else {
        Vec::new()
    };
    let mut tracks = vec![reports::Track::default(); frame.len()];
    let mut windows = 0usize;
    let mut spatial = None;
    let mut covered = 0;
    let mut energy = [0.; 2];
    // Compare raw powers in the loop. Interior amplitudes count both
    // sides of the spectrum, so their raw power threshold is four times lower.
    let threshold = 10f64.powf(stereo::SUPPORT_DBFS / 10.) * coherent_sum * coherent_sum;
    for start in starts(len, width) {
        let (left, right) = source.read_window(start..start + width)?;
        ensure!(
            left.len() == width && right.is_none_or(|r| r.len() == width),
            "invalid spectrum window"
        );
        if windows == 0 && right.is_some() {
            spatial = Some(vec![stereo::Bin::default(); powers.len()]);
        }
        ensure!(
            spatial.is_some() == right.is_some(),
            "channel layout changed during analysis"
        );
        // Count the overlap once, in sample order, for the unwindowed clip RMS.
        for (sum, channel) in energy.iter_mut().zip(std::iter::once(left).chain(right)) {
            for &v in &channel[covered - start..] {
                *sum += f64::from(v).powi(2);
            }
        }
        covered = start + width;
        if let Some((r, bins)) = right.zip(spatial.as_mut()) {
            fft.stereo(left, r, &window, 0);
            for (k, bin) in bins.iter_mut().enumerate() {
                let min_power = if k == 0 || k == fft_size / 2 {
                    threshold
                } else {
                    0.25 * threshold
                };
                let magnitude = bin.push(
                    fft.bins[k],
                    fft.bins[(fft_size - k) % fft_size],
                    start..start + width,
                    min_power,
                );
                if tracking {
                    frame[k] = magnitude;
                }
                powers[k] += magnitude;
                if dense {
                    maxima[k] = maxima[k].max(magnitude);
                }
            }
        } else {
            fft.mono(left, &window);
            for (k, (power, z)) in powers.iter_mut().zip(&fft.bins).enumerate() {
                let magnitude = z.norm_sqr();
                *power += magnitude;
                if dense {
                    maxima[k] = maxima[k].max(magnitude);
                }
                if tracking {
                    frame[k] = magnitude;
                }
            }
        }
        if tracking {
            reports::Track::observe(&mut tracks, &frame, coherent_sum);
        }
        windows += 1;
    }
    let bin_hz = f64::from(rate) / fft_size as f64;
    // The heading and annotated lobes share one ranking after scalloping
    // correction. A louder off-grid tone can have a lower raw bin than a
    // quieter centered tone. The raw arrays keep their measured bin levels.
    let (mut report, peak) = reports::Grid::new(rate, fft_size, &window).spectrum(&powers, windows);
    let mut partials = Vec::new();
    if tracking {
        for p in report["peaks"].as_array().unwrap() {
            let hz = p["hz"].as_f64().unwrap();
            let bin = (hz / bin_hz).round() as usize;
            let mut track = json!({"hz":hz});
            tracks[bin].write(&mut track, windows, bin_hz);
            partials.push(track);
        }
    }
    if let (Some(first), Some(next)) = (
        report["peaks"][0]["dbfs"].as_f64(),
        report["peaks"][1]["dbfs"].as_f64(),
    ) {
        report["secondary_dbc"] = json!(next - first);
    }
    let total = if spatial.is_some() {
        (energy[0] + energy[1]) * 0.5
    } else {
        energy[0]
    };
    let clip_rms = db((total / len as f64).sqrt());
    report["clip_rms_dbfs"] = json!(clip_rms);
    if let Some((actual, weighted)) = clip_rms.zip(report["rms_dbfs"].as_f64())
        && (actual - weighted).abs() >= 3.
    {
        report["window_bias_db"] = json!(weighted - actual);
    }
    let mut v = json!({
        "sample_rate": rate, "fft_size": fft_size, "bin_hz": bin_hz,
        "window": "hann", "window_frames": width, "windows": windows,
        "frames_used": len,
        "peak_bin": peak.map(|p| p.center),
        "peak_hz": peak.map(|p| p.bin * bin_hz), "peak_dbfs": peak.and_then(|p| db(p.level)),
        "summary": report
    });
    if tracking {
        v["tracks"] = Value::Array(partials);
    }
    if let Some(bins) = spatial {
        stereo::report(&mut v, &bins, &powers, coherent_sum, windows, dense);
    }
    if !dense {
        v["bins"] = json!(powers.len());
        v["arrays_omitted"] = json!(true);
        return Ok(v);
    }
    let hz: Vec<_> = (0..powers.len()).map(|k| k as f64 * bin_hz).collect();
    let dbfs: Vec<_> = powers
        .into_iter()
        .enumerate()
        .map(|(k, p)| {
            db(amplitude(
                (p / windows as f64).sqrt(),
                k,
                fft_size,
                coherent_sum,
            ))
        })
        .collect();
    let hold: Vec<_> = maxima
        .into_iter()
        .enumerate()
        .map(|(i, max)| db(amplitude(max.sqrt(), i, fft_size, coherent_sum)))
        .collect();
    v["hz"] = Value::from(hz);
    v["dbfs"] = Value::from(dbfs);
    v["hold_dbfs"] = Value::from(hold);
    Ok(v)
}

/// An explicit hop requests complete windows. Automatic hops include
/// clipped, renormalized edge windows unless the matrix would be too sparse.
/// Point queries and full rows always use the same grid and calibration.
#[derive(Default)]
pub struct TimeQuery<'a> {
    pub hop: Option<usize>,
    pub at: &'a [f64],
    pub hz: &'a [f64],
    pub detail: TimeDetail<'a>,
}

/// One rectangle of a time-frequency matrix. Coordinates are global on
/// input, and dbfs[row][bin] in the resulting page is zero based again.
#[derive(Debug, Clone, Copy)]
pub struct TimePage {
    row: usize,
    bin: usize,
    rows: usize,
    bins: usize,
}

impl std::str::FromStr for TimePage {
    type Err = anyhow::Error;
    fn from_str(raw: &str) -> Result<Self> {
        let error =
            || anyhow::anyhow!("expected ROW,BIN,ROWS,BINS (zero-based offsets, positive counts)");
        let mut fields = raw.split(',');
        let mut number = || {
            fields
                .next()
                .and_then(|s| s.trim().parse::<usize>().ok())
                .ok_or_else(error)
        };
        let page = Self {
            row: number()?,
            bin: number()?,
            rows: number()?,
            bins: number()?,
        };
        ensure!(
            fields.next().is_none() && page.rows > 0 && page.bins > 0,
            "{}",
            error()
        );
        ensure!(
            page.rows.saturating_mul(page.bins) <= 4096,
            "choose up to 4096 cells per page"
        );
        Ok(page)
    }
}

struct Selection {
    rows: std::ops::Range<usize>,
    bins: std::ops::Range<usize>,
    info: Value,
}
impl TimePage {
    fn resolve(self, rows: usize, bins: usize) -> Result<Selection> {
        let range = |name: &str, offset: usize, count: usize, total: usize| -> Result<_> {
            ensure!(offset <= total, "{name} {offset} exceeds {total} entries");
            let end = (offset + count).min(total);
            Ok((
                offset..end,
                json!({"offset":offset,"count":end-offset,"total":total,"next":(end<total).then_some(end)}),
            ))
        };
        let (rows, wi) = range("window", self.row, self.rows, rows)?;
        let (bins, bi) = range("bin", self.bin, self.bins, bins)?;
        Ok(Selection {
            rows,
            bins,
            info: json!({"windows":wi,"bins":bi}),
        })
    }

    /// Plots need the full grid. Extract the same rectangle before writing
    /// the image, so invalid page offsets leave existing output untouched.
    pub fn from_dense(self, data: &Value) -> Result<(Value, Value)> {
        let rows = data["dbfs"]
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("expected full matrix"))?;
        let columns = rows.first().and_then(Value::as_array).map_or(0, Vec::len);
        let page = self.resolve(rows.len(), columns)?;
        let selected = rows[page.rows]
            .iter()
            .map(|row| {
                let cells = row
                    .as_array()
                    .filter(|c| c.len() == columns)
                    .ok_or_else(|| anyhow::anyhow!("invalid matrix row"))?;
                Ok(Value::Array(cells[page.bins.clone()].to_vec()))
            })
            .collect::<Result<Vec<_>>>()?;
        Ok((page.info, Value::Array(selected)))
    }
}

/// Choose the measurements to compute, independently of how they are printed.
#[derive(Default, Clone, Copy)]
pub enum TimeDetail<'a> {
    /// Global statistics and requested points.
    #[default]
    Summary,
    /// Statistics, points and every matrix cell.
    Full,
    /// Requested points, plus warnings for gaps in the grid.
    Points,
    /// Requested points and only these matrix rows, without global statistics.
    Rows(&'a [usize]),
    /// A bounded rectangle with optional whole-recording context.
    Page(TimePage, PageScope),
}

#[derive(Clone, Copy)]
pub enum PageScope {
    /// Only requested windows. Never infer properties of unseen samples.
    Local,
    /// Include peak and time for gaps between windows.
    GapPeaks,
    /// Measure the complete recording, including any gaps.
    Summary,
}

/// A regular grid in source sample coordinates. Explicit hops retain the
/// complete-window contract. For a dense automatic grid, center the first
/// and last measurements equally close to the two ends of the file.
#[derive(Clone, Copy)]
struct FrameGrid {
    len: usize,
    width: usize,
    hop: usize,
    frames: usize,
    leading: usize,
}

impl FrameGrid {
    fn new(len: usize, size: usize, requested: Option<usize>, limit: usize) -> Result<Self> {
        let width = len.min(size);
        let hop = requested.unwrap_or_else(|| (width / 4).max(len.div_ceil(limit)));
        ensure!(hop > 0, "hop must be positive");
        let (frames, leading) = if requested.is_none() && hop <= width {
            let frames = len.div_ceil(hop);
            let remainder = len - (frames - 1) * hop;
            (frames, (width - remainder) / 2)
        } else {
            (1 + (len - width) / hop, 0)
        };
        ensure!(
            frames <= limit,
            "spectrogram exceeds {MAX_CELLS} cells, use hop >= {} or shorter audio",
            (len - width) / limit + 1
        );
        Ok(Self {
            len,
            width,
            hop,
            frames,
            leading,
        })
    }

    fn start(self, i: usize) -> usize {
        (i * self.hop).saturating_sub(self.leading)
    }
    fn end(self, i: usize) -> usize {
        (i * self.hop + self.width - self.leading).min(self.len)
    }
    fn center(self, i: usize) -> f64 {
        (i * self.hop) as f64 + 0.5 * self.width as f64 - self.leading as f64
    }

    fn nearest(self, time: f64, rate: f64) -> usize {
        // Multiplying a decimal time by the rate can put an exact midpoint
        // just below the tie (e.g. .576 * 48000). Compare in seconds, just
        // as we do for [start, end) coverage. Midpoints go to the later row.
        let pos = (time * rate - self.center(0)) / self.hop as f64;
        let left = (pos.floor() as usize).min(self.frames - 1);
        if left + 1 < self.frames && time >= (self.center(left) + 0.5 * self.hop as f64) / rate {
            left + 1
        } else {
            left
        }
    }

    fn partial(self, i: usize) -> bool {
        self.end(i) - self.start(i) < self.width
    }

    fn weights(self, i: usize, hann: &[f64]) -> &[f64] {
        let from = self.leading.saturating_sub(i * self.hop);
        &hann[from..from + self.end(i) - self.start(i)]
    }
}

/// A source may lend existing channels or reuse storage for a requested
/// interval. Coordinates and reported times are always global. Providers
/// return exactly the requested finite samples, in original order.
pub trait WindowSource {
    fn frames(&self) -> usize;
    fn read_window(&mut self, span: std::ops::Range<usize>) -> Result<(&[f32], Option<&[f32]>)>;
}

pub(super) struct Channels<'a>(pub(super) &'a [f32], pub(super) Option<&'a [f32]>);
impl WindowSource for Channels<'_> {
    fn frames(&self) -> usize {
        self.0.len()
    }
    fn read_window(&mut self, span: std::ops::Range<usize>) -> Result<(&[f32], Option<&[f32]>)> {
        Ok((&self.0[span.clone()], self.1.map(|r| &r[span])))
    }
}

/// In-memory analysis. A second channel selects a phase-safe average
/// of channel powers. Each channel is validated once before scanning.
pub fn time_map(
    samples: &[f32],
    right: Option<&[f32]>,
    rate: u32,
    fft_size: usize,
    query: TimeQuery<'_>,
) -> Result<Value> {
    if let Some(r) = right {
        ensure!(r.len() == samples.len(), "mismatched channel lengths");
        check_finite(r)?;
    }
    check_finite(samples)?;
    time_map_from(&mut Channels(samples, right), rate, fft_size, query)
}

/// The same transform and global coordinates for file-backed readers.
pub fn time_map_from(
    source: &mut impl WindowSource,
    rate: u32,
    fft_size: usize,
    query: TimeQuery<'_>,
) -> Result<Value> {
    let scan_gaps = !matches!(
        query.detail,
        TimeDetail::Rows(_) | TimeDetail::Page(_, PageScope::Local)
    );
    let len = source.frames();
    validate_grid(len, rate, fft_size, MAX_FFT)?;
    let width = len.min(fft_size);
    let columns = fft_size / 2 + 1;
    let limit = MAX_CELLS / columns;
    let grid = FrameGrid::new(len, fft_size, query.hop, limit)?;
    let FrameGrid { frames, hop, .. } = grid;
    let sr = f64::from(rate);
    let bin_hz = sr / fft_size as f64;
    ensure!(
        query.at.is_empty() == query.hz.is_empty(),
        "use --at SECONDS together with --hz FREQUENCIES"
    );
    ensure!(
        query.at.len().saturating_mul(query.hz.len()) <= 64,
        "choose up to 64 time × frequency pairs"
    );
    ensure!(
        query.at.iter().all(|x| *x >= 0. && *x < len as f64 / sr),
        "times must be inside the file (seconds)"
    );
    ensure!(
        query.hz.iter().all(|x| *x >= 0. && *x <= sr * 0.5),
        "frequency must be between DC and Nyquist"
    );
    let mut requests = Vec::with_capacity(query.at.len() * query.hz.len());
    for &target in query.at {
        let index = grid.nearest(target, sr);
        for &frequency in query.hz {
            let bin = (frequency / bin_hz).round() as usize;
            requests.push((index, bin, target, frequency, requests.len()));
        }
    }
    let mut points = vec![Value::Null; requests.len()];
    requests.sort_by_key(|v| v.0);
    let mut requests = requests.into_iter().peekable();
    let window = hann(width);
    let full_sum = window.iter().sum::<f64>();
    let full_power = window.iter().map(|w| w * w).sum::<f64>();
    let page = match query.detail {
        TimeDetail::Page(page, _) => Some(page.resolve(frames, columns)?),
        _ => None,
    };
    let mut selected = match query.detail {
        TimeDetail::Rows(rows) => rows.to_vec(),
        _ => vec![],
    };
    selected.sort_unstable();
    selected.dedup();
    if let Some(&missing) = selected.last().filter(|&&i| i >= frames) {
        return Err(anyhow::anyhow!(
            "unknown field dbfs.{missing}. Array has {frames} rows"
        ));
    }
    let mut selected = selected.into_iter().peekable();
    let dense = matches!(query.detail, TimeDetail::Full);
    let mut timeline = matches!(
        query.detail,
        TimeDetail::Full | TimeDetail::Summary | TimeDetail::Page(_, PageScope::Summary)
    )
    .then(|| reports::Timeline::new(reports::Grid::new(rate, fft_size, &window), grid));
    let mut fft = Transform::new(fft_size);
    let mut dbfs = Vec::with_capacity(if dense { frames } else { 0 });
    let mut power = vec![0.; columns];
    for index in 0..frames {
        let wanted = requests.peek().is_some_and(|q| q.0 == index);
        let write_row = dense
            || selected.next_if_eq(&index).is_some()
            || page.as_ref().is_some_and(|p| p.rows.contains(&index));
        if timeline.is_none() && !wanted && !write_row {
            continue;
        }
        let start = grid.start(index);
        let end = grid.end(index);
        let weights = grid.weights(index, &window);
        // The same clipped window drives the transform, coherent tone gain,
        // RMS energy and time support. Do not average imaginary silence.
        let (coherent, energy_scale) = if weights.len() == width {
            (full_sum, 1.)
        } else {
            (
                weights.iter().sum::<f64>(),
                full_power / weights.iter().map(|w| w * w).sum::<f64>(),
            )
        };
        let (samples, right) = source.read_window(start..end)?;
        ensure!(
            samples.len() == weights.len() && right.is_none_or(|r| r.len() == weights.len()),
            "incomplete audio window"
        );
        if let Some(r) = right {
            fft.stereo(samples, r, weights, 0);
            for (k, x) in power.iter_mut().enumerate() {
                *x = (fft.bins[k].norm_sqr() + fft.bins[(fft_size - k) % fft_size].norm_sqr())
                    * 0.25;
            }
        } else {
            fft.mono(samples, weights);
            for (x, z) in power.iter_mut().zip(&fft.bins) {
                *x = z.norm_sqr();
            }
        }
        if let Some(history) = &mut timeline {
            history.record(&power, energy_scale);
        }
        let cell = |k: usize| Value::from(db(amplitude(power[k].sqrt(), k, fft_size, coherent)));
        if wanted {
            while let Some((_, bin, t, f, slot)) = requests.next_if(|q| q.0 == index) {
                points[slot] = json!({"requested_s":t,"requested_hz":f,"frame":index,"bin":bin,
                    "time_s":grid.center(index)/sr,"hz":bin as f64*bin_hz,
                    "dbfs":cell(bin),"start_s":start as f64/sr,"end_s":end as f64/sr,
                    "partial":grid.partial(index),"covered":t>=start as f64/sr&&t<(end as f64/sr)});
            }
        }
        if write_row && let Some(p) = &page {
            dbfs.push(Value::Array(p.bins.clone().map(cell).collect()));
        } else if write_row {
            // Keep source indices for ordinary dotted selectors. Unselected
            // rows never hold amplitudes, even if the last window is queried.
            dbfs.resize(index, Value::Null);
            dbfs.push(Value::Array((0..columns).map(cell).collect()));
        }
    }
    let mut result = json!({
        "sample_rate": rate, "fft_size": fft_size,
        "window": "hann", "window_frames": width,
        "bin_hz": f64::from(rate) / fft_size as f64,
        "frames": frames, "bins": columns,
        "hop": hop, "hop_seconds": hop as f64 / f64::from(rate),
        "first_center_s":grid.center(0)/sr, "leading_frames":grid.leading, "source_frames":len,
        "unused_tail_frames":len-grid.end(frames-1)
    });
    if let Some(history) = timeline {
        result["summary"] = history.finish();
    }
    result["gap_frames"] = json!(if frames > 1 {
        hop.saturating_sub(width)
    } else {
        0
    });
    result["auto_hop"] = json!(query.hop.is_none());
    if scan_gaps && (grid.end(frames - 1) < len || (frames > 1 && hop > width)) {
        // A sparse measurement can appear silent while the file is loud.
        // Report the loudest excluded sample and retain the exact time grid.
        let mut count = 0usize;
        let mut peak = 0f32;
        let mut at = None;
        for i in 0..frames {
            let end = if i + 1 == frames {
                len
            } else {
                grid.start(i + 1)
            };
            let start = grid.end(i);
            if end <= start {
                continue;
            }
            count += end - start;
            // Even a user-specified hop spanning the entire recording
            // must keep a streaming reader's working set bounded.
            for from in (start..end).step_by(65536) {
                let until = (from + 65536).min(end);
                let (samples, right) = source.read_window(from..until)?;
                ensure!(
                    samples.len() == until - from && right.is_none_or(|r| r.len() == samples.len()),
                    "incomplete audio window"
                );
                for (j, &x) in samples.iter().enumerate() {
                    let v = right.map_or(x.abs(), |r| x.abs().max(r[j].abs()));
                    if v > peak {
                        peak = v;
                        at = Some(from + j);
                    }
                }
            }
        }
        result["unmeasured"] = json!({"frames":count,"peak_dbfs":db(f64::from(peak)), "peak_s":at.map(|j|j as f64/sr)});
    }
    if !points.is_empty() {
        result["points"] = Value::Array(points);
    }
    if let Some(page) = page {
        result["selection"] = page.info;
    }
    if !dbfs.is_empty() || result.get("selection").is_some() {
        result["dbfs"] = Value::Array(dbfs);
    } else {
        result["arrays_omitted"] = json!(true);
    }
    Ok(result)
}

/// Measure the complex transfer function of a *unit impulse* response. A
/// nonlinear, time-varying or truncated response is stimulus-dependent.
pub fn response(impulse: &[f32], rate: u32, fft_size: usize) -> Result<Value> {
    validate(impulse, rate, fft_size)?;
    let frames_used = impulse.len().min(fft_size);
    let mut fft = Transform::new(fft_size);
    let mut energy = 0.;
    for (bin, &x) in fft.bins.iter_mut().zip(impulse) {
        bin.re = f64::from(x);
        energy += bin.re * bin.re;
    }
    let discarded = impulse[frames_used..]
        .iter()
        .fold(0., |sum, &x| sum + f64::from(x).powi(2));
    fft.run();
    let h = fft.bins[..=fft_size / 2].to_vec();
    let max_power = h.iter().map(Complex64::norm_sqr).fold(0., f64::max);
    // H'(w) = -j FFT[n h[n]], so -d arg(H)/dw = Re(FFT[n h[n]] / H).
    // This remains exact for delays beyond half the FFT, without unwrapping.
    fft.bins.fill(Complex64::default());
    for (i, (z, &x)) in fft.bins.iter_mut().zip(impulse).enumerate() {
        z.re = i as f64 * f64::from(x);
    }
    fft.run();
    let bin_hz = f64::from(rate) / fft_size as f64;
    let mut hz = Vec::with_capacity(h.len());
    let mut dbs = Vec::with_capacity(h.len());
    let mut phase = Vec::with_capacity(h.len());
    let mut delay = Vec::with_capacity(h.len());
    for (k, (&z, &weighted)) in h.iter().zip(&fft.bins).enumerate() {
        let power = z.norm_sqr();
        let valid = power > max_power * 1e-24;
        hz.push(bin_hz * k as f64);
        dbs.push(db(power.sqrt()));
        phase.push(valid.then(|| z.arg().to_degrees()));
        delay.push(valid.then(|| (weighted * z.conj()).re / power));
    }
    let time = super::temporal::measure(impulse, rate);
    let report = transfer::report(rate, frames_used, &time, &dbs, &phase, &delay);
    Ok(json!({
        "sample_rate": rate, "fft_size": fft_size, "bin_hz": bin_hz,
        "stimulus": "unit impulse", "window": "rectangular",
        "time": time, "summary": report,
        "frames_used": frames_used, "truncated": frames_used < impulse.len(),
        "discarded_energy_fraction": super::finite(discarded / (energy + discarded)),
        "hz": hz, "magnitude_db": dbs, "phase_deg": phase, "group_delay_samples": delay
    }))
}

#[cfg(test)]
#[path = "spectral_tests.rs"]
mod report_tests;
