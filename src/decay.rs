//! Finite-capture energy decay and separated peak events.
use crate::audio::{self, Audio};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::fmt::Write;

const DROPS: [u32; 7] = [6, 12, 20, 30, 40, 60, 80];
const MAX_EVENTS: usize = 16;
const MAX_PERIODS: usize = 1024;

fn db(power: f64) -> Option<f64> {
    (power > 0.).then(|| 10. * power.log10())
}

fn power(l: f32, r: f32) -> f64 {
    (f64::from(l).powi(2) + f64::from(r).powi(2)) * 0.5
}

fn amplitude(l: f32, r: f32) -> f64 {
    f64::from(l.abs().max(r.abs()))
}

#[derive(Default)]
struct Sum {
    value: f64,
    correction: f64,
}

impl Sum {
    fn add(&mut self, value: f64) {
        let y = value - self.correction;
        let t = self.value + y;
        self.correction = (t - self.value) - y;
        self.value = t;
    }
}

/// A crossing exists only if there is a captured sample on the low side.
/// Working backwards avoids subtracting almost equal full-scale powers.
fn crossings(a: &Audio, total: f64, onset: usize) -> Value {
    let thresholds = DROPS.map(|d| total * 10f64.powf(-f64::from(d) / 10.));
    let mut result = json!({});
    for drop in DROPS {
        result[format!("db{drop}")] = Value::Null;
    }
    if total == 0. {
        return result;
    }
    let rate = f64::from(a.rate);
    let mut remaining = Sum::default();
    let mut next = DROPS.len();
    for i in (onset..a.frames()).rev() {
        let after = remaining.value;
        remaining.add(power(a.left[i], a.right[i]));
        while next > 0 && remaining.value > thresholds[next - 1] {
            next -= 1;
            let frame = i + 1;
            if frame < a.frames() {
                let elapsed = (frame - onset) as f64 / rate;
                result[format!("db{}", DROPS[next])] = json!({
                    "frame":frame,"time_s":frame as f64 / rate,
                    "elapsed_s":elapsed,"elapsed_ms":elapsed * 1000.,
                    "remaining_db":db(after / total),
                });
            }
        }
        if next == 0 {
            break;
        }
    }
    result
}

#[derive(Clone, Copy)]
struct Peak {
    frame: usize,
    level: f64,
}

#[derive(Default)]
struct Events {
    count: usize,
    first: usize,
    last: usize,
    min_gap: usize,
    max_gap: usize,
    strongest: Vec<Peak>,
}

impl Events {
    fn push(&mut self, p: Peak) {
        if self.count == 0 {
            self.first = p.frame;
            self.min_gap = usize::MAX;
        } else {
            let gap = p.frame - self.last;
            self.min_gap = self.min_gap.min(gap);
            self.max_gap = self.max_gap.max(gap);
        }
        self.last = p.frame;
        self.count += 1;
        // Keep the earliest peaks on ties. The result is time-sorted later.
        let pos = self.strongest.partition_point(|q| q.level >= p.level);
        if pos < MAX_EVENTS {
            if self.strongest.len() == MAX_EVENTS {
                self.strongest.pop();
            }
            self.strongest.insert(pos, p);
        }
    }

    fn rows(&self, a: &Audio, onset: usize, peak: f64) -> Vec<Value> {
        let rate = f64::from(a.rate);
        self.strongest
            .iter()
            .map(|p| {
                let i = p.frame;
                let (l, r) = (a.left[i], a.right[i]);
                let channel = if l.abs() == r.abs() {
                    "both"
                } else if l.abs() > r.abs() {
                    "L"
                } else {
                    "R"
                };
                json!({
                    "frame":i, "time_s":i as f64 / rate,
                    "elapsed_ms":(i - onset) as f64 * 1000. / rate,
                    "channel":channel, "left":l, "right":r,
                    "peak_dbfs":20. * p.level.log10(),
                    "relative_db":20. * (p.level / peak).log10(),
                })
            })
            .collect()
    }
}

