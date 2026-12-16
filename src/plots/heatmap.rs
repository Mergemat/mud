//! Both spectral views use the same calibrated 100 dB color scale. Rows
//! arrive in screen order (highest frequency first) after peak pooling.
use super::*;

pub(super) struct Heatmap {
    pub top: f64,
    pub rows: usize,
    pub knee: f64,
    pub nyq: f64,
    pub ceiling: i32,
}
impl Heatmap {
    pub fn color(&self, db: f64) -> u8 {
        (255. * (1. + (db - self.ceiling as f64) / 100.).clamp(0., 1.)).round() as u8
    }
    pub fn freq(&self, hz: f64) -> f64 {
        (hz / self.knee).ln_1p() / (self.nyq / self.knee).ln_1p()
    }
    pub fn draw(
        &self,
        fig: &mut Figure,
        duration: f64,
        grid: impl ExactSizeIterator<Item = u8>,
    ) -> Result<()> {
        let (w, h) = (W as usize, self.rows);
        ensure!(grid.len() == w * h, "inconsistent map size");
        let mut pixels = tiny_skia::Pixmap::new(w as u32, h as u32).context("raster")?;
        let y0 = self.top;
        let bottom = y0 + h as f64;
        let nyq = self.nyq;
        let colors: [_; 256] = std::array::from_fn(|i| heat(i as f64 / 255.));
        for (pixel, idx) in pixels
            .data_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(grid)
        {
            pixel[..3].copy_from_slice(&colors[idx as usize]);
            pixel[3] = 255;
        }
        let src = STANDARD.encode(pixels.encode_png()?);
        let _ = write!(
            fig.0,
            r#"<image x="{L}" y="{y0}" width="{w}" height="{h}" xlink:href="data:image/png;base64,{src}"/>"#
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
            let _ = write!(
                fig.0,
                r#"<path d="M{L} {y}h{W}" stroke="{MUTED}" stroke-opacity=".15" stroke-dasharray="3 6"/>"#
            );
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
            let _ = write!(
                fig.0,
                r#"<path d="M{x} {y0}v{h}" stroke="{MUTED}" stroke-opacity=".2" stroke-dasharray="3 6"/>"#
            );
        }

        Ok(())
    }
    pub fn scale(&self, fig: &mut Figure, top: f64) {
        let colors: [_; 256] = std::array::from_fn(|i| heat(i as f64 / 255.));
        fig.text(L, top + 17., "Bin peak   /   dBFS", 17, INK, "start");
        let (left, width) = (304., W + L - 304.);
        for (i, &[r, g, b]) in colors.iter().enumerate() {
            let x = left + i as f64 * width / 256.;
            let _ = write!(
                fig.0,
                r#"<rect x="{x:.1}" y="{top}" width="4.4" height="17" fill="rgb({r},{g},{b})"/>"#
            );
        }
        for i in 0..=5 {
            fig.text(
                left + width * i as f64 / 5.,
                top + 42.,
                &format!("{}", i * 20 - 100 + self.ceiling),
                15,
                MUTED,
                "middle",
            );
        }
    }
}
