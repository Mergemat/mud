//! Self-contained measurement figures. SVG holds paths plus one embedded PNG
//! for a spectrogram. PNG is rasterized from that exact same document.
use crate::audio::{Audio, write_file};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use resvg::{tiny_skia, usvg};
use serde_json::Value;
use std::{fmt::Write, path::Path};

const L: f64 = 99.;
const W: f64 = 1050.;
const INK: &str = "#e4ecf5";
const MUTED: &str = "#a5b5c7";
const GRID: &str = "#2a3749";
const AMBER: &str = "#ffd070";
const ORANGE: &str = "#ff9379";
const CYAN: &str = "#66d9f7";

fn escape(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .take(64)
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
fn label(file: &Path) -> String {
    file.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .chars()
        .take(45)
        .collect()
}
fn num(n: &Value) -> f64 {
    n.as_f64().unwrap_or(0.)
}
fn metric(n: &Value) -> String {
    n.as_f64()
        .map(|x| format!("{x:.1}"))
        .unwrap_or_else(|| "–".to_owned())
}
fn array(n: &Value) -> &[Value] {
    n.as_array().map(Vec::as_slice).unwrap_or_default()
}

#[derive(Clone, Copy)]
struct Y {
    top: f64,
    height: f64,
    lo: f64,
    hi: f64,
}
impl Y {
    fn bottom(&self) -> f64 {
        self.top + self.height
    }
    fn y(&self, v: f64) -> f64 {
        self.bottom() - self.height * ((v - self.lo) / (self.hi - self.lo)).clamp(0., 1.)
    }
    fn grid(self, fig: &mut Figure, steps: u32) {
        for i in 0..=steps {
            let val = self.lo + (self.hi - self.lo) * i as f64 / steps as f64;
            let y = self.y(val);
            fig.line(
                L,
                y,
                L + W,
                y,
                if val.abs() < 1e-12 { "#566779" } else { GRID },
            );
            let tick = if val.abs() < 1e-7 {
                "0".into()
            } else if val.abs() >= 10000. {
                format!("{:.1}k", val / 1000.)
            } else if val.abs() < 0.01 {
                format!("{val:.1e}")
            } else if val.abs() < 0.1 {
                format!("{val:.3}")
            } else if val.fract().abs() < 1e-6 {
                format!("{val:.0}")
            } else {
                format!("{val:.1}")
            };
            fig.text(L - 14., y + 5., &tick, 16, MUTED, "end");
        }
    }
}
struct Figure(String);
impl Figure {
    fn new(title: &str, subtitle: &str, summary: &str, h: u32) -> Self {
        let mut f = Self(format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="1200" height="{h}" viewBox="0 0 1200 {h}" role="img"><title>{}</title>
<defs><linearGradient id="wash" x1="0" x2="0" y1="0" y2="1"><stop offset="0%" stop-color="{AMBER}" stop-opacity="0.27"/><stop offset="100%" stop-color="{AMBER}" stop-opacity="0.015"/></linearGradient></defs>
<rect width="1200" height="{h}" fill="#0c141f"/><g font-family="Helvetica Neue,Helvetica,Arial,DejaVu Sans,sans-serif">"##,
            escape(title)
        ));
        let _ = write!(
            f.0,
            r#"<text x="42" y="53" font-size="31" font-weight="700" fill="{INK}">{}</text>"#,
            escape(title)
        );
        f.text(42., 84., subtitle, 18, MUTED, "start");
        f.text(1150., 52., summary, 21, INK, "end");
        f
    }
    fn text(&mut self, x: f64, y: f64, label: &str, size: u32, color: &str, anchor: &str) {
        let _ = write!(
            self.0,
            r#"<text x="{x:.2}" y="{y:.2}" font-size="{size}" text-anchor="{anchor}" fill="{color}">{}</text>"#,
            escape(label)
        );
    }
    fn line(&mut self, x: f64, y: f64, x2: f64, y2: f64, color: &str) {
        let _ = write!(
            self.0,
            r#"<path d="M{x:.2} {y:.2}L{x2:.2} {y2:.2}" stroke="{color}" fill="none"/>"#
        );
    }
    fn chart_title(&mut self, y: Y, txt: &str) {
        self.text(L, y.top - 17., txt, 17, INK, "start");
    }
    fn time(&mut self, y: Y, duration: f64, labels: bool) {
        for i in 0..=8 {
            let t = i as f64 / 8.;
            let x = L + W * t;
            self.line(x, y.top, x, y.bottom(), GRID);
            if labels {
                self.text(
                    x,
                    y.bottom() + 28.,
                    &time_label(t * duration, duration),
                    16,
                    MUTED,
                    "middle",
                );
            }
        }
    }
    fn freq(&mut self, y: Y, nyq: f64, labels: bool) {
        for &hz in &TICKS {
            if hz > nyq {
                break;
            }
            let x = L + W * log_pos(hz, nyq);
            self.line(x, y.top, x, y.bottom(), GRID);
            if labels {
                self.text(x, y.bottom() + 28., &hz_label(hz), 16, MUTED, "middle");
            }
        }
        self.line(L + W, y.top, L + W, y.bottom(), GRID);
    }
    fn finish(mut self, path: &Path) -> Result<()> {
        self.0.push_str("</g></svg>\n");
        let fmt = path.extension().unwrap_or_default();
        if fmt.eq_ignore_ascii_case("svg") {
            return write_file(path, self.0);
        }
        ensure!(
            fmt.eq_ignore_ascii_case("png"),
            "--plot needs an .svg or .png extension"
        );
        let mut opts = usvg::Options::default();
        for f in [
            "/System/Library/Fonts/HelveticaNeue.ttc",
            "/System/Library/Fonts/Helvetica.ttc",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        ] {
            let _ = opts.fontdb_mut().load_font_file(f);
        }
        if opts.fontdb_mut().is_empty() {
            opts.fontdb_mut().load_system_fonts();
        }
        ensure!(
            !opts.fontdb_mut().is_empty(),
            "No system font. Use --plot file.svg"
        );
        let tree = usvg::Tree::from_str(&self.0, &opts)?;
        let size = tree.size().to_int_size();
        let mut pix =
            tiny_skia::Pixmap::new(size.width(), size.height()).context("plot resolution")?;
        resvg::render(&tree, tiny_skia::Transform::default(), &mut pix.as_mut());
        write_file(path, pix.encode_png()?)
    }
}

