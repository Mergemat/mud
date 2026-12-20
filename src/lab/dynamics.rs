//! Bounded, time-local evidence for the offline meters.

use super::{coefficient, db};
use serde_json::{Value, json};
use std::ops::{AddAssign, Range};

const GATE: f64 = 0.001;
const SLICES: usize = 8;
type Stereo<'a> = (&'a [f32], &'a [f32]);

#[derive(Clone, Copy)]
struct Grid {
    frames: usize,
    step: usize,
    rate: f64,
}

impl Grid {
    fn new(frames: usize, rate: u32) -> Self {
        Self {
            frames,
            step: (rate as usize + 5) / 10,
            rate: f64::from(rate),
        }
    }

    fn sec(self, i: usize) -> f64 {
        i as f64 / self.rate
    }

    // Split at both sets of boundaries. Every frame is read once, including
    // short clips and the final partial window. Neither grid distorts the other.
    fn scan<T: Default + Copy + AddAssign>(
        self,
        mut measure: impl FnMut(Range<usize>) -> T,
        mut window: impl FnMut(Range<usize>, T),
        slice: impl Fn(Range<usize>, T) -> Value,
    ) -> Vec<Value> {
        let count = SLICES.min(self.frames);
        let mut timeline = Vec::with_capacity(count);
        let mut block = T::default();
        let mut first = 0;
        let mut pos = 0;
        for j in 0..count {
            let start = pos;
            let end = self.frames * (j + 1) / count;
            let mut section = T::default();
            while pos < end {
                let next = (first + self.step).min(self.frames);
                let until = next.min(end);
                let part = measure(pos..until);
                block += part;
                section += part;
                pos = until;
                if pos == next {
                    window(first..pos, block);
                    block = T::default();
                    first = pos;
                }
            }
            timeline.push(slice(start..end, section));
        }
        timeline
    }
}

#[derive(Default, Clone, Copy)]
struct Level {
    left: f64,
    right: f64,
    mid: f64,
    side: f64,
    peak: f64,
}

impl AddAssign for Level {
    fn add_assign(&mut self, b: Self) {
        self.left += b.left;
        self.right += b.right;
        self.mid += b.mid;
        self.side += b.side;
        self.peak = self.peak.max(b.peak);
    }
}

impl Level {
    fn push(&mut self, l: f64, r: f64) {
        self.left += l * l;
        self.right += r * r;
        // Direct sums preserve very quiet sides and very deep mono nulls.
        self.mid += (l + r).powi(2) * 0.25;
        self.side += (l - r).powi(2) * 0.25;
        self.peak = self.peak.max(l.abs().max(r.abs()));
    }

    fn energy(self) -> f64 {
        (self.left + self.right) * 0.5
    }

    fn rms(self, n: usize) -> f64 {
        (self.energy() / n as f64).sqrt()
    }

    fn width(self) -> Option<f64> {
        (self.energy() > 0.).then(|| (self.side / (self.mid + self.side)).sqrt())
    }

    fn pan(self) -> Option<f64> {
        (self.energy() > 0.).then(|| (self.right - self.left) / (self.right + self.left))
    }

    fn mono_null(self) -> bool {
        self.mid == 0. && self.side > 0.
    }

    fn mono_loss(self) -> Option<f64> {
        (self.mid > 0.).then(|| 10. * (self.side / self.mid).ln_1p() / std::f64::consts::LN_10)
    }
}

#[derive(Default, Copy, Clone)]
struct Event {
    frame: usize,
    channel: &'static str,
    value: f64,
}

impl Event {
    fn clip(self, grid: Grid) -> Value {
        json!({"at_s":grid.sec(self.frame),"frame":self.frame,"channel":self.channel,"value":self.value})
    }
}

#[derive(Default)]
struct Events {
    onset: Option<usize>,
    end: usize,
    quiet: Range<usize>,
    first_clip: Option<Event>,
    last_clip: Option<Event>,
    clips: usize,
    over: usize,
    previous: [f64; 2],
    step: Event,
}

impl Events {
    fn gap_until(&mut self, frame: usize) {
        if frame - self.end > self.quiet.len() {
            self.quiet = self.end..frame;
        }
    }

