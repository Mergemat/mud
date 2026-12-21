//! Bounded reports derived from the same FFTs as the detailed measurements.

use super::{DIAGNOSTIC_EDGES_HZ, FrameGrid, PI, Value, amplitude, db, json};

const MAX_ITEMS: usize = 8;
const LIST_FLOOR: f64 = 1e-7; // −140 dBFS

/// Power statistics fold the negative frequencies once. Squaring the doubled
/// amplitude display would count interior bins twice as heavily as the edges.
fn sided(k: usize, last: usize) -> f64 {
    if k == 0 || k == last { 1. } else { 2. }
}

// One accumulator per possible peak center, bounded independently of clip
// duration. A peak crossing a bin boundary still belongs to the same lobe.
#[derive(Clone, Copy, Default)]
pub(super) struct Track {
    count: usize,
    min: f64,
    max: f64,
}

impl Track {
    pub(super) fn observe(tracks: &mut [Self], power: &[f64], coherent: f64) {
        let last = power.len() - 1;
        let floor = (coherent * 0.4e-5).powi(2);
        for (k, &p) in power.iter().enumerate() {
            if p < floor {
                continue;
            }
            let l = power[k.saturating_sub(1)];
            let r = power[(k + 1).min(last)];
            if p < l || p < r || p <= l.min(r) * (1. + 1e-12) || (k > 0 && p == l) {
                continue;
            }
            let mut level = super::amplitude(p.sqrt(), k, 2 * last, coherent);
            let mut offset = 0.;
            if k > 1 && k + 1 < last {
                (offset, level) = super::interpolate_hann(l.sqrt(), p.sqrt(), r.sqrt(), level);
            }
            if level < 1e-5 {
                continue;
            }
            let bin = k as f64 + offset;
            // Only associate centres within one bin, breaking equidistant
            // ties in favour of the stronger peak, then the lower frequency.
            let start = k.saturating_sub(1);
            for (i, t) in tracks[start..=(k + 1).min(last)].iter_mut().enumerate() {
                let center = start + i;
                if (center as f64 - bin).abs() > 1. {
                    continue;
                }
                if center > k && k + 2 <= last && power[k + 2] > p {
                    continue;
                }
                if center < k && k >= 2 && power[k - 2] >= p {
                    continue;
                }
                t.min = if t.count == 0 { bin } else { t.min.min(bin) };
                t.max = t.max.max(bin);
                t.count += 1;
            }
        }
    }
    pub(super) fn write(&self, peak: &mut Value, windows: usize, step: f64) {
        peak["active_windows"] = json!(self.count);
        peak["persistence"] = json!(self.count as f64 / windows as f64);
        peak["min_hz"] = Value::Null;
        peak["max_hz"] = Value::Null;
        peak["drift_hz"] = Value::Null;
        if self.count > 0 {
            peak["min_hz"] = json!(self.min * step);
            peak["max_hz"] = json!(self.max * step);
            if self.count > 1 {
                peak["drift_hz"] = json!((self.max - self.min) * step);
            }
        }
    }
}

pub(super) struct Grid {
    rate: f64,
    size: usize,
    width: usize,
    bin_hz: f64,
    coherent: f64,
    energy_scale: f64,
    edges: Vec<f64>,
}

impl Grid {
    pub(super) fn new(rate: u32, size: usize, window: &[f64]) -> Self {
        let rate = f64::from(rate);
        let mut edges = vec![0.];
        edges.extend(
            DIAGNOSTIC_EDGES_HZ
                .into_iter()
                .take_while(|&f| f < rate / 2.),
        );
        edges.push(rate / 2.);
        Self {
            rate,
            size,
            width: window.len(),
            bin_hz: rate / size as f64,
            coherent: window.iter().sum(),
            energy_scale: size as f64 * window.iter().map(|w| w * w).sum::<f64>(),
            edges,
        }
    }

    fn rms_dbfs(&self, power: f64, windows: usize) -> Option<f64> {
        db((power / (windows as f64 * self.energy_scale)).sqrt())
    }

    /// Aggregate unscaled squared FFT magnitudes. Parseval's identity gives
    /// the RMS of the samples weighted by the square of the analysis window.
    fn balance(&self, raw: &[f64]) -> Balance {
        let mut bands = vec![0.; self.edges.len() - 1];
        let mut band = 0;
        let mut energy = 0.;
        let mut moment = 0.;
        let last = raw.len() - 1;
        for (k, &p) in raw.iter().enumerate() {
            let hz = k as f64 * self.bin_hz;
            while band + 1 < bands.len() && hz >= self.edges[band + 1] {
                band += 1;
            }
            let power = sided(k, last) * p;
            energy += power;
            moment += hz * power;
            bands[band] += power;
        }
        Balance {
            energy,
            centroid: (energy > 0.).then(|| moment / energy),
            bands: (energy > 0.).then(|| {
                for power in &mut bands {
                    *power = 100. * *power / energy;
                }
                bands
            }),
        }
    }