fn time_label(t: f64, end: f64) -> String {
    if end < 1. {
        format!("{:.1}ms", t * 1000.)
    } else {
        format!("{t:.2}s")
    }
}
const TICKS: [f64; 15] = [
    0., 20., 50., 100., 200., 500., 1000., 2000., 5000., 10000., 20000., 30000., 40000., 60000.,
    80000.,
];
fn hz_label(x: f64) -> String {
    if x >= 1000. {
        format!("{}k", x / 1000.)
    } else {
        format!("{x:.0}")
    }
}
fn log_pos(hz: f64, nyq: f64) -> f64 {
    (hz / 50.).ln_1p() / (nyq / 50.).ln_1p()
}
fn size_label(n: &Value) -> String {
    format!("{} Hz   ·   FFT {}", n["sample_rate"], n["fft_size"])
}

// Keep extrema within each half-pixel column in time/frequency order. This
// keeps a 262144-point transform legible without losing narrow resonances.
fn curve(fig: &mut Figure, y: Y, values: &[Value], color: &str, nyq: f64, fill: bool, phase: bool) {
    if values.len() < 2 {
        return;
    }
    let step = nyq / (values.len() - 1) as f64;
    let mut d = String::new();
    let mut i = 0;
    let mut prev = None;
    while i < values.len() {
        let pixel = |k: usize| (log_pos(k as f64 * step, nyq) * W * 2.) as usize;
        let mut end = i + 1;
        let (mut lo, mut hi) = (i, i);
        let level = |k: usize| values[k].as_f64().unwrap_or(y.lo);
        while end < values.len() && pixel(end) == pixel(i) {
            if level(end) < level(lo) {
                lo = end
            }
            if level(end) > level(hi) {
                hi = end
            }
            end += 1;
        }
        let mut indices = [i, lo, hi, end - 1];
        indices.sort_unstable();
        for (j, &k) in indices.iter().enumerate() {
            if j > 0 && indices[j - 1] == k {
                continue;
            }
            if values[k].is_null() && !fill {
                prev = None;
                continue;
            }
            let v = level(k);
            let op = if prev.is_none_or(|p: f64| phase && (v - p).abs() > 180.) {
                'M'
            } else {
                'L'
            };
            let _ = write!(
                d,
                "{op}{:.2} {:.2}",
                L + W * log_pos(k as f64 * step, nyq),
                y.y(v)
            );
            prev = Some(v);
        }
        i = end;
    }
    if fill {
        let _ = write!(
            fig.0,
            r#"<path d="{d}L{} {}H{L}Z" fill="url(#wash)"/>"#,
            L + W,
            y.bottom()
        );
    }
    let _ = write!(
        fig.0,
        r#"<path d="{d}" fill="none" stroke="{color}" stroke-width="2.35" stroke-linejoin="round" stroke-linecap="round"/>"#
    );
}

fn peak_marks(fig: &mut Figure, y: Y, v: &Value, nyq: f64) {
    let mut used: Vec<(f64, f64)> = Vec::new();
    for peak in array(&v["summary"]["peaks"]) {
        let hz = num(&peak["hz"]);
        let level = num(&peak["dbfs"]);
        let x = L + W * log_pos(hz, nyq);
        let cy = y.y(level);
        let tx = x.clamp(L + 51., L + W - 51.);
        if level < y.lo || used.iter().any(|(a, _)| (a - tx).abs() < 38.) {
            continue;
        }
        let mut ty = cy - 38.;
        while used
            .iter()
            .any(|(a, b)| (a - tx).abs() < 111. && (b - ty).abs() < 46.)
        {
            ty -= 49.;
        }
        if ty < y.top + 15. {
            continue;
        }
        used.push((tx, ty));
        let _ = write!(
            fig.0,
            r##"<path d="M{x:.1} {cy:.1} L{tx:.1} {:.1}" stroke="#edd093" stroke-opacity=".9" stroke-width="1.3"/><circle cx="{x:.1}" cy="{cy:.1}" r="4.2" stroke="{AMBER}" fill="#101820" stroke-width="2.2"/><rect x="{:.1}" y="{:.1}" width="105" height="44" rx="3" fill="#0c141f" fill-opacity=".92"/>"##,
            ty + 20.,
            tx - 52.5,
            ty - 19.
        );
        fig.text(tx, ty - 1., &format!("{hz:.1} Hz"), 17, INK, "middle");
        fig.text(tx, ty + 18., &format!("{level:.1} dB"), 15, AMBER, "middle");
        if used.len() == 5 {
            break;
        }
    }
}
fn trace_key(fig: &mut Figure, x: f64, y: f64, color: &str, label: &str) {
    let _ = write!(
        fig.0,
        r#"<path d="M{x} {}h24" stroke="{color}" stroke-width="3"/>"#,
        y - 5.
    );
    fig.text(x + 34., y, label, 17, color, "start");
}