    fn push(&mut self, frame: usize, l: f64, r: f64) {
        if l.abs().max(r.abs()) >= GATE {
            self.onset.get_or_insert(frame);
            self.gap_until(frame);
            self.end = frame + 1;
        }
        for (j, (channel, value)) in [("L", l), ("R", r)].into_iter().enumerate() {
            let delta = (value - self.previous[j]).abs();
            if frame > 0 && delta > self.step.value {
                self.step = Event {
                    frame,
                    channel,
                    value: delta,
                };
            }
            self.previous[j] = value;
            if value.abs() >= 1. {
                self.clips += 1;
                self.over += usize::from(value.abs() > 1.);
                let event = Event {
                    frame,
                    channel,
                    value,
                };
                self.first_clip.get_or_insert(event);
                self.last_clip = Some(event);
            }
        }
    }
}

fn local_correlation(l: &[f32], r: &[f32]) -> Option<f64> {
    // Revisit only the worst window. Center before accumulation, as in analyze.
    let mean = |x: &[f32]| x.iter().map(|&s| f64::from(s)).sum::<f64>() / x.len() as f64;
    let (ml, mr) = (mean(l), mean(r));
    let (mut ll, mut rr, mut lr) = (0., 0., 0.);
    for (&l, &r) in l.iter().zip(r) {
        let (x, y) = (f64::from(l) - ml, f64::from(r) - mr);
        ll += x * x;
        rr += y * y;
        lr += x * y;
    }
    coefficient(lr, ll, rr)
}

fn history_step(frames: usize, rate: u32) -> usize {
    ((rate as usize + 10) / 20).max(frames.div_ceil(4096))
}

pub fn history_rows(frames: usize, rate: u32) -> usize {
    frames.div_ceil(history_step(frames, rate))
}

// Use the same ring length for a local query and a full report. The
// summation order of the 400 ms window depends on where the ring wraps.
pub(super) fn history_mode(frames: usize, rate: u32) -> ebur128::Mode {
    if frames >= 30 * ((rate as usize + 5) / 10) {
        ebur128::Mode::S
    } else {
        ebur128::Mode::M
    }
}

/// Sample peaks and centered stereo relationships on contiguous time
/// intervals. K weighting is continuous, even across the selected intervals.
/// The display and --at use these exact same rows and report their bounds.
pub fn meter_history(left: &[f32], right: &[f32], rate: u32) -> anyhow::Result<Value> {
    use ebur128::EbuR128;
    super::check_stereo(left, right, rate)?;
    super::check_finite(left)?;
    super::check_finite(right)?;
    history(
        left,
        right,
        rate,
        &mut EbuR128::new(2, rate, history_mode(left.len(), rate))?,
    )
}

// Feed the same continuous filter that computes whole-program loudness
// and intersample peaks. Reading the meter must never advance its clock.
pub(super) fn history(
    left: &[f32],
    right: &[f32],
    rate: u32,
    filter: &mut ebur128::EbuR128,
) -> anyhow::Result<Value> {
    let frames = left.len();
    let step = history_step(frames, rate);
    let sr = f64::from(rate);
    let m_frames = ((rate as usize + 5) / 10) * 4;
    let mut history = Vec::with_capacity(frames.div_ceil(step));
    let mut loudest: Option<(usize, f64)> = None;
    for start in (0..frames).step_by(step) {
        let end = (start + step).min(frames);
        let (l, r) = (&left[start..end], &right[start..end]);
        filter.add_frames_planar_f32(&[l, r])?;
        let momentary = if end >= m_frames {
            super::window_loudness(
                filter.loudness_momentary()?,
                &left[..end],
                &right[..end],
                m_frames,
            )
        } else {
            None
        };
        if let Some(value) = momentary
            && loudest.is_none_or(|(_, prev)| value > prev)
        {
            loudest = Some((end, value));
        }
        let mut level = Level::default();
        let mut peaks = [0f64; 2];
        for (&x, &y) in l.iter().zip(r) {
            let (x, y) = (x as f64, y as f64);
            level.push(x, y);
            peaks[0] = peaks[0].max(x.abs());
            peaks[1] = peaks[1].max(y.abs());
        }
        history.push(json!({
            "start_s":start as f64/sr,"end_s":end as f64/sr,"peak_dbfs":db(level.peak),
            "left_dbfs":db(peaks[0]),"right_dbfs":db(peaks[1]),"rms_dbfs":db(level.rms(end-start)),
            "momentary_lufs":momentary,"correlation":local_correlation(l,r),
            "width":level.width(),"mono_loss_db":level.mono_loss(),"mono_null":level.mono_null()
        }));
    }
    let mut result = json!({"step_frames":step,"step_s":step as f64/sr,"count":history.len(),
        "loudest_momentary":loudest.map(|(i,lufs)|json!({"end_s":i as f64/sr,"lufs":lufs}))});
    result["rows"] = Value::Array(history);
    Ok(result)
}