    pub(super) fn spectrum(&self, raw: &[f64], windows: usize) -> (Value, Option<Peak>) {
        let balance = self.balance(raw);
        let total = balance.energy;
        let mut rolloff = None;
        let mut flatness = None;
        if total > 0. {
            let mut sum = 0.;
            let mut logs = 0.;
            for (k, &p) in raw.iter().enumerate() {
                let power = sided(k, raw.len() - 1) * p;
                sum += power;
                if rolloff.is_none() && sum >= 0.95 * total {
                    rolloff = Some(k as f64 * self.bin_hz);
                }
                logs += power.ln();
            }
            let count = raw.len() as f64;
            flatness = Some(((logs / count).exp() / (total / count)).clamp(0., 1.));
        }
        // Retain a measurable sub-floor peak in the detailed fields even
        // when the bounded list deliberately excludes very quiet tones.
        let lobes = self.peaks(raw, windows, MAX_ITEMS);
        let strongest = lobes.first().copied();
        let peaks: Vec<_> = lobes
            .into_iter()
            .take_while(|p| p.level >= LIST_FLOOR)
            .map(|p| json!({"hz":p.bin * self.bin_hz, "dbfs":db(p.level)}))
            .collect();
        let report = json!({
            "silent": total == 0.,
            "peaks": peaks, "rms_dbfs": self.rms_dbfs(total, windows),
            "centroid_hz": balance.centroid, "rolloff_95_hz": rolloff,
            "flatness": flatness, "band_edges_hz": self.edges,
            "band_power_pct": balance.bands,
        });
        (report, strongest)
    }

    /// Detect maxima before doubling interior amplitudes. The edge bins of a
    /// zero-padded DC or Nyquist tone can otherwise appear as nearby tones.
    fn peaks(&self, raw: &[f64], windows: usize, limit: usize) -> Vec<Peak> {
        let last = raw.len() - 1;
        let strongest = raw.iter().copied().fold(0., f64::max);
        if strongest == 0. || self.width < 4 {
            return Vec::new();
        }
        let natural = self.width as f64 / self.size as f64;
        let mut candidates = Vec::new();
        let gain = self.coherent * (windows as f64).sqrt();
        for (k, &power) in raw.iter().enumerate() {
            if power < strongest * 1e-10 {
                continue;
            }
            let left = raw[k.saturating_sub(1)];
            let right = raw[(k + 1).min(last)];
            // Reject a ripple at roundoff level, e.g. the flat FFT of a click.
            if power < left || power < right || power <= left.min(right) * (1. + 1e-12) {
                continue;
            }
            let mag = power.sqrt();
            let mut level = amplitude(mag, k, self.size, gain);
            let mut delta = 0.;
            // Within 1.5 natural bins of an endpoint the mirror lobe may
            // overlap the fit. Keep the measured bin in that case.
            if k > 1 && k + 1 < last && k.min(last - k) as f64 * natural >= 1.5 {
                let (l, r) = (left.sqrt(), right.sqrt());
                if self.width == self.size {
                    (delta, level) = super::interpolate_hann(l, mag, r, level);
                } else if l > 0. && r > 0. {
                    (delta, level) = super::interpolate_padded(l, mag, r, level, natural);
                }
            }
            candidates.push(Peak {
                center: k,
                bin: k as f64 + delta,
                level,
            });
        }
        let by_level = |a: &Peak, b: &Peak| {
            b.level
                .total_cmp(&a.level)
                .then_with(|| a.bin.total_cmp(&b.bin))
        };
        if limit == 1 {
            return candidates
                .into_iter()
                .min_by(by_level)
                .into_iter()
                .collect();
        }
        candidates.sort_unstable_by(by_level);
        let mut peaks: Vec<Peak> = Vec::with_capacity(limit);
        for candidate in candidates {
            if peaks
                .first()
                .is_some_and(|p| candidate.level < p.level * 1e-4)
            {
                break;
            }
            // Hann main lobe extends to ±2 unpadded bins. Beyond that, use
            // a conservative sidelobe envelope with margin for the mirrored
            // spectrum, including the doubled leakage of DC and Nyquist.
            let masked = peaks.iter().any(|p| {
                let d = (candidate.bin - p.bin).abs() * natural;
                d < 2. || candidate.level <= p.level * 2.5 / (PI * d * (d * d - 1.))
            });
            if !masked {
                peaks.push(candidate);
                if peaks.len() == limit {
                    break;
                }
            }
        }
        peaks
    }
}

struct Balance {
    energy: f64,
    centroid: Option<f64>,
    bands: Option<Vec<f64>>,
}

#[derive(Clone, Copy)]
pub(super) struct Peak {
    pub(super) center: usize,
    pub(super) bin: f64,
    pub(super) level: f64,
}