pub fn spectrum(file: &Path, v: &Value, ch: &str, dest: &Path) -> Result<()> {
    let reference = &v["reference"];
    let mut fig = Figure::new(
        "Spectrum",
        &format!("{}   ·   {}   ·   {}", label(file), ch, size_label(v)),
        &format!(
            "Peak   {} Hz     {} dBFS",
            metric(&v["peak_hz"]),
            metric(&v["peak_dbfs"])
        ),
        722,
    );
    let nyq = num(&v["sample_rate"]) / 2.;
    let max = [&v["hold_dbfs"], &reference["dbfs"]]
        .iter()
        .flat_map(|a| array(a))
        .filter_map(Value::as_f64)
        .fold(-120f64, f64::max);
    let hi = ((max / 12.).ceil() * 12.).max(0.);
    let y = Y {
        top: 148.,
        height: 423.,
        lo: hi - 120.,
        hi,
    };
    fig.chart_title(y, "Amplitude   /   dBFS");
    trace_key(&mut fig, 548., y.top - 17., AMBER, "Window RMS");
    trace_key(&mut fig, 729., y.top - 17., "#aab3ca", "Peak hold");
    if reference.is_object() {
        let source = Path::new(reference["source"].as_str().unwrap_or(""));
        trace_key(
            &mut fig,
            907.,
            y.top - 17.,
            CYAN,
            &format!(
                "Ref  {}",
                label(source).chars().take(17).collect::<String>()
            ),
        );
    }
    for i in 0..=20 {
        let d = y.lo + i as f64 * 6.;
        fig.line(L, y.y(d), L + W, y.y(d), "#1b2837");
    }
    for i in 0..=44 {
        let hz = 20. * 2f64.powf(i as f64 / 4.);
        if hz >= nyq {
            break;
        }
        let x = L + W * log_pos(hz, nyq);
        fig.line(x, y.top, x, y.bottom(), "#1b2837");
    }
    fig.freq(y, nyq, true);
    y.grid(&mut fig, 10);
    let _ = write!(fig.0, r#"<g opacity=".61">"#);
    curve(
        &mut fig,
        y,
        array(&v["hold_dbfs"]),
        "#aab3ca",
        nyq,
        false,
        false,
    );
    fig.0.push_str("</g>");
    if reference.is_object() {
        curve(
            &mut fig,
            y,
            array(&reference["dbfs"]),
            CYAN,
            nyq,
            false,
            false,
        );
    }
    curve(&mut fig, y, array(&v["dbfs"]), AMBER, nyq, true, false);
    peak_marks(&mut fig, y, v, nyq);
    fig.text(L, 641., "Frequency   /   Hz", 17, INK, "start");
    fig.text(
        L + W,
        641.,
        &format!(
            "Hann   ·   {} windows   ·   {:.2} Hz per bin",
            v["windows"],
            num(&v["bin_hz"])
        ),
        16,
        MUTED,
        "end",
    );
    let a = &v["summary"];
    fig.line(L, 657., L + W, 657., GRID);
    for (x, title, key, units) in [
        (0., "RMS", "rms_dbfs", "dBFS"),
        (280., "Centroid", "centroid_hz", "Hz"),
        (575., "95% below", "rolloff_95_hz", "Hz"),
    ] {
        fig.text(L + x, 691., title, 17, MUTED, "start");
        fig.text(
            L + x + 107.,
            691.,
            &format!("{} {units}", metric(&a[key])),
            18,
            INK,
            "start",
        );
    }
    fig.text(
        L + W,
        691.,
        if a["silent"] == true {
            "Silence"
        } else {
            "No tilt"
        },
        16,
        MUTED,
        "end",
    );
    fig.finish(dest)
}
fn range(values: &[Value], min_span: f64) -> (f64, f64) {
    let (lo, hi) = values
        .iter()
        .filter_map(Value::as_f64)
        .fold((0f64, 0f64), |(a, b), x| (a.min(x), b.max(x)));
    if hi - lo < min_span {
        let mid = (hi + lo) * 0.5;
        return (mid - min_span * 0.5, mid + min_span * 0.5);
    }
    let quantum = 10f64.powf((hi - lo).log10().floor() - 1.);
    (
        (lo / quantum).floor() * quantum,
        (hi / quantum).ceil() * quantum,
    )
}
pub fn response(file: &Path, v: &Value, ch: &str, dest: &Path) -> Result<()> {
    let mut fig = Figure::new(
        "Impulse response",
        &format!("{}   ·   {}   ·   {}", label(file), ch, size_label(v)),
        &format!(
            "Capture  {:.1} ms",
            1000. * num(&v["frames_used"]) / num(&v["sample_rate"])
        ),
        856,
    );
    let nyq = num(&v["sample_rate"]) / 2.;
    for (i, (key, title, color)) in [
        ("magnitude_db", "Magnitude   /   dB", AMBER),
        ("phase_deg", "Phase   /   degrees", CYAN),
        ("group_delay_samples", "Group delay   /   samples", ORANGE),
    ]
    .iter()
    .enumerate()
    {
        let values = array(&v[key]);
        let (lo, hi) = if i == 1 {
            (-180., 180.)
        } else {
            range(values, if i == 0 { 6. } else { 2. })
        };
        let y = Y {
            top: 144. + i as f64 * 222.,
            height: 156.,
            lo,
            hi,
        };
        fig.chart_title(y, title);
        fig.freq(y, nyq, i == 2);
        y.grid(&mut fig, 4);
        curve(&mut fig, y, values, color, nyq, false, i == 1);
    }
    fig.text(L, 819., "Frequency   /   Hz", 17, INK, "start");
    fig.text(
        L + W,
        819.,
        if num(&v["latency_samples"]) >= num(&v["frames_used"]) {
            "Reported latency exceeds this capture. Increase the FFT size."
        } else if num(&v["latency_samples"]) > 0. {
            "Spectral effect   ·   response depends on stimulus and frame alignment"
        } else {
            "Dual-mono impulse   ·   only linear time-invariant systems have a fixed response"
        },
        15,
        MUTED,
        "end",
    );
    fig.finish(dest)
}

fn heat(x: f64) -> [u8; 3] {
    const C: [[f64; 3]; 10] = [
        [3., 8., 18.],
        [7., 19., 43.],
        [14., 37., 74.],
        [34., 54., 98.],
        [80., 65., 108.],
        [152., 64., 74.],
        [213., 85., 39.],
        [246., 140., 38.],
        [255., 205., 89.],
        [255., 252., 202.],
    ];
    let f = x.clamp(0., 1.) * (C.len() - 1) as f64;
    let i = (f as usize).min(C.len() - 2);
    std::array::from_fn(|j| (C[i][j] + (C[i + 1][j] - C[i][j]) * (f - i as f64)).round() as u8)
}
pub fn spectrogram(file: &Path, v: &Value, ch: &str, dest: &Path, signal: &[f32]) -> Result<()> {
    let rows = array(&v["dbfs"]);
    let bins = num(&v["bins"]) as usize;
    let nyq = num(&v["sample_rate"]) * 0.5;
    let duration = ((rows.len() - 1) as f64 * num(&v["hop"]) + num(&v["window_frames"]))
        / num(&v["sample_rate"]);
    let mut fig = Figure::new(
        "Spectrogram",
        &format!("{}   ·   {}   ·   {}", label(file), ch, size_label(v)),
        &format!(
            "{} windows     {:.2} ms hop",
            rows.len(),
            1000. * num(&v["hop_seconds"])
        ),
        820,
    );
    let (w, h) = (W as usize, 423usize);
    let mut pixels = tiny_skia::Pixmap::new(w as u32, h as u32).context("raster")?;
    let y0 = 207.;
    let bottom = y0 + h as f64;
    let freq_pos = |f: f64| (f / 440.).ln_1p() / (nyq / 440.).ln_1p();
    let covered = (rows.len() - 1) * num(&v["hop"]) as usize + num(&v["window_frames"]) as usize;
    let max = signal[..covered]
        .iter()
        .fold(0f64, |m, x| m.max(x.abs() as f64))
        .max(1e-8);
    let mut wave = String::new();
    for i in 0..w {
        let a = covered * i / w;
        let b = (covered * (i + 1) / w).max(a + 1);
        let (min, maxi) = signal[a..b]
            .iter()
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), &v| {
                (lo.min(v), hi.max(v))
            });
        let _ = write!(
            wave,
            "M{} {:.1}V{:.1}",
            L + i as f64 + 0.5,
            146. - maxi as f64 * 36. / max - 0.5,
            146. - min as f64 * 36. / max + 0.5
        );
    }
    let _ = write!(
        fig.0,
        r#"<path d="{wave}" stroke="{CYAN}" stroke-width="1.1"/>"#
    );
    fig.text(L - 10., 150., "Audio", 15, MUTED, "end");
    // Assign every source bin and analysis window to at least one pixel.
    // Display peak bin level, never the sum of different frequency bins.
    let mut grid = vec![0u8; w * h];
    let freq = |b: f64| (h as f64 * freq_pos(nyq * b.max(0.) / (bins - 1) as f64)).round() as usize;
    let bands = (0..bins)
        .map(|k| {
            let a = freq(k as f64 - 0.5).min(h - 1);
            let b = freq(k as f64 + 0.5).min(h).max(a + 1);
            (h - b, h - a)
        })
        .collect::<Vec<_>>();
    for (i, row) in rows.iter().enumerate() {
        let boundary = |index: usize| {
            if index == 0 {
                return 0;
            }
            if index == rows.len() {
                return w;
            }
            let center = 0.5 * num(&v["window_frames"]) + (index as f64 - 0.5) * num(&v["hop"]);
            (center * w as f64 / covered as f64).round() as usize
        };
        let x0 = boundary(i).min(w - 1);
        let x1 = boundary(i + 1).max(x0 + 1).min(w);
        for (&(y1, y2), level) in bands.iter().zip(array(row)) {
            let p =
                (255. * (1. + level.as_f64().unwrap_or(-100.) / 100.).clamp(0., 1.)).round() as u8;
            for y in y1..y2 {
                for cell in &mut grid[y * w + x0..y * w + x1] {
                    *cell = (*cell).max(p);
                }
            }
        }
    }
    let colors: [_; 256] = std::array::from_fn(|i| heat(i as f64 / 255.));
    for (pixel, &idx) in pixels
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(&grid)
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
        0., 125., 300., 500., 800., 1200., 2000., 3000., 4500., 6500., 10000., 15000., 20000.,
        30000., 45000., 60000., 80000.,
    ]
    .into_iter()
    .filter(|&x| x <= nyq)
    {
        let y = bottom - h as f64 * freq_pos(hz);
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
    for (i, (key, title, color)) in [
        ("loudest", "Loudest", CYAN),
        ("brightest", "Brightest", AMBER),
        ("largest_change", "Largest change", ORANGE),
    ]
    .iter()
    .enumerate()
    {
        if let Some(t) = v["summary"][key]["time_s"].as_f64() {
            let x = L + W * t / duration;
            let _ = write!(
                fig.0,
                r#"<path d="M{x:.2} 106V197" stroke="{color}" stroke-width="1.8"/><path d="M{x:.2} 204l-6 -9h12Z" fill="{color}"/>"#
            );
            trace_key(
                &mut fig,
                L + i as f64 * 350.,
                701.,
                color,
                &format!("{title}   {t:.3} s"),
            );
        }
    }
    fig.text(L, 761., "Bin peak   /   dBFS", 17, INK, "start");
    let (left, width) = (304., W + L - 304.);
    for (i, &[r, g, b]) in colors.iter().enumerate() {
        let x = left + i as f64 * width / 256.;
        let _ = write!(
            fig.0,
            r#"<rect x="{x:.1}" y="744" width="4.4" height="17" fill="rgb({r},{g},{b})"/>"#
        );
    }
    for i in 0..=5 {
        fig.text(
            left + width * i as f64 / 5.,
            786.,
            &format!("{}", i * 20 - 100),
            15,
            MUTED,
            "middle",
        );
    }
    fig.finish(dest)
}