/// Events use sample positions. Summaries of stereo energy use 100 ms windows.
pub(super) fn profile(left: &[f32], right: &[f32], rate: u32) -> Value {
    let grid = Grid::new(left.len(), rate);
    let mut events = Events::default();
    let mut total = Level::default();
    let mut loudest = None;
    let mut max_rms = 0.;
    let mut worst_mono = None;
    let mut min_retained = 1.;
    let mut mono_risk = 0;
    let mut mono_null = 0;

    let timeline = grid.scan(
        |span| {
            let mut level = Level::default();
            for i in span {
                let (l, r) = (f64::from(left[i]), f64::from(right[i]));
                level.push(l, r);
                events.push(i, l, r);
            }
            level
        },
        |span, level| {
            total += level;
            let rms = level.rms(span.len());
            if rms > max_rms {
                max_rms = rms;
                loudest = Some((span.clone(), level.peak));
            }
            if rms >= GATE {
                let retained = level.mid / (level.mid + level.side);
                if retained <= 0.25 {
                    mono_risk += span.len();
                    if level.mono_null() {
                        mono_null += span.len();
                    }
                }
                if retained < min_retained {
                    min_retained = retained;
                    worst_mono = Some((span, level));
                }
            }
        },
        |span, level| {
            json!({
                "start_s":grid.sec(span.start),"end_s":grid.sec(span.end),
                "rms_dbfs":db(level.rms(span.len())),"peak_dbfs":db(level.peak),
                "width":level.width(),"pan":level.pan()
            })
        },
    );
    events.gap_until(grid.frames);

    let mut warnings = Vec::new();
    if events.clips > 0 {
        warnings
            .push(json!({"code":"FULL_SCALE","samples":events.clips,"over_samples":events.over}));
    }
    if total.peak == 0. {
        warnings.push(json!({"code":"SILENCE","frames":grid.frames}));
    } else {
        if events.onset.is_none() {
            warnings
                .push(json!({"code":"BELOW_GATE","peak_dbfs":db(total.peak),"gate_dbfs":db(GATE)}));
        }
        if total.left == 0. || total.right == 0. {
            warnings.push(json!({"code":"CHANNEL_SILENT","channel":if total.left == 0. {"L"} else {"R"},"frames":grid.frames}));
        }
    }
    if mono_risk > 0 {
        warnings.push(json!({
            "code":if mono_null > 0 {"MONO_NULL"} else {"MONO_LOSS"},
            "min_loss_db":db(2.),"duration_s":grid.sec(mono_risk),"null_s":grid.sec(mono_null)
        }));
    }
    let step = events.step;
    json!({
        "window_ms":1000.*grid.sec(grid.step),"gate_dbfs":db(GATE),
        "onset_s":events.onset.map(|i|grid.sec(i)),
        "active_end_s":events.onset.map(|_|grid.sec(events.end)),
        "leading_quiet_s":grid.sec(events.onset.unwrap_or(grid.frames)),
        "trailing_quiet_s":grid.sec(grid.frames-events.end),
        "longest_quiet":(!events.quiet.is_empty()).then(||json!({
            "start_s":grid.sec(events.quiet.start),"end_s":grid.sec(events.quiet.end),
            "duration_s":grid.sec(events.quiet.len())
        })),
        "loudest":loudest.map(|(span,peak)|json!({
            "start_s":grid.sec(span.start),"end_s":grid.sec(span.end),
            "rms_dbfs":db(max_rms),"peak_dbfs":db(peak)
        })),
        "max_step":(step.value>0.).then(||json!({
            "at_s":grid.sec(step.frame),"frame":step.frame,"channel":step.channel,"delta":step.value
        })),
        "first_clip":events.first_clip.map(|e|e.clip(grid)),
        "last_clip":events.last_clip.map(|e|e.clip(grid)),
        "balance_db":db((total.right/total.left).sqrt()),
        "mono_loss_db":total.mono_loss(),"mono_null":total.mono_null(),
        "worst_mono":worst_mono.map(|(span,level)|json!({
            "start_s":grid.sec(span.start),"end_s":grid.sec(span.end),
            "loss_db":level.mono_loss(),"mono_null":level.mono_null(),
            "correlation":local_correlation(&left[span.clone()],&right[span])
        })),
        "timeline":timeline,"warnings":warnings
    })
}