/// Track the strongest sample of each burst. The minimum of a rolling peak
/// envelope rejects ordinary zero crossings, and a 2x rise requires a new
/// attack. This also avoids counting a long monotonically falling tail twice.
fn events(a: &Audio, peak: f64, hold: usize) -> Events {
    let gate = peak * 1e-4;
    let mut recent = VecDeque::<Peak>::with_capacity(hold + 1);
    let mut out = Events::default();
    let mut current = Peak {
        frame: 0,
        level: 0.,
    };
    let mut valley = 0f64;
    for (frame, (&l, &r)) in a.left.iter().zip(&a.right).enumerate() {
        let level = amplitude(l, r);
        while recent.front().is_some_and(|p| frame - p.frame >= hold) {
            recent.pop_front();
        }
        valley = valley.min(recent.front().map_or(0., |p| p.level));
        let p = Peak { frame, level };
        if level >= gate {
            if current.level > 0. && valley * 2. <= level.min(current.level) {
                out.push(current);
                current = p;
                valley = level;
            } else if level > current.level {
                current = p;
                valley = level;
            }
        }
        while recent.back().is_some_and(|q| q.level <= level) {
            recent.pop_back();
        }
        if level > 0. {
            recent.push_back(p);
        }
    }
    if current.level > 0. {
        out.push(current);
    }
    out.strongest.sort_unstable_by_key(|p| p.frame);
    out
}

/// Check all intervals, even when the event list is limited to the strongest peaks.
fn spacing(events: &Events) -> Option<f64> {
    if events.count < 3 {
        return None;
    }
    let mean = (events.last - events.first) as f64 / (events.count - 1) as f64;
    let tolerance = (0.01 * mean).max(1.);
    (events.min_gap as f64 >= mean - tolerance && events.max_gap as f64 <= mean + tolerance)
        .then_some(mean)
}

fn window_energy(a: &Audio, start: usize, end: usize) -> f64 {
    a.left[start..end]
        .iter()
        .zip(&a.right[start..end])
        .map(|(&l, &r)| power(l, r))
        .sum()
}