pub fn harmonics(file: &Path, v: &Value, ch: &str, dest: &Path) -> Result<()> {
    let items = array(&v["harmonics"]);
    let mut fig = Figure::new(
        "Harmonics",
        &format!(
            "{}   ·   {}   ·   {:.2} Hz",
            label(file),
            ch,
            num(&v["fundamental_hz"])
        ),
        &format!(
            "THD  {} dB     THD+N  {} dB",
            metric(&v["thd_db"]),
            metric(&v["thdn_db"])
        ),
        584,
    );
    let y = Y {
        top: 147.,
        height: 336.,
        lo: -140.,
        hi: 0.,
    };
    fig.chart_title(y, "Level relative to the fundamental   /   dBc");
    y.grid(&mut fig, 7);
    let dx = W / items.len().max(1) as f64;
    let width = (dx * 0.58).min(64.);
    for (i, part) in items.iter().enumerate() {
        let mid = L + (i as f64 + 0.5) * dx;
        let top = y.y(part["dbc"].as_f64().unwrap_or(y.lo));
        let h = y.bottom() - top;
        let color = if i == 0 {
            INK
        } else if i % 2 == 0 {
            AMBER
        } else {
            CYAN
        };
        let _ = write!(
            fig.0,
            r#"<rect x="{:.2}" y="{top:.2}" width="{width:.2}" height="{h:.2}" fill="{color}"/>"#,
            mid - width * 0.5
        );
        if items.len() < 33 || i % 4 == 0 {
            fig.text(
                mid,
                y.bottom() + 27.,
                &part["order"].to_string(),
                15,
                MUTED,
                "middle",
            );
        }
    }
    fig.text(L, 551., "Harmonic order", 17, INK, "start");
    fig.text(
        L + W,
        551.,
        "Fundamental in white    /    even in cyan    /    odd in amber",
        16,
        MUTED,
        "end",
    );
    fig.finish(dest)
}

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
        height: 142.,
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
pub fn waveform(file: &Path, m: &Value, a: &Audio, dest: &Path) -> Result<()> {
    let secs = a.frames() as f64 / a.rate as f64;
    let mut fig = Figure::new(
        "Waveform",
        &format!("{}   ·   {} Hz   ·   {:.3} s", label(file), a.rate, secs),
        &format!(
            "{} LUFS     {} dBTP",
            metric(&m["lufs"]),
            metric(&m["true_peak_dbtp"])
        ),
        575,
    );
    let scale = (num(&m["peak"]) * 10.).ceil().max(1.) / 10.;
    envelope(
        &mut fig,
        145.,
        &a.left,
        scale,
        "Left   /   linear amplitude",
        secs,
        (AMBER, false),
    );
    envelope(
        &mut fig,
        346.,
        &a.right,
        scale,
        "Right   /   linear amplitude",
        secs,
        (CYAN, true),
    );
    fig.text(L, 553., "Time", 17, INK, "start");
    fig.text(
        L + W,
        553.,
        &format!(
            "{} clipped samples    ·    correlation {}",
            m["clipped_samples"],
            metric(&m["correlation"])
        ),
        16,
        MUTED,
        "end",
    );
    fig.finish(dest)
}