#[derive(Clone, Copy, Default)]
pub(super) struct Pair {
    a: Level,
    b: Level,
    residual: f64,
    dot: f64,
}

impl AddAssign for Pair {
    fn add_assign(&mut self, b: Self) {
        self.a += b.a;
        self.b += b.b;
        self.residual += b.residual;
        self.dot += b.dot;
    }
}

impl Pair {
    pub(super) fn measure(a: Stereo<'_>, b: Stereo<'_>, span: Range<usize>) -> Self {
        let mut p = Self::default();
        for i in span {
            p.push([a.0[i], a.1[i]], [b.0[i], b.1[i]]);
        }
        p
    }

    pub(super) fn push(&mut self, a: [f32; 2], b: [f32; 2]) {
        let [l, r] = a.map(f64::from);
        let [x, y] = b.map(f64::from);
        self.a.push(l, r);
        self.b.push(x, y);
        self.residual += (x - l).powi(2) + (y - r).powi(2);
        self.dot += l * x + r * y;
    }

    fn residual_rms(self, frames: usize) -> f64 {
        (self.residual / (2. * frames as f64)).sqrt()
    }

    fn correlation(self) -> Option<f64> {
        coefficient(self.dot * 0.5, self.a.energy(), self.b.energy())
    }

    fn delta(self, f: fn(Level) -> Option<f64>) -> Option<f64> {
        Some(f(self.b)? - f(self.a)?)
    }
}

/// Sample-accurate change in an arbitrary half-open interval. The gain is
/// a ratio of RMS levels, not an estimate of a filter transfer function.
pub fn compare_window(
    a: Stereo<'_>,
    b: Stereo<'_>,
    rate: u32,
    span: Range<usize>,
) -> anyhow::Result<Value> {
    super::check_stereo(a.0, a.1, rate)?;
    super::check_stereo(b.0, b.1, rate)?;
    anyhow::ensure!(a.0.len() == b.0.len(), "comparison requires equal lengths");
    anyhow::ensure!(
        span.start < span.end && span.end <= a.0.len(),
        "window {}..{} is outside {} frames at {rate} Hz",
        span.start,
        span.end,
        a.0.len()
    );
    pair_report(Pair::measure(a, b, span.clone()), rate, span, None)
}

pub(super) fn pair_report(
    pair: Pair,
    rate: u32,
    span: Range<usize>,
    gain_gate_dbfs: Option<f64>,
) -> anyhow::Result<Value> {
    anyhow::ensure!(
        pair.residual.is_finite(),
        "comparison requires finite samples"
    );
    let level = |e: f64| db((e / span.len() as f64).sqrt());
    // Gate the measured component on each side. A loud mid cannot provide
    // support for the side ratio, or vice versa. Keep absolute levels intact.
    let minimum = gain_gate_dbfs.map_or(0., |gate| span.len() as f64 * 10f64.powf(gate / 10.));
    let supported = |x: f64, y: f64| x >= minimum && y >= minimum;
    let gain = |x: f64, y: f64| {
        if supported(x, y) {
            db((y / x).sqrt())
        } else {
            None
        }
    };
    let correlation = if supported(pair.a.energy(), pair.b.energy()) {
        pair.correlation()
    } else {
        None
    };
    let summary = |l: Level| {
        json!({
            "rms_dbfs": level(l.energy()), "peak_dbfs": db(l.peak),
            "left_dbfs":level(l.left), "right_dbfs":level(l.right),
            "mid_dbfs":level(l.mid),"side_dbfs":level(l.side),
            "width":l.width(), "mono_loss_db":l.mono_loss(),"mono_null":l.mono_null()
        })
    };
    let delta = pair.residual_rms(span.len());
    Ok(json!({
        "start_frame":span.start, "end_frame":span.end, "frames":span.len(),
        "start_s":span.start as f64 / f64::from(rate), "end_s":span.end as f64 / f64::from(rate),
        "gain_db":gain(pair.a.energy(),pair.b.energy()),
        "left_gain_db":gain(pair.a.left,pair.b.left),"right_gain_db":gain(pair.a.right,pair.b.right),
        "mid_gain_db":gain(pair.a.mid,pair.b.mid),"side_gain_db":gain(pair.a.side,pair.b.side),
        "difference_rms":delta,"difference_dbfs":db(delta),"correlation":correlation,
        "a":summary(pair.a), "b":summary(pair.b)
    }))
}