/// Measure the observed stereo tail without estimating any unrecorded signal.
pub fn measure(a: &Audio) -> Result<Value> {
    audio::check_rate(a.rate)?;
    let n = a.frames();
    ensure!(
        n > 0 && n == a.right.len(),
        "expected nonempty stereo audio"
    );
    let mut sum = Sum::default();
    let mut peak = 0f64;
    let mut peak_frame = None;
    let mut first = None;
    let mut last = None;
    for (i, (&l, &r)) in a.left.iter().zip(&a.right).enumerate() {
        ensure!(
            l.is_finite() && r.is_finite(),
            "non-finite sample at frame {i}"
        );
        let level = amplitude(l, r);
        if level > 0. {
            first.get_or_insert(i);
            last = Some(i);
        }
        if level > peak {
            peak = level;
            peak_frame = Some(i);
        }
        sum.add(power(l, r));
    }
    let total = sum.value;
    let rate = f64::from(a.rate);
    let seconds = |i: usize| i as f64 / rate;
    let silent = peak == 0.;
    let active = |i: usize| amplitude(a.left[i], a.right[i]) >= peak * 1e-5;
    let onset = first.and_then(|i| (i..n).find(|&index| active(index)));
    let end = last.and_then(|i| (0..=i).rev().find(|&index| active(index)));
    let leading = onset.unwrap_or(n);
    let trailing = end.map_or(n, |i| n - 1 - i);
    let hold = (rate * 0.001).round() as usize;
    let peaks = if silent {
        Events::default()
    } else {
        events(a, peak, hold)
    };
    let interval = spacing(&peaks);
    let width = (n / 4).max(1).min((rate * 0.05).round() as usize);
    let tail = window_energy(a, n - width, n);
    let before = window_energy(a, n.saturating_sub(2 * width), n - width);
    let relative = if silent { None } else { db(tail / total) };
    let change = if before > 0. { db(tail / before) } else { None };
    let active_end = !silent && trailing < hold;
    // A quiet but persistent floor can dominate a long capture even below
    // the activity gate. Reject isolated late impulses using crest factor.
    let tail_peak = a.left[n - width..]
        .iter()
        .zip(&a.right[n - width..])
        .map(|(&l, &r)| power(l, r))
        .fold(0f64, f64::max);
    let steady = width >= hold * 5
        && change.is_some_and(|d| d.abs() <= 3.)
        && tail_peak * width as f64 <= 100. * tail;
    let floor_risk = steady && tail * n as f64 / width as f64 >= 1e-8 * total;
    let mut warnings = vec![];
    if silent {
        warnings.push("silent");
    } else {
        if n - leading < hold * 20 {
            warnings.push("short_capture");
        }
        if active_end {
            warnings.push("active_at_end");
        }
        if steady && (active_end || floor_risk) {
            warnings.push("steady_tail_possible_noise");
        }
        if floor_risk || relative.is_some_and(|d| d >= -80.) {
            warnings.push("late_crossings_sensitive_to_capture");
        }
        if let Some(spacing) = interval
            && ((n - 1 - peaks.last) as f64) < spacing
        {
            warnings.push("possible_next_event_outside_capture");
        }
        if peaks.count > MAX_EVENTS {
            warnings.push("events_limited");
        }
    }
    Ok(json!({
        "sample_rate":a.rate, "frames":n, "seconds":seconds(n), "silent":silent,
        "peak_dbfs":db(peak * peak), "peak_frame":peak_frame, "total_energy":total,
        "activity_gate_dbfs":db(peak * peak * 1e-10),
        "onset_frame":onset,"onset_s":onset.map(seconds),
        "last_active_frame":end,"last_active_s":end.map(seconds),
        "leading_quiet_s":seconds(leading),"trailing_quiet_s":seconds(trailing),
        "leading_silence_frames":first.unwrap_or(n),
        "trailing_silence_frames":last.map_or(n,|i|n - 1 - i),
        "crossings":crossings(a,total,leading),
        "event_count":peaks.count,"events":peaks.rows(a,leading,peak),
        "event_hold_frames":hold,"event_gate_dbfs":db(peak * peak * 1e-8),
        "regular_spacing_frames":interval,"regular_spacing_ms":interval.map(|d|1000. * d / rate),
        "tail":{"window_frames":width,"start_s":seconds(n-width),
                "rms_dbfs":db(tail / width as f64),"energy_db":relative,
                "change_db":change,"steady":steady},
        "warnings":warnings,
        "note":"Finite recording. Energy crossings use the captured stereo tail. Events are separated peaks.",
    }))
}