pub fn comparison(a: &Audio, b: &Audio, v: &Value, dest: &Path) -> Result<()> {
    let mut fig = Figure::new(
        "Spectral change",
        &format!("{} Hz   ·   both channels   ·   B relative to A", a.rate),
        &format!(
            "A  {} LUFS     B  {} LUFS",
            metric(&v["a"]["lufs"]),
            metric(&v["b"]["lufs"])
        ),
        766,
    );
    let bands = array(&v["spectral_change"]["bands"]);
    let max = bands
        .iter()
        .filter_map(|v| v["delta_db"].as_f64())
        .fold(3.0_f64, |acc, v| acc.max(v.abs()))
        .ceil();
    let axis = Y {
        top: 148.,
        height: 196.,
        lo: -max,
        hi: max,
    };
    fig.chart_title(axis, "Band level change   /   dB");
    axis.grid(&mut fig, 4);
    let dx = W / bands.len().max(1) as f64;
    let zero = axis.y(0.);
    for (i, band) in bands.iter().enumerate() {
        let x = L + dx * (i as f64 + 0.5);
        let delta = band["delta_db"].as_f64();
        let label = if let Some(d) = delta {
            if d.abs() < 0.005 {
                "0.00".to_owned()
            } else {
                format!("{d:+.2}")
            }
        } else {
            "–".to_string()
        };
        let pos = axis.y(delta.unwrap_or(0.));
        let fill = if pos < zero { AMBER } else { ORANGE };
        let _ = write!(
            fig.0,
            r#"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" fill="{fill}"/>"#,
            x - dx * 0.32,
            pos.min(zero),
            dx * 0.64,
            (pos - zero).abs()
        );
        fig.text(x, axis.bottom() + 26., &label, 18, INK, "middle");
        fig.text(
            x,
            axis.bottom() + 50.,
            &format!(
                "{}–{} Hz",
                hz_label(num(&band["low_hz"])),
                hz_label(num(&band["high_hz"]))
            ),
            15,
            MUTED,
            "middle",
        );
    }
    // Choose the channel with the larger residual energy. A right-only
    // change must not disappear just because the left input is unchanged.
    let residual_energy = |x: &[f32], y: &[f32]| {
        x.iter()
            .zip(y)
            .map(|(&a, &b)| (a as f64 - b as f64).powi(2))
            .sum::<f64>()
    };
    let use_right = residual_energy(&a.right, &b.right) > residual_energy(&a.left, &b.left);
    let (first, second, ch) = if use_right {
        (&a.right, &b.right, "right")
    } else {
        (&a.left, &b.left, "left")
    };
    let diff = first
        .iter()
        .zip(second)
        .map(|(x, y)| y - x)
        .collect::<Vec<_>>();
    let peak = diff.iter().fold(0f64, |m, x| m.max(x.abs() as f64));
    let scale = if peak < 0.000001 { 0.01 } else { peak };
    envelope(
        &mut fig,
        475.,
        &diff,
        scale,
        &format!("Residual B minus A   /   {ch}, linear amplitude"),
        a.frames() as f64 / a.rate as f64,
        (CYAN, true),
    );
    let lag = &v["spectral_change"]["lag"];
    let label = if let Some(n) = lag["samples"].as_i64() {
        format!("Raw, no shift applied    ·    estimated lag {n:+} samples")
    } else {
        "Raw, no shift applied".to_owned()
    };
    fig.text(L, 708., &label, 16, MUTED, "start");
    fig.text(
        L + W,
        708.,
        &format!(
            "Difference  {} dBFS     ·     level match  {} dB",
            metric(&v["difference_dbfs"]),
            metric(&v["match_gain_db"])
        ),
        16,
        INK,
        "end",
    );
    fig.finish(dest)
}