#[derive(Default)]
struct Worst {
    span: Range<usize>,
    delta: f64,
}

impl Worst {
    fn update(&mut self, span: &Range<usize>, delta: f64) -> bool {
        if delta.abs() > self.delta.abs() {
            self.span = span.clone();
            self.delta = delta;
            return true;
        }
        false
    }

    fn report(&self, grid: Grid, key: &str) -> Option<Value> {
        (self.delta.abs() > 1e-12).then(|| {
            json!({
                "start_s":grid.sec(self.span.start),"end_s":grid.sec(self.span.end),
                (key):self.delta
            })
        })
    }
}

// A last partial block has only its actual weight. Equivalent to percentiles
// over all active frames without expanding 100 ms measurements per sample.
fn percentiles(levels: &mut [(f64, usize)], frames: usize) -> (Option<f64>, Option<f64>) {
    if frames == 0 {
        return (None, None);
    }
    levels.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let at = |mut index: usize| {
        for &(level, count) in levels.iter() {
            if index < count {
                return level;
            }
            index -= count;
        }
        unreachable!()
    };
    let percentile = |p: f64| {
        let index = (frames - 1) as f64 * p;
        let lo = at(index as usize);
        lo + index.fract() * (at(index.ceil() as usize) - lo)
    };
    (
        Some(percentile(0.5)),
        Some(percentile(0.9) - percentile(0.1)),
    )
}

