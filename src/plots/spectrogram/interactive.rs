//! A portable viewer for a bounded MUD power map. No source audio is embedded.
use super::{view::Panel, *};
use serde_json::json;

// Two color channels carry one unsigned, fixed-point dB value. An opaque
// lossless PNG keeps the maps compact. Zero is reserved for silent cells.
fn encode(panel: &Panel, height: usize, subtract: Option<&Panel>) -> Result<String> {
    let mut pixels = Vec::with_capacity(panel.power.len() * 3);
    for (i, &power) in panel.power.iter().enumerate() {
        let (power, rise) = if let Some(a) = subtract {
            let delta = power.sqrt() - a.power[i].sqrt();
            (delta * delta, delta > 0.)
        } else {
            (power, false)
        };
        let code = if power == 0. {
            0u16
        } else {
            (10. * power.log10() * 8. + 32768.)
                .round()
                .clamp(1., 65535.) as u16
        };
        pixels.extend(code.to_be_bytes());
        pixels.push(if rise { 255 } else { 0 });
    }
    let mut bytes = vec![];
    {
        let mut png = png::Encoder::new(&mut bytes, WIDTH as u32, height as u32);
        png.set_color(png::ColorType::Rgb);
        png.set_filter(png::FilterType::Sub);
        png.write_header()?.write_image_data(&pixels)?;
    }
    Ok(STANDARD.encode(bytes))
}

pub(super) fn write(
    dest: &Path,
    map: &Heatmap,
    duration: f64,
    channel: &str,
    fixed: Option<(usize, Option<usize>)>,
    panels: &[Panel],
    diff: bool,
) -> Result<()> {
    let height = map.rows * 2;

    let mut images = Vec::new();
    for panel in panels {
        images.push(
            json!({"name":panel.name,"rate":panel.rate,"pixels":encode(panel,height,None)?,"covered":panel.measured}),
        );
    }
    if diff {
        let (a, b) = (&panels[0], &panels[1]);
        let covered = a
            .measured
            .iter()
            .zip(&b.measured)
            .map(|(x, y)| *x && *y)
            .collect::<Vec<_>>();
        images.push(json!({"name":"Magnitude change · B − A","delta":true,"covered":covered,"pixels":encode(b,height,Some(a))?}));
    }
    let info = json!({
        "width":WIDTH,"height":height,"start":map.start,"duration":duration,
        "rate":map.nyq*2.,"knee":heatmap::KNEE,"band":map.band,"db":map.db,
        "channel":channel,"fixed":fixed,"panels":images,
        "difference":diff.then(||difference::colors().to_vec()),
        "colors":(0..=255).map(|i|heat(i as f64/255.)).collect::<Vec<_>>()
    });
    let payload = serde_json::to_string(&info)?.replace('<', "\\u003c");
    let html = include_str!("viewer.html")
        .replace("/*VIEWER*/", include_str!("viewer.js"))
        .replace("/*MAPS*/", &payload);
    write_file(dest, html)
}