/// Sampled transfer at individual test tones. Lines are visual guides only.
pub fn probe(file: &Path, v: &Value, dest: &Path) -> Result<()> {
    let rows = array(&v["rows"]);
    let rate = num(&v["rate"]);
    let n = 1 + rows
        .iter()
        .map(|r| num(&r["series"]) as usize)
        .max()
        .unwrap_or(0);
    let colors = [
        AMBER, CYAN, ORANGE, "#b99afb", "#9ee7be", "#f5afd4", "#94b8ff", "#faf9ec",
    ];
    ensure!(
        n <= colors.len(),
        "overlay at most eight settings per figure, or omit --plot for the entire grid"
    );
    let title = if v["together"] == true {
        "Simultaneous tones"
    } else {
        "Single-tone passes"
    };
    let mut fig = Figure::new(
        "Measured gain",
        &format!("{}   ·   {:.0} Hz   ·   {}", label(file), rate, title),
        &format!(
            "{} tones    ·    {} samples aligned",
            v["count"], v["latency_samples"]
        ),
        720 + 32 * n.div_ceil(2) as u32,
    );
    let mut lo = -1f64;
    let mut hi = 1f64;
    for r in rows {
        for ch in ["left", "right"] {
            if let Some(g) = r[ch]["gain_db"].as_f64() {
                lo = lo.min(g.floor());
                hi = hi.max(g.ceil());
            }
        }
    }
    let step = ((hi - lo) / 6.).ceil().max(1.);
    lo = step * (lo / step).floor();
    hi = step * (hi / step).ceil();
    for (i, ch) in ["left", "right"].into_iter().enumerate() {
        let y = Y {
            top: 145. + 250. * i as f64,
            height: 190.,
            lo,
            hi,
        };
        fig.chart_title(
            y,
            if i == 0 {
                "Left   /   dB"
            } else {
                "Right   /   dB"
            },
        );
        fig.freq(y, rate / 2., i == 1);
        y.grid(&mut fig, ((hi - lo) / step).round() as u32);
        for (series, color) in colors.iter().take(n).enumerate() {
            let mut points = rows
                .iter()
                .filter(|r| r["series"] == series)
                .collect::<Vec<_>>();
            points.sort_by(|a, b| num(&a["hz"]).total_cmp(&num(&b["hz"])));
            let mut previous = None;
            for row in points {
                let x = L + W * log_pos(num(&row["hz"]), rate / 2.);
                if let Some(db) = row[ch]["gain_db"].as_f64() {
                    let y = y.y(db);
                    if let Some((a, b)) = previous {
                        fig.line(a, b, x, y, color);
                    }
                    let _ = write!(
                        fig.0,
                        r#"<circle cx="{x:.2}" cy="{y:.2}" r="4.6" fill="{color}"/>"#
                    );
                    previous = Some((x, y));
                } else {
                    fig.text(x, y.bottom() - 6., "×", 22, color, "middle");
                    previous = None;
                }
            }
        }
    }
    fig.text(L, 655., "Frequency   /   Hz", 17, INK, "start");
    fig.text(
        L + W,
        655.,
        "Measured dots   ·   × unresolved   ·   lines guide the eye",
        16,
        MUTED,
        "end",
    );
    for (series, color) in colors.iter().take(n).enumerate() {
        if let Some(row) = rows.iter().find(|r| r["series"] == series) {
            let label = format!(
                "{:.1} dBFS/tone   {}",
                num(&row["input_dbfs"]),
                row["settings"].as_str().unwrap_or("")
            );
            let short = if label.chars().count() > 48 {
                format!("{}…", label.chars().take(47).collect::<String>())
            } else {
                label
            };
            trace_key(
                &mut fig,
                L + (series % 2) as f64 * 530.,
                699. + (series / 2) as f64 * 32.,
                color,
                &short,
            );
        }
    }
    fig.finish(dest)
}