/// Compare unaligned, unnormalized inputs on the same time grid. Signed values
/// always mean B minus A. Amplitude ratios in silence have no finite dB value.
pub(super) fn changes(a: Stereo<'_>, b: Stereo<'_>, rate: u32) -> Value {
    let grid = Grid::new(a.0.len(), rate);
    let mut levels = Vec::with_capacity(grid.frames.div_ceil(grid.step));
    let (mut gained, mut lost, mut joint) = (0, 0, 0);
    let mut level = Worst::default();
    let mut peak = Worst::default();
    let mut crest = Worst::default();
    let mut width = Worst::default();
    let mut pan = Worst::default();
    let mut residual = Worst::default();
    let mut residual_correlation = None;
    let timeline = grid.scan(
        |span| Pair::measure(a, b, span),
        |span, pair| {
            let n = span.len();
            if residual.update(&span, pair.residual_rms(n)) {
                residual_correlation = pair.correlation();
            }
            let x = pair.a.rms(n);
            let y = pair.b.rms(n);
            match (x >= GATE, y >= GATE) {
                (true, false) => lost += n,
                (false, true) => gained += n,
                (false, false) => {}
                (true, true) => {
                    joint += n;
                    let gain = db(y / x).unwrap();
                    let peak_gain = db(pair.b.peak / pair.a.peak).unwrap();
                    levels.push((gain, n));
                    level.update(&span, gain);
                    peak.update(&span, peak_gain);
                    crest.update(&span, peak_gain - gain);
                    width.update(&span, pair.delta(Level::width).unwrap());
                    pan.update(&span, pair.delta(Level::pan).unwrap());
                }
            }
        },
        |span, pair| {
            json!({
                "start_s":grid.sec(span.start),"end_s":grid.sec(span.end),
                "level_delta_db":db((pair.b.energy()/pair.a.energy()).sqrt()),
                "peak_delta_db":db(pair.b.peak/pair.a.peak),
                "width_delta":pair.delta(Level::width),"pan_delta":pair.delta(Level::pan),
                "residual_dbfs":db(pair.residual_rms(span.len()))
            })
        },
    );
    let (median, spread) = percentiles(&mut levels, joint);
    json!({
        "window_ms":1000.*grid.sec(grid.step),"gate_dbfs":db(GATE),
        "joint_active_s":grid.sec(joint),"gained_audio_s":grid.sec(gained),"lost_audio_s":grid.sec(lost),
        "typical_level_db":median,"level_spread_db":spread,
        "worst_level":level.report(grid,"delta_db"),"worst_peak":peak.report(grid,"delta_db"),
        "worst_crest":crest.report(grid,"delta_db"),"worst_width":width.report(grid,"delta"),
        "worst_pan":pan.report(grid,"delta"),
        "worst_residual":(residual.delta>0.).then(||json!({
            "start_s":grid.sec(residual.span.start),"end_s":grid.sec(residual.span.end),
            "rms_dbfs":db(residual.delta),"correlation":residual_correlation
        })),
        "timeline":timeline
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 8_000;
    const N: usize = RATE as usize / 10;

    fn near(x: &Value, y: f64) {
        let x = x.as_f64().expect("numeric measurement");
        assert!((x - y).abs() < 1e-9, "{x} != {y}");
    }

    #[test]
    fn history_exposes_exact_loudness_stereo_phase_and_endpoints() {
        let rate = 44100;
        let l = (0..88201)
            .map(|i| (i as f64 * std::f64::consts::TAU * 1000. / rate as f64).sin() as f32 * 0.5)
            .collect::<Vec<_>>();
        let mut r = l.clone();
        r[44100..].iter_mut().for_each(|s| *s = -*s);
        r[88200] = 1.5;
        let h = meter_history(&l, &r, rate).unwrap();
        let rows = h["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 41);
        assert!(rows[6]["momentary_lufs"].is_null());
        assert!(rows[7]["momentary_lufs"].is_number());
        near(&rows[7]["correlation"], 1.);
        near(&rows[7]["width"], 0.);
        near(&rows[25]["correlation"], -1.);
        near(&rows[25]["width"], 1.);
        assert_eq!(rows[25]["mono_null"], true);
        assert!(rows[40]["correlation"].is_null());
        near(&rows[40]["peak_dbfs"], 20. * 1.5_f64.log10());
        let integrated = super::super::analyze(&l, &r, rate).unwrap();
        near(
            &rows[40]["momentary_lufs"],
            integrated["momentary_lufs"].as_f64().unwrap(),
        );
        let quiet = meter_history(&vec![0.; 44100], &vec![0.; 44100], rate).unwrap();
        assert!(quiet["loudest_momentary"].is_null());
    }

    #[test]
    fn silence_has_no_events_or_spurious_mono_null() {
        let z = &[0.];
        let d = profile(z, z, RATE);
        assert_eq!(d["timeline"].as_array().unwrap().len(), 1);
        assert_eq!(d["warnings"][0]["code"], "SILENCE");
        assert_eq!(d["mono_null"], false);
        for k in [
            "onset_s",
            "active_end_s",
            "max_step",
            "loudest",
            "mono_loss_db",
            "worst_mono",
        ] {
            assert!(d.get(k).unwrap().is_null(), "{k}");
        }
        near(&d["longest_quiet"]["duration_s"], 1. / 8000.);
        let c = changes((z, z), (z, z), RATE);
        for k in ["typical_level_db", "level_spread_db", "worst_residual"] {
            assert!(c.get(k).unwrap().is_null(), "{k}");
        }
        assert!(c["timeline"][0]["level_delta_db"].is_null());

        let quiet = &[0.0001; 20];
        let d = profile(quiet, quiet, RATE);
        assert_eq!(d["warnings"][0]["code"], "BELOW_GATE");
        assert!(d["onset_s"].is_null());
        assert!(d["loudest"]["rms_dbfs"].is_number());
    }

    #[test]
    fn events_cross_boundaries_and_retain_channel_frame_and_sign() {
        let mut l = [0.; N * 2];
        let mut r = l;
        l[10] = 1.;
        r[11] = 0.25;
        r[N - 1] = -0.75;
        r[N] = 1.25;
        r[N + 1] = -0.5;
        l[2 * N - 20] = -1.;
        let d = profile(&l, &r, RATE);
        near(&d["onset_s"], 10. / 8000.);
        near(&d["active_end_s"], (2 * N - 19) as f64 / 8000.);
        near(&d["leading_quiet_s"], 10. / 8000.);
        near(&d["trailing_quiet_s"], 19. / 8000.);
        near(&d["longest_quiet"]["start_s"], 12. / 8000.);
        near(&d["longest_quiet"]["end_s"], 799. / 8000.);
        near(&d["loudest"]["start_s"], 0.1);
        assert_eq!(d["first_clip"]["frame"], 10);
        assert_eq!(d["first_clip"]["channel"], "L");
        assert_eq!(d["last_clip"]["value"], -1.);
        assert_eq!(d["max_step"]["channel"], "R");
        assert_eq!(d["max_step"]["frame"], N);
        near(&d["max_step"]["at_s"], 0.1);
        near(&d["max_step"]["delta"], 2.);
        assert_eq!(d["warnings"][0]["samples"], 3);
        assert_eq!(d["warnings"][0]["over_samples"], 1);
    }

    #[test]
    fn mono_loss_and_local_null_have_defined_units() {
        let l: Vec<f32> = (0..N * 10)
            .map(|i| if i % 2 == 0 { 0.5 } else { -0.5 })
            .collect();
        let mut r = l.clone();
        for x in &mut r[3 * N..4 * N] {
            *x = -*x;
        }
        let d = profile(&l, &r, RATE);
        near(&d["mono_loss_db"], -10. * 0.9_f64.log10());
        assert_eq!(d["mono_null"], false);
        let w = &d["worst_mono"];
        near(&w["start_s"], 0.3);
        near(&w["end_s"], 0.4);
        assert_eq!(w["mono_null"], true);
        assert!(w["loss_db"].is_null());
        near(&w["correlation"], -1.);
        assert_eq!(d["warnings"][0]["code"], "MONO_NULL");
        near(&d["warnings"][0]["null_s"], 0.1);

        let d = profile(&[0.5; N], &[-0.25; N], RATE);
        near(&d["mono_loss_db"], 10.);
        near(&d["balance_db"], db(0.5).unwrap());
        assert!(d["worst_mono"]["correlation"].is_null());
        assert_eq!(d["warnings"][0]["code"], "MONO_LOSS");
        let d = profile(&[0.5; N], &[-0.5; N], RATE);
        assert_eq!(d["mono_null"], true);
        assert!(d["mono_loss_db"].is_null());
        let d = profile(&l, &l, RATE);
        near(&d["mono_loss_db"], 0.);
        assert!(d["worst_mono"].is_null());
        assert_eq!(d["warnings"], json!([]));
    }

    #[test]
    fn steady_gain_and_brief_crest_change_are_separable() {
        let a = [0.25; N * 16];
        let mut b = [0.125; N * 16];
        let d = changes((&a, &a), (&b, &b), RATE);
        near(&d["typical_level_db"], db(0.5).unwrap());
        near(&d["level_spread_db"], 0.);
        near(&d["worst_level"]["delta_db"], db(0.5).unwrap());
        assert!(d["worst_crest"].is_null());
        assert!(d["worst_width"].is_null());

        b[7 * N + 2] = 1.;
        let d = changes((&a, &a), (&b, &b), RATE);
        near(&d["typical_level_db"], db(0.5).unwrap());
        near(&d["level_spread_db"], 0.);
        near(&d["worst_peak"]["delta_db"], db(4.).unwrap());
        near(&d["worst_crest"]["start_s"], 0.7);
        near(
            &d["worst_crest"]["delta_db"],
            db(8. / (1. + 63. / N as f64).sqrt()).unwrap(),
        );
        near(&d["worst_residual"]["start_s"], 0.7);
    }

    #[test]
    fn stereo_moves_and_polarity_changes_survive_equal_levels() {
        let l = &[0.25; N];
        let r = &[-0.25; N];
        let z = &[0.; N];
        let d = profile(l, z, RATE);
        assert_eq!(d["warnings"][0]["code"], "CHANNEL_SILENT");
        assert_eq!(d["warnings"][0]["channel"], "R");
        assert!(d["balance_db"].is_null());
        let swap = changes((l, z), (z, l), RATE);
        near(&swap["worst_pan"]["delta"], 2.);
        assert!(swap["worst_width"].is_null());
        assert!(swap["worst_level"].is_null());
        let invert = changes((l, l), (r, r), RATE);
        near(&invert["worst_residual"]["correlation"], -1.);
        near(&invert["worst_residual"]["rms_dbfs"], db(0.5).unwrap());
        assert!(invert["worst_width"].is_null());
        let side = changes((l, l), (l, r), RATE);
        near(&side["worst_width"]["delta"], 1.);
        near(&side["worst_residual"]["correlation"], 0.);
    }

    #[test]
    fn added_and_removed_audio_are_distinct_from_finite_level_changes() {
        let mut a = [0.; 3 * N];
        let mut b = a;
        a[..N].fill(0.1);
        b[N..].fill(0.25);
        let d = changes((&a, &a), (&b, &b), RATE);
        near(&d["joint_active_s"], 0.);
        near(&d["gained_audio_s"], 0.2);
        near(&d["lost_audio_s"], 0.1);
        assert!(d["worst_level"].is_null());
        assert!(d["typical_level_db"].is_null());
        near(&d["worst_residual"]["start_s"], 0.1);
        assert!(d["worst_residual"]["correlation"].is_null());
    }

    #[test]
    fn very_short_final_block_has_only_its_actual_weight() {
        let a = [0.125; N + 1];
        let mut b = a;
        b[N] = 0.875;
        let d = changes((&a, &a), (&b, &b), RATE);
        near(&d["typical_level_db"], 0.);
        near(&d["level_spread_db"], 0.);
        near(&d["worst_level"]["delta_db"], db(7.).unwrap());
        near(&d["worst_level"]["start_s"], 0.1);
        near(&d["worst_level"]["end_s"], 0.1 + 1. / 8000.);
        near(
            &profile(&b, &b, RATE)["loudest"]["rms_dbfs"],
            db(0.875).unwrap(),
        );
        let (median, spread) = percentiles(&mut [(3., 5), (-1., 5)], 10);
        assert_eq!(median, Some(1.));
        assert_eq!(spread, Some(4.));
    }

    #[test]
    fn grids_cover_every_frame_and_preserve_measured_energy() {
        for frames in [3, 7, 8, 17, 800, 801, 7999, 81111] {
            let rate = 8_007;
            let x: Vec<f32> = (0..frames).map(|i| (i % 17 + 1) as f32 / 32.).collect();
            let y: Vec<f32> = x.iter().map(|v| v * 0.25).collect();
            let p = profile(&x, &x, rate);
            let c = changes((&x, &x), (&y, &y), rate);
            let bins = p["timeline"].as_array().unwrap();
            assert_eq!(bins.len(), SLICES.min(frames));
            assert_eq!(bins.len(), c["timeline"].as_array().unwrap().len());
            let mut pos = 0;
            for (j, bin) in bins.iter().enumerate() {
                let until = (j + 1) * frames / bins.len();
                let part = &x[pos..until];
                let energy = part.iter().map(|&s| f64::from(s).powi(2)).sum::<f64>();
                let rms = (energy / part.len() as f64).sqrt();
                near(&bin["start_s"], pos as f64 / f64::from(rate));
                near(&bin["end_s"], until as f64 / f64::from(rate));
                near(&bin["rms_dbfs"], db(rms).unwrap());
                near(&c["timeline"][j]["level_delta_db"], db(0.25).unwrap());
                near(&c["timeline"][j]["residual_dbfs"], db(0.75 * rms).unwrap());
                pos = until;
            }
            assert_eq!(pos, frames);
            near(&c["joint_active_s"], frames as f64 / f64::from(rate));
        }
    }

    #[test]
    fn finite_extreme_samples_do_not_overflow_steps_or_cancellation() {
        let x = &[f32::MAX, -f32::MAX];
        let y = &[-f32::MAX, f32::MAX];
        let z = &[f32::from_bits(1), -f32::from_bits(1)];
        let d = profile(x, y, RATE);
        near(&d["max_step"]["delta"], 2. * f64::from(f32::MAX));
        assert_eq!(d["mono_null"], true);
        let c = changes((x, y), (z, z), RATE);
        assert!(c["timeline"][0]["level_delta_db"].is_number());
        assert!(c["worst_residual"]["rms_dbfs"].is_number());
    }
}
