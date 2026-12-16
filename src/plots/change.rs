//! Continuous stereo power comparison and time-frequency localization of
//! the actual subtracted signal. A phase change need not change magnitude.
use super::*;
use wave::lab::DifferenceMap;

pub fn comparison(a: &Audio, v: &Value, m: &DifferenceMap, dest: &Path) -> Result<()> {
    let info = &m.summary;
    let nyq = f64::from(a.rate) / 2.;
    let seconds = (a.frames() - 1).max(1) as f64 / a.rate as f64;
    let mut fig = Figure::new(
        "Spectral change",
        &format!(
            "Stereo   ·   {} Hz   ·   {} Hann windows   ·   {:.3} Hz/bin",
            a.rate,
            info["windows"],
            num(&info["bin_hz"])
        ),
        &format!(
            "A  {}    B  {} LUFS      B−A  {} dBFS RMS",
            metric(&v["a"]["lufs"]),
            metric(&v["b"]["lufs"]),
            metric(&v["difference_dbfs"])
        ),
        1176,
    );
    let level = Y {
        top: 143.,
        height: 218.,
        lo: -120.,
        hi: 0.,
    };
    fig.chart_title(level, "Mean bin power   /   dBFS");
    for (x, name, color) in [
        (730., "A  ·  Dry", CYAN),
        (865., "B  ·  Wet", AMBER),
        (1000., "B−A", ORANGE),
    ] {
        trace_key(&mut fig, x, level.top - 17., color, name);
    }
    level.grid(&mut fig, 6);
    fig.freq(level, nyq, false);
    for (values, color) in [
        (&m.residual_dbfs, ORANGE),
        (&m.a_dbfs, CYAN),
        (&m.b_dbfs, AMBER),
    ] {
        draw_curve(
            &mut fig,
            level,
            (values.len(), |i: usize| Some(values[i])),
            color,
            nyq,
            false,
            false,
        );
    }

    let gate = num(&info["support_gate_dbfs"]);
    let visible = |i: usize| {
        if m.a_dbfs[i] >= gate {
            m.delta_db[i]
        } else {
            None
        }
    };
    let max = (0..m.hz.len())
        .filter_map(visible)
        .map(f64::abs)
        .fold(0., f64::max);
    let span = [1., 2., 4., 6., 12., 24., 48., 96., 144., 192.]
        .into_iter()
        .find(|x| *x >= max)
        .unwrap_or(192.);
    let delta = Y {
        top: 419.,
        height: 150.,
        lo: -span,
        hi: span,
    };
    fig.chart_title(delta, "B relative to A   /   dB");
    fig.text(
        L + W,
        delta.top - 17.,
        &format!("Input gate  {gate:.1} dBFS    ·    gaps below gate"),
        16,
        MUTED,
        "end",
    );
    delta.grid(&mut fig, 4);
    fig.freq(delta, nyq, true);
    draw_curve(
        &mut fig,
        delta,
        (m.hz.len(), visible),
        CYAN,
        nyq,
        false,
        false,
    );
    for (i, (key, title, color)) in [("loss", "Cut", CYAN), ("gain", "Boost", AMBER)]
        .iter()
        .enumerate()
    {
        let x = &info[key];
        let Some(hz) = x["hz"].as_f64() else { continue };
        let d = num(&x["delta_db"]);
        let xp = L + W * log_pos(hz, nyq);
        let yp = delta.y(d);
        let _ = write!(
            fig.0,
            r#"<circle cx="{xp}" cy="{yp}" r="5" stroke="{color}" stroke-width="2.0" fill="{INK}"/>"#
        );
        trace_key(
            &mut fig,
            L + 356. * i as f64,
            636.,
            color,
            &format!("{title}   {d:+.2} dB   /   {hz:.1} Hz"),
        );
    }
    fig.text(L + W, 636., "Frequency   /   Hz", 16, MUTED, "end");

    let event = &info["peak"];
    let style = Heatmap {
        top: 695.,
        rows: m.height,
        knee: 50.,
        nyq,
        ceiling: event["dbfs"]
            .as_f64()
            .map_or(0, |x| ((x / 10.).ceil() as i32 * 10).max(-60)),
    };
    fig.text(L, 675., "Residual   /   B−A", 18, INK, "start");
    let description = if let Some(s) = event["at_s"].as_f64() {
        let freq = event["hz"]
            .as_f64()
            .map(|x| format!("   ·   {x:.1} Hz"))
            .unwrap_or_default();
        format!(
            "Peak  {} dBFS{freq}   ·   {s:.5} s   ·   FFT {}",
            metric(&event["dbfs"]),
            info["time_fft_size"]
        )
    } else {
        "No residual above −160 dBFS".to_owned()
    };
    fig.text(L + W, 675., &description, 17, INK, "end");
    ensure!(m.width == W as usize, "map width mismatch");
    style.draw(
        &mut fig,
        seconds,
        (0..m.cells.len()).map(|i| {
            let row = m.height - 1 - i / m.width;
            style.color(m.cells[row * m.width + i % m.width] as f64)
        }),
    )?;
    if let Some(t) = event["at_s"].as_f64() {
        let x = L + W * t / seconds;
        let _ = write!(fig.0, r#"<path d="M{x} 694l-5 -8h10Z" fill="{AMBER}"/>"#);
        if let Some(hz) = event["hz"].as_f64() {
            let y = style.top + (1. - style.freq(hz)) * style.rows as f64;
            let _ = write!(
                fig.0,
                r#"<circle cx="{x}" cy="{y}" r="7" fill="none" stroke="{INK}" stroke-width="1.6"/>"#
            );
        }
    }
    style.scale(&mut fig, 1103.);
    fig.finish(dest)
}
