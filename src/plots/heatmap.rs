//! Shared log-frequency axes and calibrated dBFS colors.
use super::*;
pub(super) const WIDTH: usize = W as usize * 2;
pub(super) const KNEE: f64 = 550.;

pub(super) struct Heatmap {
    pub top: f64,
    pub rows: usize,
    pub nyq: f64,
    pub band: [f64; 2],
    pub db: Option<[f64; 2]>,
    pub start: f64,
}
impl Heatmap {
    pub fn new(top: f64, rows: usize, nyq: f64) -> Self {
        Self {
            top,
            rows,
            nyq,
            band: [0., nyq],
            db: None,
            start: 0.,
        }
    }
    pub fn hz(&self, t: f64) -> f64 {
        let [lo, hi] = self.band;
        let base = KNEE + lo;
        lo + base * (t * ((hi - lo) / base).ln_1p()).exp_m1()
    }
    pub fn freq(&self, hz: f64) -> f64 {
        let [lo, hi] = self.band;
        let base = KNEE + lo;
        ((hz - lo) / base).ln_1p() / ((hi - lo) / base).ln_1p()
    }
    pub fn levels(&self, peak: f64) -> [f64; 2] {
        self.db.unwrap_or_else(|| {
            let top = if peak > 0. {
                peak.log10().ceil() * 10.
            } else {
                0.
            };
            [top - 100., top]
        })
    }
    pub fn draw(&self, fig: &mut Figure, duration: f64, power: &[f64]) -> Result<()> {
        self.draw_panel(fig, duration, power, true)
    }
    pub fn draw_panel(
        &self,
        fig: &mut Figure,
        duration: f64,
        power: &[f64],
        legend: bool,
    ) -> Result<()> {
        let (w, h) = (W as usize, self.rows);
        ensure!(power.len() == 4 * w * h, "inconsistent map size");

        let y0 = self.top;
        let bottom = y0 + h as f64;
        let [floor, ceiling] = self
            .db
            .unwrap_or_else(|| self.levels(power.iter().copied().fold(0., f64::max)));
        let pixels = power
            .iter()
            .map(|p| {
                let db = 10. * p.log10();
                (191. * ((db - floor) / (ceiling - floor)).clamp(0., 1.)).round() as u8
            })
            .collect::<Vec<_>>();
        if legend {
            self.scale(fig, bottom + 51., floor, ceiling);
        }
        self.image(
            fig,
            duration,
            &indexed(WIDTH as u32, 2 * h as u32, &pixels)?,
        );
        Ok(())
    }

