//! Use a measured Hann spectrum as context for estimates from the exact
//! sinusoidal fit. Points use the requested frequencies, never rounded bins.
use super::*;

pub fn harmonics(file: &Path, v: &Value, ch: &str, dest: &Path, samples: &[f32]) -> Result<()> {
    let sr = num(&v["sample_rate"]) as u32;
    let nyq = sr as f64 / 2.;
    let fft = samples.len().next_power_of_two().clamp(64, 65536);
    let spectrum = wave::lab::spectrum(samples, sr, fft)?;
    let reference = num(&v["fundamental_dbfs"]);
    let summary = &v["summary"];
    let f0 = num(&v["fundamental_hz"]);
    let mut fig = Figure::new(
        "Harmonic detail",
        &format!(
            "{}   ·   {}   ·   {} Hz   ·   {} samples",
            label(file),
            ch,
            sr,
            samples.len()
        ),
        &format!(
            "THD  {} dB     THD+N  {} dB",
            metric(&v["thd_db"]),
            metric(&v["thdn_db"])
        ),
        899,
    );
    // dBc can be positive when a partial or another signal dominates
    // the requested carrier. Preserve zero on a grid line in all cases.
    let values = array(&spectrum["dbfs"]);
    let highest = values
        .iter()
        .filter_map(Value::as_f64)
        .map(|x| x - reference)
        .chain(
            array(&v["harmonics"])
                .iter()
                .chain(array(&v["alias_candidates"]))
                .filter_map(|p| p["dbc"].as_f64()),
        )
        .fold(0., f64::max);
    let step = (((highest + 152.) / 8. / 10.).ceil() * 10.).max(20.);
    let up = ((highest + 6.) / step).ceil() as u32;
    let down = (140. / step).ceil() as u32;
    let axis = Y {
        top: 148.,
        height: 356.,
        lo: -step * down as f64,
        hi: step * up as f64,
    };
    fig.chart_title(axis, "Level relative to carrier   /   dBc");
    axis.grid(&mut fig, up + down);
    fig.freq(axis, nyq, true);
    draw_curve(
        &mut fig,
        axis,
        (values.len(), |i: usize| {
            values[i].as_f64().map(|x| x - reference)
        }),
        "#849cba",
        nyq,
        false,
        false,
    );
    for (x, color, label) in [
        (560., "#849cba", "Hann FFT"),
        (744., CYAN, "Even"),
        (866., AMBER, "Odd"),
        (973., ORANGE, "Fold candidate"),
    ] {
        trace_key(&mut fig, x, axis.top - 17., color, label);
    }
    let color = |p: &Value| match p["order"].as_u64().unwrap_or(0) {
        1 => INK,
        i if i % 2 == 0 => CYAN,
        _ => AMBER,
    };
    let mut occupied = Vec::new();
    let mut partials = array(&v["harmonics"])
        .iter()
        .filter(|p| p["dbc"].is_number())
        .collect::<Vec<_>>();
    partials.sort_by(|a, b| num(&b["dbc"]).total_cmp(&num(&a["dbc"])));
    let dot = |p: &Value| (L + W * log_pos(num(&p["hz"]), nyq), axis.y(num(&p["dbc"])));
    for p in &partials {
        let dbc = num(&p["dbc"]);
        if !(axis.lo..=axis.hi).contains(&dbc) {
            continue;
        }
        let (x, y) = dot(p);
        let c = color(p);
        let _ = write!(
            fig.0,
            r##"<circle cx="{x:.2}" cy="{y:.2}" r="4.7" stroke="{c}" stroke-width="2.2" fill="#0c141f"/>"##
        );
        if dbc >= -110.
            && occupied.len() < 8
            && occupied
                .iter()
                .all(|(a, b): &(f64, f64)| (a - x).abs() > 49. || (b - y).abs() > 34.)
        {
            let at = if y < axis.top + 24. { y + 21. } else { y - 11. };
            fig.text(x, at, &format!("H{}", p["order"]), 15, c, "middle");
            occupied.push((x, y));
        }
    }
    for p in array(&v["alias_candidates"]) {
        if p["dbc"]
            .as_f64()
            .is_some_and(|x| (axis.lo..=axis.hi).contains(&x))
        {
            let (x, y) = dot(p);
            let _ = write!(
                fig.0,
                r#"<path d="M{x:.2} {:.2}l5 5 -5 5 -5 -5Z" fill="{ORANGE}"/>"#,
                y - 5.
            );
        }
    }
    fig.text(
        L,
        567.,
        &format!("Carrier   {f0:.3} Hz    ·    {reference:.2} dBFS"),
        17,
        INK,
        "start",
    );
    fig.text(
        L + W,
        567.,
        &format!(
            "FFT   {fft}    ·    {:.3} Hz/bin    ·    dots fitted independently",
            num(&spectrum["bin_hz"])
        ),
        16,
        MUTED,
        "end",
    );
    fig.line(L, 591., L + W, 591., GRID);
    fig.text(L, 627., "Strongest fitted partials", 18, INK, "start");
    fig.text(
        L + W,
        627.,
        &format!(
            "Odd  {} dBc       Even  {} dBc      Residual  {} dBFS",
            metric(&summary["odd_dbc"]),
            metric(&summary["even_dbc"]),
            metric(&summary["residual_dbfs"])
        ),
        16,
        MUTED,
        "end",
    );
    for (i, p) in partials
        .iter()
        .filter(|x| x["order"] != 1)
        .take(6)
        .enumerate()
    {
        let x = L + (i % 2) as f64 * 552.;
        let y = 677. + (i / 2) as f64 * 46.;
        fig.text(x, y, &format!("H{}", p["order"]), 18, color(p), "start");
        for (dx, key, unit) in [
            (172., "hz", "Hz"),
            (327., "dbc", "dBc"),
            (496., "dbfs", "dBFS"),
        ] {
            fig.text(
                x + dx,
                y,
                &format!("{:.2} {unit}", num(&p[key])),
                17,
                INK,
                "end",
            );
        }
        fig.line(x, y + 14., x + 496., y + 14., GRID);
    }
    if partials.len() <= 1 {
        fig.text(
            L,
            682.,
            "No measurable in-band partials",
            18,
            MUTED,
            "start",
        );
    }
    let folded = &summary["strongest_alias"];
    let note = if let Some(freq) = folded["hz"].as_f64() {
        format!(
            "Fold candidate   H{}   ·   {freq:.2} Hz   ·   {:.2} dBc",
            folded["order"],
            num(&folded["dbc"])
        )
    } else {
        "No resolved fold candidate above threshold".to_owned()
    };
    fig.text(
        L,
        827.,
        &note,
        16,
        if folded.is_object() { ORANGE } else { MUTED },
        "start",
    );
    let flags = array(&summary["warnings"])
        .iter()
        .filter_map(Value::as_str)
        .map(|s| s.replace('_', " "))
        .collect::<Vec<_>>()
        .join("    ·    ");
    fig.text(L, 864., &flags, 16, ORANGE, "start");
    fig.text(
        L + W,
        827.,
        "Harmonics from a steady sine",
        16,
        MUTED,
        "end",
    );
    fig.finish(dest)
}
