//! Frequency-aligned stereo evidence. Fade out unsupported phase rather
//! than joining disconnected points over a null or a phase wrap.
use super::*;

pub(super) fn draw(fig: &mut Figure, v: &Value, nyq: f64) -> Result<()> {
    let report = &v["stereo"];
    let gate = num(&report["gate_dbfs"]);
    let count = array(&v["hz"]).len();
    let supported = |k: usize| v["dbfs"][k].as_f64().is_some_and(|x| x >= gate);
    let worst = &report["worst_fold"];
    let ceiling = if worst["mono_null"] == true {
        24.
    } else {
        [3., 6., 12., 24.]
            .into_iter()
            .find(|&limit| num(&worst["mono_loss_db"]) <= limit)
            .unwrap_or(24.)
    };
    let y = Y {
        top: 751.,
        height: 146.,
        lo: 0.,
        hi: ceiling,
    };
    fig.chart_title(y, "Mono fold loss   /   dB");
    let message = if !worst.is_object() {
        "No bins above gate".into()
    } else {
        let loss = if worst["mono_null"] == true {
            "Null".into()
        } else {
            format!("{:.2} dB", num(&worst["mono_loss_db"]))
        };
        format!(
            "Largest    {loss}    ·    bin {:.2} Hz    ·    {:.1} dBFS",
            num(&worst["hz"]),
            num(&worst["dbfs"])
        )
    };
    fig.text(L + W, y.top - 17., &message, 17, AMBER, "end");
    y.grid(fig, if ceiling < 12. { 3 } else { 4 });
    fig.freq(y, nyq, false);
    let fold = |k: usize| {
        if !supported(k) {
            None
        } else if v["mono_null"][k] == true {
            Some(y.hi)
        } else {
            v["mono_loss_db"][k].as_f64()
        }
    };
    draw_curve(fig, y, (count, fold), AMBER, nyq, false, false);
    if let Some(bin) = worst["bin"].as_u64() {
        let x = L + W * log_pos(num(&worst["hz"]), nyq);
        let cy = y.y(fold(bin as usize).unwrap_or(0.));
        let _ = write!(
            fig.0,
            r#"<circle cx="{x:.2}" cy="{cy:.2}" r="5.3" fill="{AMBER}" stroke="{INK}"/>"#
        );
    }
    let c = Y {
        top: 963.,
        height: 120.,
        lo: 0.,
        hi: 1.,
    };
    c.grid(fig, 2);
    fig.freq(c, nyq, false);
    fig.chart_title(c, "Magnitude-squared coherence");
    let available = report["coherence_available"] == true;
    if available {
        draw_curve(
            fig,
            c,
            (count, |k| {
                if supported(k) {
                    v["coherence"][k].as_f64()
                } else {
                    None
                }
            }),
            CYAN,
            nyq,
            false,
            false,
        );
        fig.text(
            L + W,
            c.top - 17.,
            "1   coherent        0   incoherent",
            16,
            MUTED,
            "end",
        );
    } else {
        fig.text(
            L + W / 2.,
            c.top + 48.,
            "Need two non-overlapping windows with signal in both channels",
            17,
            MUTED,
            "middle",
        );
    }
    let p = Y {
        top: 1147.,
        height: 188.,
        lo: -180.,
        hi: 180.,
    };
    p.grid(fig, 4);
    fig.freq(p, nyq, true);
    fig.chart_title(p, "Phase difference    R − L   /   degrees");
    fig.text(
        L + W,
        p.top - 17.,
        if available {
            "Dots fade at low coherence"
        } else {
            "Short-time estimate"
        },
        16,
        MUTED,
        "end",
    );
    // Pool phase samples at high FFT sizes into a bounded density image.
    // A connected trace invents lines between wraps in adjacent bins.
    const SCALE: usize = 2;
    let width = SCALE * W as usize + 1;
    let height = SCALE * p.height as usize + 1;
    let mut pixels = tiny_skia::Pixmap::new(width as u32, height as u32).context("phase raster")?;
    let data = pixels.data_mut();
    for k in 0..count {
        let Some(angle) = v["rl_phase_deg"][k].as_f64() else {
            continue;
        };
        if !supported(k) {
            continue;
        }
        let strength = v["coherence"][k].as_f64().unwrap_or(0.5).sqrt();
        let alpha = 0.23 + 0.77 * strength;
        let x = (SCALE as f64 * W * log_pos(num(&v["hz"][k]), nyq)).round() as usize;
        let y = (SCALE as f64 * (p.y(angle) - p.top)).round() as usize;
        let radius = if count < 8192 { 4 } else { 2 };
        for py in y.saturating_sub(radius)..=(y + radius).min(height - 1) {
            for px in x.saturating_sub(radius)..=(x + radius).min(width - 1) {
                let d = ((x.abs_diff(px).pow(2) + y.abs_diff(py).pow(2)) as f64).sqrt();
                let intensity = (alpha * 255. * (radius as f64 + 0.25 - d).clamp(0., 1.)) as u8;
                let pos = 4 * (py * width + px);
                if data[pos + 3] < intensity {
                    let tint = |v: u16| ((v * u16::from(intensity) + 127) / 255) as u8;
                    data[pos..pos + 4].copy_from_slice(&[
                        tint(98),
                        tint(224),
                        tint(246),
                        intensity,
                    ]);
                }
            }
        }
    }
    let image = STANDARD.encode(pixels.encode_png()?);
    let _ = write!(
        fig.0,
        r#"<image x="{L}" y="{}" width="{W}" height="{}" preserveAspectRatio="none" xlink:href="data:image/png;base64,{image}"/>"#,
        p.top, p.height
    );
    fig.text(L, 1402., "Frequency   /   Hz", 17, INK, "start");
    fig.text(
        L + W,
        1402.,
        &format!("Stereo gate   {gate:.1} dBFS   ·   Loss display capped at {ceiling:.0} dB"),
        16,
        MUTED,
        "end",
    );
    Ok(())
}