#[derive(Default)]
struct Frame {
    power: f64,
    centroid: f64,
    distance: f64,
}

/// Store three scalars per row for a relative gate. Only one pooled spectrum
/// and the preceding row need to survive across FFTs.
pub(super) struct Timeline {
    grid: Grid,
    times: FrameGrid,
    rows: Vec<Frame>,
    slices: Vec<Value>,
    first: usize,
    pooled: Vec<f64>,
    previous: Vec<f64>,
}

impl Timeline {
    pub(super) fn new(grid: Grid, times: FrameGrid) -> Self {
        let columns = grid.size / 2 + 1;
        let frames = times.frames;
        Self {
            grid,
            times,
            rows: Vec::with_capacity(frames),
            slices: Vec::with_capacity(MAX_ITEMS.min(frames)),
            first: 0,
            pooled: vec![0.; columns],
            previous: vec![0.; columns],
        }
    }

    pub(super) fn record(&mut self, bins: &[f64], energy_scale: f64) {
        let grid = &self.grid;
        let last = bins.len() - 1;
        let mut frame = Frame::default();
        for (k, &raw) in bins.iter().enumerate() {
            self.pooled[k] += raw * energy_scale;
            let power = sided(k, last) * raw;
            frame.power += power;
            frame.centroid += k as f64 * power;
        }
        if frame.power > 0. {
            frame.centroid *= grid.bin_hz / frame.power;
            let inv = 1. / frame.power;
            for (k, (&raw, prev)) in bins.iter().zip(&mut self.previous).enumerate() {
                let fraction = sided(k, last) * raw * inv;
                frame.distance += (fraction - *prev).abs();
                *prev = fraction;
            }
            frame.distance = (frame.distance / 2.).min(1.);
        }
        frame.power *= energy_scale;
        self.rows.push(frame);
        let count = self.times.frames.min(MAX_ITEMS);
        if self.rows.len() == ((self.slices.len() + 1) * self.times.frames).div_ceil(count) {
            self.close_slice();
        }
    }

    fn close_slice(&mut self) {
        let n = self.rows.len();
        let grid = &self.grid;
        let balance = grid.balance(&self.pooled);
        let windows = n - self.first;
        let peak = grid
            .peaks(&self.pooled, windows, 1)
            .first()
            .filter(|p| p.level >= LIST_FLOOR)
            .map(|p| p.bin * grid.bin_hz);
        self.slices.push(json!({
            "start_s": self.times.start(self.first) as f64 / grid.rate,
            "end_s": self.times.end(n-1) as f64 / grid.rate,
            "dominant_hz": peak, "rms_dbfs": grid.rms_dbfs(balance.energy, windows),
            "centroid_hz": balance.centroid, "band_power_pct": balance.bands,
        }));
        self.first = n;
        self.pooled.fill(0.);
    }

    pub(super) fn finish(self) -> Value {
        let mut silent_windows = 0;
        let mut loudest = None;
        let mut peak = 0.;
        let center = |i: usize| self.times.center(i) / self.grid.rate;
        for (i, frame) in self.rows.iter().enumerate() {
            silent_windows += usize::from(frame.power == 0.);
            if frame.power > peak * (1. + 1e-12) {
                peak = frame.power;
                loudest = Some(i);
            }
        }
        let mut brightest = None;
        let mut change = None;
        let gate = peak * 1e-6;
        // Truncating the outer Hann windows widens the main lobe. Never
        // call this a change of timbre, even on a sustained pure tone.
        let full_signal = self
            .rows
            .iter()
            .enumerate()
            .any(|(i, f)| f.power > gate && !self.times.partial(i));
        for (i, frame) in self.rows.iter().enumerate() {
            if frame.power <= gate || (full_signal && self.times.partial(i)) {
                continue;
            }
            if brightest
                .is_none_or(|j: usize| frame.centroid > self.rows[j].centroid * (1. + 1e-12))
            {
                brightest = Some(i);
            }
            if i > 0
                && !self.times.partial(i)
                && !self.times.partial(i - 1)
                && self.rows[i - 1].power > gate
                && frame.distance > 1e-6
                && change
                    .is_none_or(|j: usize| frame.distance > self.rows[j].distance * (1. + 1e-12))
            {
                change = Some(i);
            }
        }
        json!({
            "silent": peak == 0., "silent_windows": silent_windows,
            "band_edges_hz": self.grid.edges, "slices": self.slices,
            "loudest": loudest.map(|i| json!({"time_s":center(i), "rms_dbfs":self.grid.rms_dbfs(peak,1),"partial":self.times.partial(i)})),
            "brightest": brightest.map(|i| json!({"time_s":center(i), "centroid_hz":self.rows[i].centroid,"partial":self.times.partial(i)})),
            "largest_change": change.map(|i| json!({"time_s":0.5*(center(i-1)+center(i)), "distance":self.rows[i].distance})),
        })
    }
}
