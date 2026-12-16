//! The traces and numeric --at queries use the same physical intervals.
use super::*;

fn envelope(
    fig: &mut Figure,
    top: f64,
    signal: &[f32],
    max: f64,
    title: &str,
    seconds: f64,
    style: (&str, bool),
) {
    let (color, last) = style;
    let y = Y {
        top,
        height: 128.,
        lo: -max,
        hi: max,
    };
    fig.chart_title(y, title);
    y.grid(fig, 2);
    fig.time(y, seconds, last);
    let mut path = String::new();
    let cols = (W as usize * 2).min(signal.len());
    for i in 0..cols {
        let range = i * signal.len() / cols..(i + 1) * signal.len() / cols;
        let (lo, hi) = signal[range]
            .iter()
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), &x| {
                (a.min(x), b.max(x))
            });
        let x = L + W * (i as f64 + 0.5) / cols as f64;
        let _ = write!(
            path,
            "M{x:.2} {:.2}V{:.2}",
            y.y(hi as f64) - 0.5,
            y.y(lo as f64) + 0.5
        );
    }
    let _ = write!(
        fig.0,
        r#"<path d="{path}" stroke="{color}" stroke-width="0.84" fill="none"/>"#
    );
}

fn trace(fig: &mut Figure, axis: Y, rows: &[Value], duration: f64, key: &str, color: &str) {
    let mut d = String::new();
    let mut previous = false;
    for row in rows {
        let Some(v) = row[key].as_f64().filter(|x| *x >= axis.lo) else {
            previous = false;
            continue;
        };
        let a = L + W * num(&row["start_s"]) / duration;
        let b = L + W * num(&row["end_s"]) / duration;
        let op = if previous { 'L' } else { 'M' };
        let y = axis.y(v);
        let _ = write!(d, "{op}{a:.2} {y:.2}H{b:.2}");
        previous = true;
    }
    if !d.is_empty() {
        let _ = write!(
            fig.0,
            r#"<path d="{d}" fill="none" stroke="{color}" stroke-width="1.85" stroke-linejoin="round"/>"#
        );
    }
}

fn precise(value: &Value, places: usize) -> String {
    value
        .as_f64()
        .map(|x| format!("{x:.places$}"))
        .unwrap_or_else(|| "–".into())
}

// Keep an absolute, shared linear scale for L/R even when both are tiny.
// One decimal place at normal listening levels. A signed power-of-ten
// grid below 0.1 keeps signal shape and the labels resolvable.
fn amplitude_scale(peak: f64) -> f64 {
    if peak <= 0. {
        return 1.;
    }
    let step = 10f64.powf(peak.log10().floor()).min(0.1);
    (peak / step).ceil() * step
}

// Fit the actual traces, including loudness which can exceed sample peak.
// Retain the traditional 12 dB grid for normal material. Increase tick
// spacing for wide dynamic range, with a maximum 126 dB span so an
// exponential decay or a stray subnormal cannot flatten the entire song.
fn history_axis(rows: &[Value]) -> Y {
    let mut low = f64::INFINITY;
    let mut high = f64::NEG_INFINITY;
    for row in rows {
        for key in ["peak_dbfs", "rms_dbfs", "momentary_lufs"] {
            if let Some(db) = row[key].as_f64() {
                low = low.min(db);
                high = high.max(db);
            }
        }
    }
    let hi = if !high.is_finite() {
        0.
    } else if high < -36. {
        (high / 6.).ceil() * 6. + 6.
    } else {
        (high / 6.).ceil().max(0.) * 6.
    };
    let tick = (((hi - low) / 7. / 6.).ceil() * 6.).clamp(12., 18.);
    Y {
        top: 517.,
        height: 220.,
        lo: hi - tick * 7.,
        hi,
    }
}