/// Analyze successive half-open intervals, independent of detected attacks.
/// The final incomplete interval includes only recorded frames.
pub fn periods(a: &Audio, period_ms: f64, start_ms: f64, result: &mut Value) -> Result<()> {
    let rate = f64::from(a.rate);
    ensure!(
        period_ms.is_finite() && period_ms >= 1000. / rate,
        "--period-ms must span at least one sample at {} Hz",
        a.rate
    );
    ensure!(
        start_ms.is_finite() && start_ms >= 0.,
        "--start-ms must be finite and nonnegative"
    );
    // Recompute each boundary from the original clock. Multiplying a rounded
    // single-period frame count would drift even at ordinary musical tempos.
    let boundary = |i: usize| {
        let position = (i as f64).mul_add(period_ms, start_ms) * rate / 1000.;
        // Ties go to the later frame. Allow for the rounding of the input
        // decimals and conversion so a one-frame step starting halfway
        // between samples cannot alternate between two and zero frames.
        (position + 4. * f64::EPSILON * position).round() as usize
    };
    let frames = a.frames();
    let mut start = boundary(0);
    ensure!(start < frames, "--start-ms must be within the recording");
    ensure!(
        boundary(MAX_PERIODS) >= frames,
        "more than {MAX_PERIODS} periods. Increase --period-ms or --start-ms"
    );
    let mut rows = Vec::new();
    let mut previous: Option<f64> = None;
    while start < frames {
        let next = boundary(rows.len() + 1);
        let end = next.min(frames);
        let partial = next > frames;
        let mut row =
            crate::lab::period_metrics(&a.left[start..end], &a.right[start..end], a.rate)?;
        let peak = row["peak_frame"].as_u64().map(|i| i as usize + start);
        let rms = row["rms_dbfs"].as_f64();
        // A clipped final interval may exclude the repeat itself. Omit its
        // level change to avoid implying a change in the feedback setting.
        let step = rms.zip(previous).filter(|_| !partial).map(|(x, p)| x - p);
        row["peak_frame"] = json!(peak);
        row["peak_ms"] = json!(peak.map(|i| i as f64 * 1000. / rate));
        row["start_frame"] = json!(start);
        row["end_frame"] = json!(end);
        row["start_s"] = json!(start as f64 / rate);
        row["end_s"] = json!(end as f64 / rate);
        row["partial"] = json!(partial);
        row["step_db"] = json!(step);
        rows.push(row);
        previous = rms;
        start = end;
    }
    result["period_ms"] = json!(period_ms);
    result["start_ms"] = json!(start_ms);
    result["period_count"] = json!(rows.len());
    result["periods"] = Value::Array(rows);
    Ok(())
}

