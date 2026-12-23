//! Offline display analysis. Fixed grids preserve the exact requested cells.
//! Automatic displays use long windows for bass and short ones for attacks.
mod difference;
mod edges;
mod interactive;
mod pair;
mod projection;
mod view;
use super::*;
use heatmap::WIDTH;
mod adaptive;
pub(super) use adaptive::adaptive;
pub use view::{Spectrogram, SpectrogramView};

fn draw_gaps(fig: &mut Figure, map: &Heatmap, measured: &[bool]) {
    if measured.contains(&false) {
        if !fig.0.contains(r#"id="gap""#) {
            fig.0.push_str(r##"<defs><pattern id="gap" patternUnits="userSpaceOnUse" width="6" height="6"><rect width="6" height="6" fill="#312c36"/><path d="M0 6L6 0" stroke="#856657" stroke-width="1"/></pattern></defs>"##);
        }
        let mut x = 0;
        while x < WIDTH {
            if measured[x] {
                x += 1;
                continue;
            }
            let start = x;
            while x < WIDTH && !measured[x] {
                x += 1
            }
            let _ = write!(
                fig.0,
                r#"<rect x="{}" y="{}" width="{}" height="{}" fill="url(#gap)"/>"#,
                L + start as f64 / 2.,
                map.top,
                (x - start) as f64 / 2.,
                map.rows
            );
        }
    }
}

// Use the same centers as --at and preserve sparse hops and uncovered tails.
// Pool every cell by maximum, including bins narrower than one output pixel.
fn fixed(map: &Heatmap, v: &Value, len: usize, measured: &mut [bool]) -> Vec<f64> {
    let rows = array(&v["dbfs"]);
    let bins = num(&v["bins"]) as usize;
    let h = map.rows * 2;
    let mut power = vec![0.; WIDTH * h];
    let project =
        |b: f64| (h as f64 * map.freq(map.nyq * b.max(0.) / (bins - 1) as f64)).round() as usize;
    let ranges = (0..bins)
        .map(|i| {
            let hz = |b: f64| map.nyq * b / (bins - 1) as f64;
            if hz(i as f64 + 0.5) <= map.band[0] || hz(i as f64 - 0.5) >= map.band[1] {
                return 0..0;
            }
            let lo = project(i as f64 - 0.5).min(h - 1);
            let hi = project(i as f64 + 0.5).clamp(lo + 1, h);
            h - hi..h - lo
        })
        .collect::<Vec<_>>();
    let width = num(&v["window_frames"]);
    let hop = num(&v["hop"]);
    let leading = num(&v["leading_frames"]);
    let end = len - num(&v["unused_tail_frames"]) as usize;
    let x = |f: f64| (f * WIDTH as f64 / len as f64).round() as usize;
    measured.fill(false);
    for (i, row) in rows.iter().enumerate() {
        let start = i as f64 * hop - leading;
        let pad = (width - hop).max(0.) * 0.5;
        let left = if i == 0 {
            0
        } else {
            x(start + pad).min(WIDTH - 1)
        };
        let right = if i + 1 == rows.len() {
            x(end as f64)
        } else {
            x(start + width - pad)
        };
        let right = right.clamp(left + 1, WIDTH);
        measured[left..right].fill(true);
        for (range, cell) in ranges.iter().zip(array(row)) {
            let Some(db) = cell.as_f64() else { continue };
            let value = 10f64.powf(db / 10.);
            for y in range.clone() {
                for p in &mut power[y * WIDTH + left..y * WIDTH + right] {
                    *p = f64::max(*p, value)
                }
            }
        }
    }
    power
}