pub fn waveform(file: &Path, m: &Value, a: &Audio, dest: &Path) -> Result<()> {
    let secs = a.frames() as f64 / a.rate as f64;
    let mut fig = Figure::new(
        "Level and stereo history",
        &format!("{}   ·   {} Hz   ·   {:.4} s", label(file), a.rate, secs),
        &format!(
            "{} LUFS integrated     {} dBTP",
            precise(&m["lufs"], 2),
            precise(&m["true_peak_dbtp"], 2)
        ),
        1136,
    );
    let scale = amplitude_scale(num(&m["peak"]));
    let h = &m["history"];
    let rows = array(&h["rows"]);
    ensure!(!rows.is_empty(), "missing time history");
    let x = |t: f64| L + W * t / secs;
    for (i, (name, signal, color, top)) in [
        ("Left", &a.left, AMBER, 145.),
        ("Right", &a.right, CYAN, 328.),
    ]
    .iter()
    .enumerate()
    {
        envelope(
            &mut fig,
            *top,
            signal,
            scale,
            &format!("{name}   /   linear amplitude"),
            secs,
            (color, false),
        );
        let db = |key: &str| {
            let v = num(&m[key][i]);
            if v > 0. {
                format!("{:.2}", 20. * v.log10())
            } else {
                "–".into()
            }
        };
        fig.text(
            L + W,
            top - 17.,
            &format!(
                "Sample peak  {} dBFS    ·    True peak  {} dBTP",
                db("peak_channels"),
                db("true_peak_channels")
            ),
            16,
            MUTED,
            "end",
        );
        // Mark every overload interval, even if the waveform itself is too
        // dense to distinguish individual clipped samples at this width.
        let key = if i == 0 { "left_dbfs" } else { "right_dbfs" };
        for r in rows {
            if r[key].as_f64().is_some_and(|v| v >= 0.) {
                let start = x(num(&r["start_s"]));
                let width = (x(num(&r["end_s"])) - start).max(1.);
                let _ = write!(
                    fig.0,
                    r#"<rect x="{start:.2}" y="{top}" width="{width:.2}" height="4" fill="{ORANGE}"/>"#
                );
            }
        }
    }
    let step = num(&h["step_s"]) * 1000.;
    let y = history_axis(rows);
    let below = rows.iter().any(|r| {
        ["peak_dbfs", "rms_dbfs", "momentary_lufs"]
            .iter()
            .any(|&key| r[key].as_f64().is_some_and(|v| v < y.lo))
    });
    fig.chart_title(y, &format!("Levels   /   {step:.1} ms intervals"));
    for (index, (label, key, color)) in [
        ("Sample peak · dBFS", "peak_dbfs", MUTED),
        ("RMS · dBFS", "rms_dbfs", CYAN),
        ("400 ms · LUFS", "momentary_lufs", AMBER),
    ]
    .iter()
    .enumerate()
    {
        if index == 0 {
            y.grid(&mut fig, 7);
            fig.time(y, secs, false);
        }
        trace_key(
            &mut fig,
            550. + index as f64 * 211.,
            y.top - 17.,
            color,
            label,
        );
        trace(&mut fig, y, rows, secs, key, color);
    }
    if let (Some(t), Some(lufs)) = (
        h["loudest_momentary"]["end_s"].as_f64(),
        h["loudest_momentary"]["lufs"].as_f64(),
    ) {
        let xp = x(t);
        let yp = y.y(lufs);
        if lufs >= y.lo {
            let _ = write!(
                fig.0,
                r##"<path d="M{xp} {}V{yp}" stroke="{AMBER}" stroke-dasharray="4 5"/><circle cx="{xp}" cy="{yp}" r="4.5" stroke="{AMBER}" stroke-width="2" fill="#0d1521"/>"##,
                y.top
            );
        }
        fig.text(
            L + W,
            y.bottom() + 28.,
            &format!("Max momentary  {lufs:.2} LUFS    ·    window ending at {t:.3} s"),
            16,
            MUTED,
            "end",
        );
    }
    let phase = Y {
        top: 822.,
        height: 168.,
        lo: -1.,
        hi: 1.,
    };
    fig.chart_title(phase, "Stereo   /   L–R correlation and side energy");
    let _ = write!(
        fig.0,
        r#"<rect x="{L}" y="{}" width="{W}" height="{}" fill="{ORANGE}" opacity=".05"/>"#,
        phase.y(0.),
        phase.height * 0.5
    );
    phase.grid(&mut fig, 4);
    fig.time(phase, secs, true);
    trace_key(&mut fig, 695., phase.top - 17., CYAN, "Correlation");
    trace_key(&mut fig, 908., phase.top - 17., AMBER, "Width   /   0 to 1");
    trace(&mut fig, phase, rows, secs, "width", AMBER);
    trace(&mut fig, phase, rows, secs, "correlation", CYAN);
    fig.text(
        L,
        1061.,
        &format!(
            "Correlation   {}   ·   Width   {}   ·   Crest   {} dB",
            precise(&m["correlation"], 4),
            precise(&m["width"], 4),
            precise(&m["crest_db"], 2)
        ),
        17,
        INK,
        "start",
    );
    fig.text(
        L + W,
        1061.,
        &format!(
            "{} full-scale samples    ·    {} above",
            m["clipped_samples"], m["over_samples"]
        ),
        17,
        if m["clipped_samples"] == 0 {
            MUTED
        } else {
            ORANGE
        },
        "end",
    );
    let tail = if m["dynamics"]["mono_null"] == true {
        "Complete cancellation".into()
    } else if let Some(v) = m["dynamics"]["mono_loss_db"].as_f64() {
        format!("{v:.2} dB loss")
    } else {
        "–".into()
    };
    fig.text(
        L,
        1100.,
        &format!("Mono sum   /   {tail}"),
        16,
        MUTED,
        "start",
    );
    fig.text(
        L + W,
        1100.,
        if below {
            "Gaps indicate unavailable or below-scale values"
        } else {
            "Gaps indicate unavailable values"
        },
        15,
        MUTED,
        "end",
    );
    fig.finish(dest)
}
