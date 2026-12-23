//! Two aligned native plots. The signal envelopes, time, frequency and
//! magnitude scales are shared so a gain change remains visible.
use super::{view::Panel, *};

pub(super) const HEIGHT: usize = 406;
const TOP: f64 = 76.;
const STRIDE: f64 = HEIGHT as f64 + TOP + 36.;

pub(super) fn envelope(signal: &[f32], right: Option<&[f32]>) -> Vec<[f32; 2]> {
    let cols = WIDTH.min(signal.len());
    (0..cols)
        .map(|i| {
            let frames = i * signal.len() / cols..(i + 1) * signal.len() / cols;
            let other = right.map_or(&[][..], |r| &r[frames.clone()]);
            signal[frames]
                .iter()
                .chain(other)
                .fold([f32::INFINITY, f32::NEG_INFINITY], |[lo, hi], &sample| {
                    [lo.min(sample), hi.max(sample)]
                })
        })
        .collect()
}

fn waveform(fig: &mut Figure, center: f64, peaks: &[[f32; 2]], gain: f64) {
    let mut d = String::new();
    for (i, &[lo, hi]) in peaks.iter().enumerate() {
        let x = L + W * (i as f64 + 0.5) / peaks.len() as f64;
        let _ = write!(
            d,
            "M{x:.2} {:.2}V{:.2}",
            center - hi as f64 * gain - 0.25,
            center - lo as f64 * gain + 0.25
        );
    }
    fig.line(L, center, L + W, center, GRID);
    let _ = write!(
        fig.0,
        r#"<path d="{d}" stroke="{CYAN}" stroke-width="0.56"/>"#
    );
}

pub(super) fn draw(
    dest: &Path,
    map: &mut Heatmap,
    duration: f64,
    source: &Spectrogram<'_>,
    panels: &[Panel],
    diff: bool,
) -> Result<()> {
    let delta_top = TOP + STRIDE + HEIGHT as f64 + 155.;
    let mut fig = Figure::new(
        "Spectrogram comparison",
        (if diff { delta_top } else { TOP + STRIDE } + HEIGHT as f64 + 112.) as u32,
    );
    let scale = panels
        .iter()
        .flat_map(|p| p.peaks.iter().flatten())
        .map(|v| v.abs())
        .fold(0., f32::max);
    let gain = if scale == 0. { 0. } else { 16. / scale as f64 };
    let method = match source.fixed {
        Some((n, _)) => format!("{n} point Hann · hop {}", source.grid["hop"]),
        None => "Adaptive".to_owned(),
    };
    for (i, panel) in panels.iter().enumerate() {
        let info = format!(
            "{} kHz  ·  {}  ·  {method}",
            panel.rate as f64 / 1000.,
            source.channel
        );
        map.top = TOP + i as f64 * STRIDE;
        let y = map.top - 49.;
        fig.text(L - 12., y, if i == 0 { "A" } else { "B" }, 18, CYAN, "end");
        fig.text(L, y, &label(Path::new(&panel.name)), 20, INK, "start");
        fig.text(L + W, y, &info, 16, MUTED, "end");
        waveform(&mut fig, map.top - 23., &panel.peaks, gain);
        map.draw_panel(&mut fig, duration, &panel.power, i == 1)?;
        draw_gaps(&mut fig, map, &panel.measured);
    }
    if diff {
        map.top = delta_top;
        difference::draw(&mut fig, map, duration, panels)?;
        fig.export(dest, |pix| heatmap::encode_pair(pix, difference::colors()))
    } else {
        fig.export(dest, heatmap::encode)
    }
}
