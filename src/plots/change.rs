//! Continuous stereo power comparison and time-frequency localization of
//! the actual subtracted signal. A phase change need not change magnitude.
use super::*;
use wave::lab::DifferenceMap;

pub fn comparison(a: &Audio, v: &Value, m: &DifferenceMap, dest: &Path) -> Result<()> {
    let info = &m.summary;
    let nyq = f64::from(a.rate) / 2.;
    let seconds = (a.frames() - 1).max(1) as f64 / a.rate as f64;
    let windows = array(&v["windows"]);
    let bands = array(&v["bands"]);
    let window_height = if windows.is_empty() {
        0
    } else {
        64 + 32 * windows.len() as u32
    };
    let visible_bands = bands.len().min(16);
    let extra = window_height
        + if bands.is_empty() {
            0
        } else {
            94 + 32 * visible_bands as u32
        };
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
        1176 + extra,
    );
    let loudest = m
        .a_dbfs
        .iter()
        .chain(&m.b_dbfs)
        .chain(&m.residual_dbfs)
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);
    let floor = num(&info["floor_dbfs"]);
    // All three traces share an absolute scale. The finite comparison
    // floor is the bottom of the axis even on near-silent captures.
    let top = if loudest <= floor {
        0.
    } else {
        (spectrum_top(loudest) / 20.)
            .ceil()
            .max((floor + 120.) / 20.)
            * 20.
    };
    let level = Y {
        top: 143.,
        height: 218.,
        lo: top - 120.,
        hi: top,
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
        .unwrap_or_else(|| (max / 12.).ceil() * 12.);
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
    for (i, row) in bands.iter().step_by(windows.len().max(1)).enumerate() {
        let x = L + W * log_pos(num(&row["low_hz"]), nyq);
        let end = L + W * log_pos(num(&row["high_hz"]), nyq);
        let color = [CYAN, AMBER, "#b99afb", "#9ee7be"][i % 4];
        let _ = write!(
            fig.0,
            r#"<rect x="{x}" y="{}" width="{}" height="{}" fill="{color}" fill-opacity=".1"/>"#,
            delta.top,
            (end - x).max(0.5),
            delta.height
        );
    }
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
            &format!(
                "{title}   {}{d:+.2} dB   /   {hz:.1} Hz",
                if x["delta_upper_bound"] == true {
                    "≤"
                } else {
                    ""
                }
            ),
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
    if !windows.is_empty() {
        let cols = [
            L,
            L + 245.,
            L + 384.,
            L + 502.,
            L + 617.,
            L + 736.,
            L + 856.,
            L + W,
        ];
        for (i, title) in [
            "Start   /   s",
            "End   /   s",
            "Stereo dB",
            "L dB",
            "R dB",
            "Mid dB",
            "Side dB",
            "B−A   /   dBFS",
        ]
        .iter()
        .enumerate()
        {
            fig.text(
                cols[i],
                1189.,
                title,
                16,
                MUTED,
                if i == 0 { "start" } else { "end" },
            );
        }
        for (i, row) in windows.iter().enumerate() {
            let line = 1221. + 32. * i as f64;
            let color = [CYAN, AMBER, "#b99afb", "#9ee7be"][i % 4];
            fig.line(L, line - 23., L + W, line - 23., GRID);
            fig.text(
                L,
                line,
                &format!("{:.6}", num(&row["start_s"])),
                17,
                color,
                "start",
            );
            fig.text(
                cols[1],
                line,
                &format!("{:.6}", num(&row["end_s"])),
                17,
                color,
                "end",
            );
            for (k, key) in [
                "gain_db",
                "left_gain_db",
                "right_gain_db",
                "mid_gain_db",
                "side_gain_db",
                "difference_dbfs",
            ]
            .into_iter()
            .enumerate()
            {
                let value = row[key]
                    .as_f64()
                    .map(|db| format!("{db:+.3}"))
                    .unwrap_or_else(|| "–".to_owned());
                fig.text(
                    cols[k + 2],
                    line,
                    &value,
                    17,
                    if k == 0 { color } else { INK },
                    "end",
                );
            }
            let x = L + W * (num(&row["start_s"]) / seconds).min(1.);
            let end = L + W * (num(&row["end_s"]) / seconds).min(1.);
            let w = (end - x).max(1.);
            let _ = write!(
                fig.0,
                r#"<rect x="{x}" y="{}" width="{w}" height="{}" fill="{color}" fill-opacity=".07" stroke="{color}" stroke-opacity=".78" stroke-width="1"/>"#,
                style.top, style.rows
            );
        }
    }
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
    if !bands.is_empty() {
        let y = 1188. + window_height as f64;
        let note = if visible_bands < bands.len() {
            format!("   ·   first {visible_bands} of {}", bands.len())
        } else {
            String::new()
        };
        fig.text(L, y, "Passbands   /   stereo RMS", 19, INK, "start");
        fig.text(
            L + W,
            y,
            &format!(
                "FFT {}   ·   {:.3} Hz/bin   ·   {:.2} Hz shoulders   ·   Δ gate {:.0} dBFS{note}",
                bands[0]["fft_size"],
                num(&bands[0]["bin_hz"]),
                num(&bands[0]["transition_hz"]),
                num(&bands[0]["gain_gate_dbfs"])
            ),
            16,
            MUTED,
            "end",
        );
        let x = [L, L + 350., L + 482., L + 622., L + 750., L + 888., L + W];
        for (k, label) in [
            "Range   /   Hz",
            "Start   /   s",
            "End   /   s",
            "A   /   dBFS",
            "B   /   dBFS",
            "Gain   /   dB",
            "B−A   /   dBFS",
        ]
        .iter()
        .enumerate()
        {
            fig.text(
                x[k],
                y + 32.,
                label,
                16,
                MUTED,
                if k == 0 { "start" } else { "end" },
            );
        }
        for (i, row) in bands.iter().take(visible_bands).enumerate() {
            let line = y + 64. + 32. * i as f64;
            let color = [CYAN, AMBER, "#b99afb", "#9ee7be"][(i / windows.len().max(1)) % 4];
            fig.line(L, line - 23., L + W, line - 23., GRID);
            let hz = |v: &Value| {
                format!("{:.2}", num(v))
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .to_owned()
            };
            fig.text(
                L,
                line,
                &format!("{} – {}", hz(&row["low_hz"]), hz(&row["high_hz"])),
                17,
                color,
                "start",
            );
            for (k, cell) in [
                &row["start_s"],
                &row["end_s"],
                &row["a"]["rms_dbfs"],
                &row["b"]["rms_dbfs"],
                &row["gain_db"],
                &row["difference_dbfs"],
            ]
            .into_iter()
            .enumerate()
            {
                let text = cell
                    .as_f64()
                    .map(|v| match k {
                        0 | 1 => format!("{v:.6}"),
                        4 if v.abs() < 0.00005 && v != 0. => format!("{v:+.2e}"),
                        4 => format!("{v:+.4}"),
                        _ => format!("{v:.3}"),
                    })
                    .unwrap_or_else(|| "–".to_string());
                fig.text(
                    x[k + 1],
                    line,
                    &text,
                    17,
                    if k == 4 { color } else { INK },
                    "end",
                );
            }
        }
    }
    style.scale(&mut fig, 1103.);
    fig.finish(dest)
}
