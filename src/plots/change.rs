//! Continuous stereo power comparison and time-frequency localization of
//! the actual subtracted signal. A phase change need not change magnitude.
use super::*;
use mud::lab::DifferenceMap;

pub fn comparison(a: &Audio, b: &Audio, v: &Value, m: &DifferenceMap, dest: &Path) -> Result<()> {
    let info = &m.summary;
    let nyq = f64::from(a.rate) / 2.;
    let windows = array(&v["windows"]);
    let bands = array(&v["bands"]);
    let mut fig = Figure::new("Spectral change", 1048);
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
        top: 43.,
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
        top: 319.,
        height: 150.,
        lo: -span,
        hi: span,
    };
    fig.chart_title(delta, "B relative to A   /   dB");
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
    for (key, color) in [("loss", CYAN), ("gain", AMBER)] {
        let x = &info[key];
        let Some(hz) = x["hz"].as_f64() else { continue };
        let d = num(&x["delta_db"]);
        let xp = L + W * log_pos(hz, nyq);
        let yp = delta.y(d);
        let _ = write!(
            fig.0,
            r#"<circle cx="{xp}" cy="{yp}" r="5" stroke="{color}" stroke-width="2.0" fill="{INK}"/>"#
        );
    }
    fig.text(L + W + 23., delta.bottom() + 28., "Hz", 14, MUTED, "start");
    fig.text(L, 531., "B−A", 17, INK, "start");
    let map = Heatmap::new(548., 392, nyq);
    let data = spectrogram::adaptive(&map, a.rate, a.frames(), |i| {
        (
            b.left[i] as f64 - a.left[i] as f64,
            b.right[i] as f64 - a.right[i] as f64,
        )
    });
    map.draw(&mut fig, a.frames() as f64 / a.rate as f64, &data)?;
    fig.export(dest, heatmap::encode)
}