/// Reverse cumulative stereo energy and the two independent peak envelopes.
pub fn decay(file: &Path, v: &Value, a: &Audio, dest: &Path) -> Result<()> {
    let seconds = num(&v["seconds"]);
    let n = a.frames();
    let max = a
        .left
        .iter()
        .chain(&a.right)
        .map(|x| x.abs() as f64)
        .fold(0f64, f64::max)
        .max(1e-12);
    let total = num(&v["total_energy"]);
    let mut f = Figure::new(
        "Echoes and decay",
        &format!(
            "{}    ·    {} Hz    ·    {:.3} s    ·    {} attacks",
            label(file),
            a.rate,
            seconds,
            v["event_count"]
        ),
        &v["regular_spacing_ms"].as_f64().map_or_else(
            || "Captured stereo energy".to_owned(),
            |x| format!("{x:.2} ms spacing"),
        ),
        770,
    );
    let levels = Y {
        top: 146.,
        height: 230.,
        lo: -96.,
        hi: 0.,
    };
    let tail = Y {
        top: 456.,
        height: 196.,
        lo: -96.,
        hi: 0.,
    };
    f.chart_title(levels, "Peak level from strongest sample   /   dB");
    trace_key(&mut f, 937., levels.top - 17., CYAN, "Left");
    trace_key(&mut f, 1032., levels.top - 17., AMBER, "Right");
    f.chart_title(tail, "Remaining energy in capture   /   dB");
    for y in [levels, tail] {
        y.grid(&mut f, 6);
        f.time(y, seconds, true);
    }
    if total > 0. {
        let cols = (W as usize * 2).min(n);
        let mut paths = [String::new(), String::new(), String::new()];
        let mut energy = 0.;
        for i in (0..cols).rev() {
            let mut peaks = [0f64; 2];
            for j in i * n / cols..(i + 1) * n / cols {
                let (l, r) = (a.left[j].abs() as f64, a.right[j].abs() as f64);
                peaks[0] = peaks[0].max(l);
                peaks[1] = peaks[1].max(r);
                energy += (l * l + r * r) * 0.5;
            }
            let x = L + W * i as f64 / cols as f64;
            for (ch, p) in peaks.into_iter().enumerate() {
                let db = 20. * (p / max).max(1e-6).log10();
                if db > levels.lo {
                    let _ = write!(
                        paths[ch],
                        "M{x:.2} {:.2}V{:.2}",
                        levels.bottom(),
                        levels.y(db)
                    );
                }
            }
            let db = 10. * (energy / total).max(1e-12).log10();
            let _ = write!(
                paths[2],
                "{} {x:.2} {:.2}",
                if i + 1 == cols { "M" } else { "L" },
                tail.y(db)
            );
        }
        for (i, p) in paths.iter().enumerate() {
            let color = [CYAN, AMBER, AMBER][i];
            let (opacity, width) = if i == 2 { (1., 2.) } else { (0.67, 0.88) };
            let _ = write!(
                f.0,
                r#"<path d="{p}" stroke="{color}" stroke-width="{width}" opacity="{opacity}" fill="none"/>"#
            );
        }
        for event in array(&v["events"]) {
            let x = L + W * num(&event["time_s"]) / seconds;
            let y = levels.y(num(&event["relative_db"]));
            let _ = write!(
                f.0,
                r#"<circle cx="{x:.2}" cy="{y:.2}" r="4" fill="{INK}"/>"#
            );
        }
    } else {
        f.text(
            L + W / 2.,
            levels.top + 98.,
            "Silent capture",
            22,
            MUTED,
            "middle",
        );
    }
    let foot = if array(&v["warnings"]).is_empty() {
        "Observed energy only    ·    No extrapolation beyond capture".to_owned()
    } else {
        array(&v["warnings"])
            .iter()
            .filter_map(|w| w.as_str())
            .map(|s| s.replace('_', " "))
            .take(3)
            .collect::<Vec<_>>()
            .join("    ·    ")
    };
    f.text(L, 732., &foot, 17, MUTED, "start");
    f.finish(dest)
}