    pub(super) fn image(&self, fig: &mut Figure, duration: f64, png: &[u8]) {
        let (w, h, y0) = (W as usize, self.rows, self.top);
        let bottom = y0 + h as f64;
        let src = STANDARD.encode(png);
        let _ = write!(
            fig.0,
            r#"<image x="{L}" y="{y0}" width="{w}" height="{h}" preserveAspectRatio="none" xlink:href="data:image/png;base64,{src}"/>"#
        );
        let mut previous = 1e10;
        let ticks = [
            100., 300., 500., 1000., 1500., 2000., 3000., 5000., 7000., 10000., 15000., 20000.,
            30000., 45000., 60000., 80000.,
        ];
        let [low, high] = self.band;
        let focused = self.band != [0., self.nyq];
        fig.text(12., y0 - 12., "Hz", 16, INK, "start");
        let marks = if focused {
            let step = nice_step((high - low) / 15.);
            let mut marks = vec![low];
            let start = (low / step).floor();
            for i in 1..=15 {
                let f = (start + i as f64) * step;
                if f >= high {
                    break;
                }
                marks.push(f);
            }
            marks.push(high);
            marks
        } else {
            let mut marks = vec![0.];
            marks.extend(ticks.into_iter().filter(|&x| x <= high));
            if h as f64 * self.freq(100.) < 20. {
                marks.remove(0);
            }
            marks
        };
        for hz in marks {
            let y = bottom - h as f64 * self.freq(hz);
            if previous - y < 20. || (focused && y < y0 + 20. && hz < high) {
                continue;
            }
            let label = if focused {
                axis_value(hz)
            } else {
                hz_label(hz)
            };
            fig.text(L - 12., y + 5., &label, 16, MUTED, "end");
            fig.line(L - 6., y, L, y, INK);
            previous = y;
        }
        // Even seconds (or subdivisions) are easier to read across panels.
        // Keep both endpoints, even when the selection starts off the grid.
        let end = self.start + duration;
        let step = nice_step(duration / 12.);
        let minor = step / 5.;
        let first = (self.start / minor).floor() as i64;
        let mut times = vec![self.start];
        for i in first + 1..=(end / minor).ceil() as i64 {
            let t = i as f64 * minor;
            if t >= end || t <= self.start {
                continue;
            }
            let x = L + W * (t - self.start) / duration;
            let space = if self.start == 0. && duration >= 1. {
                60.
            } else {
                78.
            };
            if i % 5 == 0 && x - L >= space && L + W - x >= space {
                times.push(t);
            } else {
                fig.line(x, bottom, x, bottom + 3., MUTED);
            }
        }
        times.push(end);
        for time in times {
            let x = L + W * (time - self.start) / duration;
            fig.text(
                x,
                bottom + 29.,
                &if self.start == 0. {
                    if duration >= 1. && time != end {
                        format!("{}s", axis_value(time))
                    } else {
                        time_label(time, duration)
                    }
                } else {
                    let digits = if duration < 0.1 {
                        5
                    } else if duration < 1. {
                        4
                    } else {
                        3
                    };
                    format!("{time:.digits$}s")
                },
                16,
                MUTED,
                "middle",
            );
            fig.line(x, bottom, x, bottom + 6., INK);
        }
    }
    fn scale(&self, fig: &mut Figure, top: f64, floor: f64, ceiling: f64) {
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
                &axis_value(floor + (ceiling - floor) * i as f64 / 5.),
                15,
                MUTED,
                "middle",
            );
        }
    }
}

fn nice_step(min: f64) -> f64 {
    let base = 10f64.powf(min.log10().floor());
    [1., 2., 2.5, 5., 10.]
        .into_iter()
        .find(|x| x * base >= min)
        .unwrap_or(10.)
        * base
}

fn axis_value(x: f64) -> String {
    format!("{x:.3}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}

// Reserve 192 calibrated heat colors and four anti-aliased ramps for axes
// and traces. Palette encoding keeps broadband noise images compact.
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
    colored(w, h, data, palette())
}
pub(super) fn colored(w: u32, h: u32, data: &[u8], colors: [[u8; 3]; 256]) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, w, h);
        encoder.set_color(png::ColorType::Indexed);
        encoder.set_palette(colors.as_flattened().to_vec());
        encoder.set_compression(png::Compression::Default);
        encoder.set_filter(png::FilterType::NoFilter);
        encoder.write_header()?.write_image_data(data)?;
    }
    Ok(bytes)
}
pub(super) fn encode(pix: &tiny_skia::Pixmap) -> Result<Vec<u8>> {
    quantize(pix, palette())
}

// Keep the two spectrograms and signed difference in a single indexed PNG.
// The text and axes retain the same anti-aliasing ramps.
pub(super) fn encode_pair(pix: &tiny_skia::Pixmap, delta: [[u8; 3]; 256]) -> Result<Vec<u8>> {
    let mut colors = palette();
    for (i, c) in colors[..192].iter_mut().enumerate() {
        *c = match i {
            0..=95 => heat(i as f64 / 95.),
            96..=143 => delta[(i - 96) * 127 / 47],
            _ => delta[128 + (i - 144) * 127 / 47],
        }
    }
    quantize(pix, colors)
}

fn quantize(pix: &tiny_skia::Pixmap, colors: [[u8; 3]; 256]) -> Result<Vec<u8>> {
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
    colored(pix.width(), pix.height(), &data, colors)
}
