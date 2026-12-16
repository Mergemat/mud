//! Self-contained measurement figures. SVG holds paths plus one embedded PNG
//! for a spectrogram. PNG is rasterized from that exact same document.
use crate::audio::{Audio, write_file};
mod change;
pub use change::comparison;
mod heatmap;
mod repeats;
mod spatial;
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use heatmap::Heatmap;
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
            let tick = if val == 0. {
                "0".into()
            } else if val.abs() >= 1e6 {
                format!("{val:.1e}")
            } else if val.abs() >= 10000. {
                format!("{:.1}k", val / 1000.)
            } else if val.abs() < 0.001 {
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
    draw_curve(
        fig,
        y,
        (values.len(), |i: usize| values[i].as_f64()),
        color,
        nyq,
        fill,
        phase,
    );
}
fn draw_curve(
    fig: &mut Figure,
    y: Y,
    (len, value): (usize, impl Fn(usize) -> Option<f64>),
    color: &str,
    nyq: f64,
    fill: bool,
    phase: bool,
) {
    if len == 0 {
        return;
    }
    let step = nyq / (len - 1).max(1) as f64;
    let x = |k: usize| W * log_pos(k as f64 * step, nyq);
    let mut d = String::new();
    let mut dots = String::new();
    let mut pending: Option<(f64, f64)> = None;
    let mut finish_dot = |point: &mut Option<(f64, f64)>| {
        // An SVG move alone paints nothing, even with a round line cap.
        if let Some((x, y)) = point.take() {
            let _ = write!(dots, "M{x:.2} {y:.2}h.01");
        }
    };
    // Detect gaps and phase wraps on the original grid, before reducing
    // a column to its first, lowest, highest and final valid observations.
    let mut prev = None;
    let mut segment = 0usize;
    let mut drawn = None;
    let mut i = 0;
    while i < len {
        let pixel = (x(i) * 2.) as usize;
        let mut column: Option<[(usize, f64, usize); 4]> = None;
        while i < len && (x(i) * 2.) as usize == pixel {
            let k = i;
            i += 1;
            let Some(v) = value(k).or_else(|| fill.then_some(y.lo)) else {
                prev = None;
                continue;
            };
            if prev.is_none_or(|p: f64| phase && (v - p).abs() > 180.) {
                segment += 1;
            }
            prev = Some(v);
            let point = (k, v, segment);
            let samples = column.get_or_insert([point; 4]);
            if v < samples[1].1 {
                samples[1] = point;
            }
            if v > samples[2].1 {
                samples[2] = point;
            }
            samples[3] = point;
        }
        let Some(mut points) = column else { continue };
        points.sort_unstable_by_key(|p| p.0);
        for (j, &(k, v, branch)) in points.iter().enumerate() {
            if j > 0 && points[j - 1].0 == k {
                continue;
            }
            let (xp, yp) = (L + x(k), y.y(v));
            if drawn == Some(branch) {
                if let Some((a, b)) = pending.take() {
                    let _ = write!(d, "M{a:.2} {b:.2}");
                }
                let _ = write!(d, "L{xp:.2} {yp:.2}");
            } else {
                finish_dot(&mut pending);
                pending = Some((xp, yp));
            }
            drawn = Some(branch);
        }
    }
    finish_dot(&mut pending);
    if !dots.is_empty() {
        let _ = write!(
            fig.0,
            r#"<path d="{dots}" fill="none" stroke="{color}" stroke-width="3.2" stroke-linecap="round"/>"#
        );
    }
    if d.is_empty() {
        return;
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
        r#"<path d="{d}" fill="none" stroke="{color}" stroke-width="1.85" stroke-linejoin="round" stroke-linecap="round"/>"#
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

fn spectrum_top(max: f64) -> f64 {
    if !max.is_finite() {
        return 0.;
    }
    if max < -60. {
        (max / 12.).ceil() * 12. + 12.
    } else {
        (max / 12.).ceil().max(0.) * 12.
    }
}

pub fn spectrum(file: &Path, v: &Value, ch: &str, dest: &Path) -> Result<()> {
    let reference = &v["reference"];
    let mut fig = Figure::new(
        "Spectrum",
        &format!("{}   ·   {}   ·   {}", label(file), ch, size_label(v)),
        &if v["peak_hz"].is_number() {
            format!(
                "Peak   {} Hz     {} dBFS",
                metric(&v["peak_hz"]),
                metric(&v["peak_dbfs"])
            )
        } else if v["summary"]["silent"] == true {
            "Silence".to_owned()
        } else {
            "No distinct tonal peak".to_owned()
        },
        if ch == "stereo" { 1434 } else { 722 },
    );
    let nyq = num(&v["sample_rate"]) / 2.;
    let max = [&v["hold_dbfs"], &reference["dbfs"]]
        .iter()
        .flat_map(|a| array(a))
        .filter_map(Value::as_f64)
        .fold(f64::NEG_INFINITY, f64::max);
    let hi = spectrum_top(max);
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
    let biased = v["summary"]["window_bias_db"].is_number();
    fig.text(
        L,
        641.,
        &format!("Clip RMS   {} dBFS", metric(&v["summary"]["clip_rms_dbfs"])),
        17,
        if biased { ORANGE } else { INK },
        "start",
    );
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
        (0., "Hann RMS", "rms_dbfs", "dBFS"),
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
        } else if biased {
            "Check transients"
        } else {
            "No tilt"
        },
        16,
        if biased { ORANGE } else { MUTED },
        "end",
    );
    if ch == "stereo" {
        spatial::draw(&mut fig, v, nyq)?;
    }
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
        let valid = values.iter().filter(|v| v.is_number()).count();
        if valid < values.len() {
            fig.text(
                L + W,
                y.top - 17.,
                &format!(
                    "{valid} of {} bins     ·     gaps at {}",
                    values.len(),
                    if i == 0 {
                        "nulls"
                    } else {
                        "unsupported magnitudes"
                    }
                ),
                16,
                MUTED,
                "end",
            );
        }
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
pub fn spectrogram(
    file: &Path,
    v: &Value,
    ch: &str,
    dest: &Path,
    signal: &[f32],
    right: Option<&[f32]>,
) -> Result<()> {
    let rows = array(&v["dbfs"]);
    let bins = num(&v["bins"]) as usize;
    let nyq = num(&v["sample_rate"]) * 0.5;
    let frames = signal.len();
    let duration = frames as f64 / num(&v["sample_rate"]);
    let mut fig = Figure::new(
        "Spectrogram",
        &format!("{}   ·   {}   ·   {}", label(file), ch, size_label(v)),
        &format!(
            "{} windows     {:.2} ms hop",
            rows.len(),
            1000. * num(&v["hop_seconds"])
        ),
        if v["unmeasured"].is_object() {
            846
        } else {
            820
        },
    );
    let (w, h) = (W as usize, 423usize);
    let max_bin = rows
        .iter()
        .flat_map(array)
        .filter_map(Value::as_f64)
        .fold(f64::NEG_INFINITY, f64::max);
    let ceiling = if !max_bin.is_finite() || (-45.0..=0.0).contains(&max_bin) {
        0
    } else {
        (max_bin / 10.).ceil() as i32 * 10
    };
    let image = Heatmap {
        top: 207.,
        rows: h,
        knee: 440.,
        nyq,
        ceiling,
    };
    let covered = frames - num(&v["unused_tail_frames"]) as usize;
    let extent = (covered * w).div_ceil(frames).clamp(1, w);
    let samples = |a: usize, b: usize| {
        signal[a..b]
            .iter()
            .chain(right.map(|r| &r[a..b]).unwrap_or_default().iter())
    };
    let peak = samples(0, frames).fold(0f64, |m, x| m.max(x.abs() as f64));
    let max = if peak > 0. { peak } else { 1. };
    let mut wave = String::new();
    for i in 0..w {
        let a = frames * i / w;
        let b = (frames * (i + 1) / w).max(a + 1);
        let (min, maxi) = samples(a, b).fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), &v| {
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
    fig.text(L - 10., 126., "Peak", 14, MUTED, "end");
    fig.text(
        L - 10.,
        148.,
        &wave::lab::db(peak).map_or_else(|| "−∞".into(), |d| format!("{d:.2}")),
        15,
        CYAN,
        "end",
    );
    fig.text(L - 10., 168., "dBFS", 14, MUTED, "end");
    if num(&v["leading_frames"]) > 0. {
        fig.text(
            L + W,
            84.,
            "Edge windows use the available samples",
            15,
            MUTED,
            "end",
        );
    }
    // Assign every source bin and analysis window to at least one pixel.
    // Display peak bin level, never the sum of different frequency bins.
    let mut grid = vec![0u8; w * h];
    let mut measured = vec![false; w];
    let freq =
        |b: f64| (h as f64 * image.freq(nyq * b.max(0.) / (bins - 1) as f64)).round() as usize;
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
                return extent;
            }
            let center = 0.5 * num(&v["window_frames"]) - num(&v["leading_frames"])
                + (index as f64 - 0.5) * num(&v["hop"]);
            (center * w as f64 / frames as f64).round() as usize
        };
        // Sparse STFTs have real holes. Do not assign a missed impulse to
        // the nearest measured window.
        let gap = num(&v["gap_frames"]) > 0.;
        let hop = num(&v["hop"]) as usize;
        let x0 = if gap {
            (i * hop * w / frames).min(w - 1)
        } else {
            boundary(i).min(w - 1)
        };
        let x1 = if gap {
            ((i * hop + num(&v["window_frames"]) as usize) * w)
                .div_ceil(frames)
                .min(w)
        } else {
            boundary(i + 1).max(x0 + 1).min(w)
        };
        measured[x0..x1].fill(true);
        for (&(y1, y2), level) in bands.iter().zip(array(row)) {
            // Digital zero has no finite decibel value. On an adaptive
            // palette even −160 dBFS may be the brightest color.
            let Some(db) = level.as_f64() else { continue };
            let p = image.color(db);
            if p == 0 {
                continue;
            }
            for y in y1..y2 {
                for cell in &mut grid[y * w + x0..y * w + x1] {
                    *cell = (*cell).max(p);
                }
            }
        }
    }
    image.draw(&mut fig, duration, grid.into_iter())?;
    if v["unmeasured"].is_object() {
        // Preserve the whole time axis. Never color a gap like measured silence.
        fig.0.push_str(r##"<defs><pattern id="gap" patternUnits="userSpaceOnUse" width="6" height="6"><rect width="6" height="6" fill="#312c36"/><path d="M0 6L6 0" stroke="#856657" stroke-width="1"/></pattern></defs>"##);
        let mut i = 0;
        while i < w {
            if measured[i] {
                i += 1;
                continue;
            }
            let start = i;
            while i < w && !measured[i] {
                i += 1;
            }
            let _ = write!(
                fig.0,
                r#"<rect x="{}" y="207" width="{}" height="{h}" fill="url(#gap)"/>"#,
                L + start as f64,
                i - start
            );
        }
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
    image.scale(&mut fig, 744.);
    if let Some(unseen) = v.get("unmeasured") {
        let peak = if let Some(db) = unseen["peak_dbfs"].as_f64() {
            format!(
                "   ·   peak {db:.2} dBFS at {:.6} s",
                num(&unseen["peak_s"])
            )
        } else {
            "   ·   silent".into()
        };
        fig.text(
            L,
            820.,
            &format!(
                "{} unmeasured frames   ·   {} per gap   ·   {} at end{peak}",
                unseen["frames"], v["gap_frames"], v["unused_tail_frames"]
            ),
            16,
            ORANGE,
            "start",
        );
    }
    fig.finish(dest)
}

mod levels;
pub use levels::waveform;
mod partials;
pub use partials::harmonics;

/// Sampled transfer at individual test tones. Lines are visual guides only.
pub fn probe(file: &Path, v: &Value, dest: &Path) -> Result<()> {
    let rows = array(&v["rows"]);
    let rates = array(&v["rates"]);
    // The tone set is valid at every rate. Use their common display range.
    let rate = rates
        .iter()
        .map(num)
        .reduce(f64::min)
        .unwrap_or_else(|| num(&v["rate"]));
    let subtitle = if rates.len() > 1 {
        format!("{} sample rates", rates.len())
    } else {
        format!("{rate:.0} Hz")
    };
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
        "overlay at most eight series (rates × levels × settings × windows) per figure, or omit --plot for the entire grid"
    );
    let title = if v["together"] == true {
        "Simultaneous tones"
    } else {
        "Single-tone passes"
    };
    let mut fig = Figure::new(
        "Measured gain",
        &format!("{}   ·   {}   ·   {}", label(file), subtitle, title),
        &format!(
            "{} measurements    ·    {} samples aligned",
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
            let mut label = String::new();
            if rates.len() > 1 {
                let _ = write!(label, "{} Hz  ", row["rate"]);
            }
            if !rates.is_empty() {
                let _ = write!(
                    label,
                    "{:.5}–{:.5}s  ",
                    num(&row["start_s"]),
                    num(&row["end_s"])
                );
            }
            let _ = write!(
                label,
                "{:.1} dBFS  {}",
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
        if v["periods"].is_array() { 1490 } else { 770 },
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
    let y = if v["periods"].is_array() {
        repeats::draw(&mut f, v, seconds);
        1455.
    } else {
        732.
    };
    f.text(L, y, &foot, 17, MUTED, "start");
    f.finish(dest)
}

/// A single column always denotes the same independent setting across panels.
/// Never connect adjacent rows, as two axes can change between consecutive rows.
pub fn sweep(file: &Path, v: &Value, dest: &Path) -> Result<()> {
    let a = array(&v["rows"]);
    let size = a.len();
    let subtitle = if v["input_count"] == 1 {
        format!(
            "{}    ·    {} Hz    ·    {:.2} s per setting    ·    source order",
            label(file),
            v["rate"],
            num(&v["frames"]) / num(&v["rate"])
        )
    } else {
        format!(
            "{}   ·   {} settings per input    ·    {} inputs in order",
            label(file),
            v["conditions"],
            v["input_count"]
        )
    };
    let worst = crate::experiments::worst_mono_text(&v["worst_mono"]);
    let mut f = Figure::new(
        "Parameter sweep",
        &subtitle,
        &format!("{size} trials    ·    {} clipped", v["clipped_settings"]),
        if worst.is_some() { 985 } else { 950 },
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
        if key == "mono_loss_db" {
            vals.extend(a.iter().map(|r| r["worst_mono"]["loss_db"].clone()));
            vals.push(0.into());
        }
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
            if key == "mono_loss_db" {
                (0., (b / 4.).ceil().max(0.25) * 4.)
            } else {
                (
                    (mid - 2. * step).min(a.floor()),
                    (mid + 2. * step).max(b.ceil()),
                )
            }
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
            let group = v["conditions"].as_u64().unwrap_or(1) as usize;
            if i > 0 && i % group == 0 {
                f.line(x - 0.5 * step, y.top, x - 0.5 * step, y.bottom(), MUTED);
            }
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
            if key == "mono_loss_db" {
                let window = &row["worst_mono"];
                let r = (step * 0.36).clamp(2., 7.);
                if window["mono_null"] == true {
                    f.text(x, y.top + 9., "∞", 16, ORANGE, "middle");
                } else if let Some(loss) = window["loss_db"].as_f64() {
                    let y = y.y(loss);
                    let _ = write!(
                        f.0,
                        r#"<path d="M{x} {}l{r} {r} -{r} {r} -{r} -{r}Z" fill="none" stroke="{CYAN}" stroke-width="1.5"><title>{}: {loss:.3} dB at {:.3}–{:.3} s</title></path>"#,
                        y - r,
                        escape(row["settings"].as_str().unwrap_or("")),
                        num(&window["start_s"]),
                        num(&window["end_s"])
                    );
                }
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
    f.text(L, 917., "Setting number   /   row + 1", 17, INK, "start");
    f.text(
        L + W,
        917.,
        "Orange marks clipping or recovery    ·    × unavailable",
        16,
        MUTED,
        "end",
    );
    if let Some(worst) = worst {
        f.text(
            L,
            951.,
            &worst.chars().take(80).collect::<String>(),
            16,
            CYAN,
            "start",
        );
        // Keep the key independent of font coverage in the rasterizer.
        let _ = write!(
            f.0,
            r#"<path d="M893 940l6 6 -6 6 -6 -6Z" fill="none" stroke="{CYAN}" stroke-width="1.5"/>"#
        );
        f.text(
            910.,
            951.,
            "Worst 100 ms     ∞  mono null",
            16,
            CYAN,
            "start",
        );
    }
    f.finish(dest)
}