/// A single column always denotes the same independent setting across panels.
/// Never connect adjacent rows, as two axes can change between consecutive rows.
pub fn sweep(file: &Path, v: &Value, dest: &Path) -> Result<()> {
    let a = array(&v["rows"]);
    let size = a.len();
    let mut f = Figure::new(
        "Parameter sweep",
        &format!(
            "{}    ·    {} Hz    ·    {:.2} s per setting    ·    source order",
            label(file),
            v["rate"],
            num(&v["frames"]) / num(&v["rate"])
        ),
        &format!("{size} trials    ·    {} clipped", v["clipped_settings"]),
        950,
    );
    let step = W / size as f64;
    let dx = |i: usize| L + step * (i as f64 + 0.5);
    for (j, (key, title, color)) in [
        ("lufs", "Integrated loudness   /   LUFS", CYAN),
        ("true_peak_dbtp", "True peak   /   dBTP", AMBER),
        ("correlation", "Left–right correlation", CYAN),
        ("mono_loss_db", "Level loss on mono fold   /   dB", AMBER),
    ]
    .into_iter()
    .enumerate()
    {
        let mut vals = a.iter().map(|r| r[key].clone()).collect::<Vec<_>>();
        if key == "true_peak_dbtp" {
            vals.push(0.into());
        }
        let (lo, hi) = if key == "correlation" {
            (-1., 1.)
        } else if !vals.iter().any(Value::is_number) {
            (0., 1.)
        } else {
            let a = vals
                .iter()
                .filter_map(Value::as_f64)
                .fold(f64::INFINITY, f64::min);
            let b = vals
                .iter()
                .filter_map(Value::as_f64)
                .fold(f64::NEG_INFINITY, f64::max);
            let step = ((b - a) / 4.).ceil().max(1.);
            let mid = ((b + a) * 0.5).round();
            (
                (mid - 2. * step).min(a.floor()),
                (mid + 2. * step).max(b.ceil()),
            )
        };
        let y = Y {
            top: 139. + 190. * j as f64,
            height: 133.,
            lo,
            hi,
        };
        f.chart_title(y, title);
        y.grid(&mut f, 4);
        if y.lo < 0. && y.hi > 0. {
            f.line(L, y.y(0.), L + W, y.y(0.), MUTED);
        }
        let mut labels = None;
        for (i, row) in a.iter().enumerate() {
            let x = dx(i);
            let c = if row["clipped_samples"].as_u64().unwrap_or_default() > 0
                || row["faults"].as_u64().unwrap_or_default() > 0
            {
                ORANGE
            } else {
                color
            };
            if let Some(value) = row[key].as_f64() {
                let rad = (step * 0.22).clamp(1., 5.);
                let _ = write!(
                    f.0,
                    r#"<circle cx="{x:.2}" cy="{:.2}" r="{rad:.2}" fill="{c}"><title>{}: {:.4}</title></circle>"#,
                    y.y(value),
                    escape(row["settings"].as_str().unwrap_or("")),
                    value
                );
            } else if size <= 50 {
                f.text(x, y.bottom() - 3., "×", 17, MUTED, "middle");
            }
            if j == 3 && labels.is_none_or(|a| x - a >= 56.) {
                f.text(
                    x,
                    y.bottom() + 26.,
                    &format!("{}", i + 1),
                    16,
                    MUTED,
                    "middle",
                );
                labels = Some(x);
            }
        }
        let b = &v["ranges"][key];
        if b["min"].is_array() {
            let describe = |which: &str| {
                format!(
                    "{:.2}  {}",
                    num(&b[which][0]),
                    b[which][1]
                        .as_str()
                        .unwrap_or("")
                        .chars()
                        .take(25)
                        .collect::<String>()
                )
            };
            f.text(
                L + W,
                y.top - 17.,
                &format!("min {}     ·     max {}", describe("min"), describe("max")),
                16,
                MUTED,
                "end",
            );
        }
    }
    f.text(
        L,
        917.,
        "Setting number   /   table row + 1",
        17,
        INK,
        "start",
    );
    f.text(
        L + W,
        917.,
        "Orange marks clipping or recovery    ·    × unavailable",
        16,
        MUTED,
        "end",
    );
    f.finish(dest)
}
