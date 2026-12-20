//! Shared log-frequency axes and a calibrated 100 dB color range.
use super::*;
pub(super) const WIDTH: usize = W as usize * 2;

pub(super) struct Heatmap {
    pub top: f64,
    pub rows: usize,
    pub nyq: f64,
    knee: f64,
}
impl Heatmap {
    pub fn new(top: f64, rows: usize, nyq: f64) -> Self {
        Self {
            top,
            rows,
            nyq,
            knee: 550.,
        }
    }
    pub fn hz(&self, t: f64) -> f64 {
        self.knee * (t * (self.nyq / self.knee).ln_1p()).exp_m1()
    }
    pub fn freq(&self, hz: f64) -> f64 {
        (hz / self.knee).ln_1p() / (self.nyq / self.knee).ln_1p()
    }
    pub fn draw(&self, fig: &mut Figure, duration: f64, power: &[f64]) -> Result<()> {
        let (w, h) = (W as usize, self.rows);
        ensure!(power.len() == 4 * w * h, "inconsistent map size");

        let y0 = self.top;
        let bottom = y0 + h as f64;
        let nyq = self.nyq;
        let peak = power.iter().copied().fold(0., f64::max);
        let ceiling = if peak > 0. {
            (peak.log10().ceil() as i32) * 10
        } else {
            0
        };
        let pixels = power
            .iter()
            .map(|p| {
                let db = 10. * p.log10();
                (191. * (1. + (db - ceiling as f64) / 100.).clamp(0., 1.)).round() as u8
            })
            .collect::<Vec<_>>();
        self.scale(fig, bottom + 51., ceiling);
        let src = STANDARD.encode(indexed(WIDTH as u32, 2 * h as u32, &pixels)?);
        let _ = write!(
            fig.0,
            r#"<image x="{L}" y="{y0}" width="{w}" height="{h}" preserveAspectRatio="none" xlink:href="data:image/png;base64,{src}"/>"#
        );
        fig.text(L - 12., y0 - 12., "Hz", 16, INK, "end");
        let mut previous = 1e10;
        for hz in [
            0., 25., 50., 100., 175., 300., 500., 800., 1200., 2000., 3000., 4500., 6500., 10000.,
            15000., 20000., 30000., 45000., 60000., 80000.,
        ]
        .into_iter()
        .filter(|&x| x <= nyq)
        {
            let y = bottom - h as f64 * self.freq(hz);
            if previous - y < 23. {
                continue;
            }
            fig.text(L - 12., y + 5., &hz_label(hz), 16, MUTED, "end");
            fig.line(L - 6., y, L, y, INK);
            previous = y;
        }
        for i in 0..=8 {
            let t = i as f64 / 8.;
            let x = L + W * t;
            fig.text(
                x,
                bottom + 29.,
                &time_label(t * duration, duration),
                16,
                MUTED,
                "middle",
            );
            fig.line(x, bottom, x, bottom + 6., INK);
        }

        Ok(())
    }
    fn scale(&self, fig: &mut Figure, top: f64, ceiling: i32) {
        let colors: [_; 192] = std::array::from_fn(|i| heat(i as f64 / 191.));
        fig.text(L, top + 17., "dBFS", 17, INK, "start");
        let (left, width) = (175., W + L - 175.);
        for (i, &[r, g, b]) in colors.iter().enumerate() {
            let x = left + i as f64 * width / 192.;
            let _ = write!(
                fig.0,
                r#"<rect x="{x:.1}" y="{top}" width="5.8" height="17" fill="rgb({r},{g},{b})"/>"#
            );
        }
        for i in 0..=5 {
            fig.text(
                left + width * i as f64 / 5.,
                top + 42.,
                &format!("{}", i * 20 - 100 + ceiling),
                15,
                MUTED,
                "middle",
            );
        }
    }
}

// Reserve 192 calibrated heat colors and four anti-aliased ramps for axes
// and traces. A palette PNG keeps even broadband noise under the MCP cap.
fn palette() -> [[u8; 3]; 256] {
    let ink = [
        [228u8, 236, 245],
        [102, 217, 247],
        [255, 208, 112],
        [255, 147, 121],
    ];
    std::array::from_fn(|i| {
        if i < 192 {
            heat(i as f64 / 191.)
        } else {
            let color = ink[(i - 192) / 16];
            std::array::from_fn(|j| {
                let bg = [12, 20, 31][j];
                bg + ((color[j] - bg) as usize * (i % 16) / 15) as u8
            })
        }
    })
}
fn indexed(w: u32, h: u32, data: &[u8]) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, w, h);
        encoder.set_color(png::ColorType::Indexed);
        encoder.set_palette(palette().as_flattened().to_vec());
        encoder.set_compression(png::Compression::Default);
        encoder.set_filter(png::FilterType::NoFilter);
        encoder.write_header()?.write_image_data(data)?;
    }
    Ok(bytes)
}
pub(super) fn encode(pix: &tiny_skia::Pixmap) -> Result<Vec<u8>> {
    let colors = palette();
    let mut lookup = std::collections::HashMap::new();
    for (i, c) in colors.iter().enumerate() {
        lookup.insert(*c, i as u8);
    }
    let data = pix
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|px| {
            let rgb = [px[0], px[1], px[2]];
            *lookup.entry(rgb).or_insert_with(|| {
                colors
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, c)| {
                        (0..3)
                            .map(|j| (c[j] as i32 - rgb[j] as i32).pow(2))
                            .sum::<i32>()
                    })
                    .unwrap()
                    .0 as u8
            })
        })
        .collect::<Vec<_>>();
    indexed(pix.width(), pix.height(), &data)
}