pub fn summary(v: &Value) -> String {
    use crate::text::decimal as number;
    let mut text = format!(
        "{} frames at {} Hz  {} s",
        v["frames"],
        v["sample_rate"],
        number(&v["seconds"], 4)
    );
    if let Some(room) = v.get("rt60") {
        let _ = write!(
            text,
            "\nArrival at −80 dB relative to each peak   L {} ms   R {} ms\nRT60 (seconds)      T20      T30",
            number(&room["left"]["ms"], 4),
            number(&room["right"]["ms"], 4)
        );
        let mut missing = false;
        let mut row = |label: String, fit: &Value| {
            missing |= fit["t20_seconds"].is_null() || fit["t30_seconds"].is_null();
            let _ = write!(
                text,
                "\n{label:<14} {:>8} {:>8}",
                number(&fit["t20_seconds"], 4),
                number(&fit["t30_seconds"], 4)
            );
        };
        row("Broadband".into(), &room["broadband"]);
        for band in room["bands"].as_array().unwrap() {
            row(format!("{} Hz", band["hz"]), band);
        }
        if missing {
            text.push_str("\nMissing fit? Check the impulse length and noise floor.");
        }
    } else if let Some(rows) = v["periods"].as_array() {
        if v["silent"] == true {
            text.push_str("  silent");
        } else {
            let _ = write!(
                text,
                "  -60 dB {} ms from onset",
                number(&v["crossings"]["db60"]["elapsed_ms"], 3)
            );
        }
        let _ = write!(
            text,
            "\n{} periods of {} ms   dBFS levels   step, crest and R-L in dB",
            rows.len(),
            number(&v["period_ms"], 4)
        );
        text.push_str(
            "\n  #   start ms     RMS    step    peak   crest     R-L  centroid Hz    peak ms",
        );
        for (i, row) in rows.iter().enumerate().take(8) {
            let balance = if row["balance_db"].is_number() {
                number(&row["balance_db"], 2)
            } else {
                row["side"].as_str().unwrap_or("–").to_string()
            };
            let _ = write!(
                text,
                "\n{i:>3} {:>10.3} {:>7} {:>7} {:>7} {:>7} {:>7} {:>12} {:>10}",
                row["start_s"].as_f64().unwrap_or_default() * 1000.,
                number(&row["rms_dbfs"], 2),
                number(&row["step_db"], 2),
                number(&row["peak_dbfs"], 2),
                number(&row["crest_db"], 2),
                balance,
                number(&row["centroid_hz"], 1),
                number(&row["peak_ms"], 3)
            );
        }
        if rows.len() > 8 {
            let _ = write!(
                text,
                "\n{} more periods (--fields periods.8 for the next)",
                rows.len() - 8
            );
        }
        if rows.last().is_some_and(|r| r["partial"] == true) {
            let _ = write!(text, "\nPeriod {} is partial", rows.len() - 1);
        }
        if v["warnings"]
            .as_array()
            .is_some_and(|w| w.iter().any(|x| x == "active_at_end"))
        {
            text.push_str("\nSignal active at recording end");
        }
        return text;
    } else if v["silent"] == true {
        text.push_str("  silent, no crossings or events");
        return text;
    } else {
        let _ = write!(
            text,
            "  peak {} dBFS\nActive {}–{} s  trailing quiet {} s\nRemaining energy, ms from onset",
            number(&v["peak_dbfs"], 2),
            number(&v["onset_s"], 6),
            number(&v["last_active_s"], 6),
            number(&v["trailing_quiet_s"], 4)
        );
        for drop in DROPS {
            let _ = write!(
                text,
                "  -{drop}dB {}",
                number(&v["crossings"][format!("db{drop}")]["elapsed_ms"], 3)
            );
        }
        let _ = write!(text, "\n{} events", v["event_count"]);
        if v["regular_spacing_ms"].is_number() {
            let _ = write!(text, "  spacing {} ms", number(&v["regular_spacing_ms"], 4));
        }
        text.push_str("  (s, channel, dBFS)");
        for row in v["events"].as_array().into_iter().flatten().take(8) {
            let _ = write!(
                text,
                "  {} {} {}",
                number(&row["time_s"], 6),
                row["channel"].as_str().unwrap_or("?"),
                number(&row["peak_dbfs"], 1)
            );
        }
        if v["event_count"].as_u64().unwrap_or(0) > 8 {
            text.push_str("  …");
        }
    }
    if let Some(w) = v["warnings"].as_array()
        && !w.is_empty()
    {
        text.push_str("\nWarnings  ");
        text.push_str(
            &w.iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", "),
        );
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zeros(rate: u32, n: usize) -> Audio {
        Audio {
            rate,
            left: vec![0.; n],
            right: vec![0.; n],
        }
    }

    fn near(v: &Value, expected: f64, tolerance: f64) {
        let x = v.as_f64().expect("expected a number");
        assert!(
            (x - expected).abs() <= tolerance,
            "{x} differs from {expected}"
        );
    }

    fn warned(report: &Value, code: &str) -> bool {
        report["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x == code)
    }

    #[test]
    fn exponential_matches_finite_geometric_sum_across_rates() {
        for rate in [8000, 44100, 48000, 96000, 192000] {
            let n = (rate as f64 * 0.315) as usize;
            let mut a = zeros(rate, n);
            let q = (-1. / (0.012345 * f64::from(rate))).exp();
            for i in 0..n {
                let x = q.powf(i as f64 * 0.5) as f32;
                a.left[i] = x;
                a.right[i] = -x;
            }
            let v = measure(&a).unwrap();
            let finite = q.powf(n as f64);
            let total = (1. - finite) / (1. - q);
            near(&v["total_energy"], total, total * 3e-8);
            assert_eq!(v["event_count"], 1);
            assert_eq!(v["events"][0]["channel"], "both");
            for d in DROPS {
                let row = &v["crossings"][format!("db{d}")];
                let threshold = 10f64.powf(-f64::from(d) / 10.);
                // Sum q^j from k to N-1, then divide by the full geometric sum.
                let k = ((threshold * (1. - finite) + finite).ln() / q.ln()).ceil();
                near(&row["frame"], k, 0.);
                near(&row["elapsed_s"], k / f64::from(rate), 1e-14);
                let remaining = (q.powf(k) - finite) / (1. - finite);
                near(&row["remaining_db"], 10. * remaining.log10(), 1e-6);
            }
        }
    }

    #[test]
    fn ping_pong_echoes_preserve_channel_timing_and_sign() {
        let (start, period, count) = (431, 1200, 14);
        let mut a = zeros(48000, start + period * count + 2400);
        for i in 0..count {
            let channel = if i % 2 == 0 {
                &mut a.left
            } else {
                &mut a.right
            };
            channel[start + i * period] = (-0.5f32).powi(i as i32);
        }
        let v = measure(&a).unwrap();
        assert_eq!(v["event_count"], count);
        assert_eq!(v["onset_frame"], start);
        assert_eq!(v["last_active_frame"], start + period * (count - 1));
        assert_eq!(v["regular_spacing_ms"], 25.);
        assert_eq!(v["events"][1]["right"], -0.5);
        assert_eq!(v["events"][1]["channel"], "R");
        assert_eq!(v["events"][2]["channel"], "L");
        assert_eq!(v["events"][1]["elapsed_ms"], 25.);
        near(&v["events"][5]["relative_db"], -30.10299956639812, 1e-12);
        near(
            &v["total_energy"],
            (1. - 0.25f64.powi(count as i32)) / 1.5,
            1e-15,
        );
        // A delay train drops in discrete steps immediately after each impulse.
        for (d, i) in [
            (6, 0),
            (12, 1),
            (20, 3),
            (30, 4),
            (40, 6),
            (60, 9),
            (80, 13),
        ] {
            let crossing = &v["crossings"][format!("db{d}")];
            assert_eq!(crossing["frame"], start + period * i + 1);
        }
        assert!(v["crossings"]["db80"]["remaining_db"].is_null());
        assert!(!warned(&v, "possible_next_event_outside_capture"));
        assert!(summary(&v).contains("spacing 25.0000 ms"));
    }

    #[test]
    fn exact_threshold_is_inclusive_and_tail_has_no_artificial_zero() {
        let mut a = zeros(48000, 4);
        a.left.copy_from_slice(&[9., 3., 3., 1.]);
        a.right.copy_from_slice(&a.left);
        let v = measure(&a).unwrap();
        assert_eq!(v["total_energy"], 100.);
        assert_eq!(v["crossings"]["db20"]["frame"], 3);
        assert_eq!(v["crossings"]["db20"]["remaining_db"], -20.);
        assert!(v["crossings"]["db30"].is_null());
        assert!(warned(&v, "active_at_end"));
        assert!(warned(&v, "short_capture"));
        assert!(warned(&v, "late_crossings_sensitive_to_capture"));
    }

    #[test]
    fn single_sample_or_silent_input() {
        for n in [1, 2, 113, 16000] {
            let mut a = zeros(8000, n);
            let v = measure(&a).unwrap();
            assert_eq!(v["silent"], true);
            assert_eq!(v["events"], json!([]));
            assert_eq!(v["leading_silence_frames"], n);
            assert_eq!(v["trailing_silence_frames"], n);
            assert!(v["onset_s"].is_null() && v["peak_dbfs"].is_null());
            assert!(summary(&v).contains("silent"));
            a.right[n - 1] = -1.;
            let v = measure(&a).unwrap();
            assert_eq!(v["events"][0]["frame"], n - 1);
            for d in DROPS {
                assert!(v["crossings"][format!("db{d}")].is_null());
            }
        }
    }

    #[test]
    fn activity_and_digital_silence_are_distinct() {
        let mut a = zeros(48000, 48000);
        a.left[21] = 1e-10;
        a.right[12000] = -0.5;
        a.left[36000] = 1e-9;
        let v = measure(&a).unwrap();
        assert_eq!(v["onset_s"], 0.25);
        assert_eq!(v["last_active_frame"], 12000);
        assert_eq!(v["leading_silence_frames"], 21);
        assert_eq!(v["trailing_silence_frames"], 11999);
        assert_eq!(v["crossings"]["db80"]["frame"], 12001);
        near(
            &v["crossings"]["db80"]["remaining_db"],
            -173.9794000867,
            1e-5,
        );
        assert_eq!(v["event_count"], 1);
        assert_eq!(v["events"][0]["channel"], "R");
    }

    #[test]
    fn stable_tail_flags_potential_noise_and_avoids_fake_events() {
        let mut a = zeros(48000, 16000);
        a.left[0] = 1.;
        for i in 1..a.frames() {
            a.right[i] = if i % 2 == 0 { 0.002 } else { -0.002 };
        }
        let v = measure(&a).unwrap();
        assert_eq!(v["event_count"], 1);
        assert_eq!(v["tail"]["steady"], true);
        assert_eq!(v["tail"]["change_db"], 0.);
        assert!(warned(&v, "steady_tail_possible_noise"));
        assert!(warned(&v, "active_at_end"));
        assert!(v["crossings"]["db60"].is_null());
    }

    #[test]
    fn long_quiet_floor_can_confuse_crossings_below_the_activity_gate() {
        let mut a = zeros(48000, 96000);
        a.left.fill(1e-6);
        a.left[0] = 1.;
        let v = measure(&a).unwrap();
        assert_eq!(v["last_active_frame"], 0);
        assert_eq!(v["trailing_silence_frames"], 0);
        assert!(v["crossings"]["db80"]["frame"].as_u64().unwrap() > 85000);
        assert!(warned(&v, "steady_tail_possible_noise"));
        assert!(warned(&v, "late_crossings_sensitive_to_capture"));
        assert!(!warned(&v, "active_at_end"));
    }

    #[test]
    fn nearby_lobes_coalesce_and_irregular_spacing_is_omitted() {
        let mut a = zeros(48000, 4800);
        for start in [31, 800, 3000] {
            a.left[start] = 0.25;
            a.left[start + 1] = -0.75;
            a.right[start + 15] = 0.5;
        }
        let v = measure(&a).unwrap();
        assert_eq!(v["event_count"], 3);
        assert_eq!(v["events"][0]["frame"], 32);
        assert!(v["regular_spacing_ms"].is_null());
    }

    #[test]
    fn dense_events_are_bounded_and_include_strongest_late_peak() {
        let mut a = zeros(48000, 24 * 2400);
        for i in 0..24 {
            a.left[i * 2400] = if i == 23 { 1. } else { 0.5 };
        }
        let v = measure(&a).unwrap();
        assert_eq!(v["event_count"], 24);
        assert_eq!(v["events"].as_array().unwrap().len(), MAX_EVENTS);
        assert_eq!(v["events"][MAX_EVENTS - 1]["frame"], 23 * 2400);
        assert_eq!(v["events"][MAX_EVENTS - 2]["frame"], 14 * 2400);
        assert_eq!(v["regular_spacing_ms"], 50.);
        assert!(warned(&v, "possible_next_event_outside_capture"));
        assert!(warned(&v, "events_limited"));
        assert!(summary(&v).len() < 900);
    }

    #[test]
    fn invalid_audio_fails_cleanly() {
        let mut a = zeros(48000, 16);
        for x in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            a.left[7] = x;
            assert!(measure(&a).is_err());
        }
        a.left[7] = 0.;
        a.right.pop();
        assert!(measure(&a).is_err());
        assert!(measure(&zeros(48000, 0)).is_err());
        assert!(measure(&zeros(0, 2)).is_err());
    }
}
