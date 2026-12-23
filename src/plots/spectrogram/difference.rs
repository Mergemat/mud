//! Signed difference of spectral magnitudes. Phase is deliberately excluded.
//! Unlike a dB ratio, large relative changes near silence stay dark.
use super::{view::Panel, *};

pub(super) fn colors() -> [[u8; 3]; 256] {
    std::array::from_fn(|index| {
        let stop: [f64; 3] = if index < 128 {
            [73., 201., 255.]
        } else {
            [255., 149., 31.]
        };
        let t = (index % 128) as f64 / 127.;
        let weight = t * t;
        std::array::from_fn(|j| {
            let base = [3., 8., 18.][j];
            (base + weight * (stop[j] - base)).round() as u8
        })
    })
}

fn index(a: f64, b: f64, [lo, hi]: [f64; 2]) -> u8 {
    let change = b.sqrt() - a.sqrt();
    let db = 20. * change.abs().log10();
    let level = ((db - lo) / (hi - lo)).clamp(0., 1.);
    (if change > 0. { 128 } else { 0 }) + (127. * level).round() as u8
}

pub(super) fn draw(fig: &mut Figure, map: &Heatmap, duration: f64, panels: &[Panel]) -> Result<()> {
    let (a, b) = (&panels[0], &panels[1]);
    let range = map.db.context("missing shared dB range")?;
    let pixels = a
        .power
        .iter()
        .zip(&b.power)
        .map(|(&x, &y)| index(x, y, range))
        .collect::<Vec<_>>();
    let palette = colors();
    let title = map.top - 17.;
    fig.text(L - 12., title, "Δ", 19, INK, "end");
    fig.text(L, title, "Magnitude change   B − A", 20, INK, "start");
    fig.text(L + W - 174., title, "Less in B", 17, "#49c9ff", "end");
    fig.text(L + W, title, "More in B", 17, "#ff951f", "end");
    let image = heatmap::colored(WIDTH as u32, 2 * map.rows as u32, &pixels, palette)?;
    map.image(fig, duration, &image);
    let covered = a
        .measured
        .iter()
        .zip(&b.measured)
        .map(|(x, y)| *x && *y)
        .collect::<Vec<_>>();
    draw_gaps(fig, map, &covered);
    let top = map.top + map.rows as f64 + 49.;
    let left = 175.;
    let width = L + W - left;
    fig.text(L, top + 19., "dBFS", 17, INK, "start");
    for (i, [r, g, b]) in palette.into_iter().enumerate() {
        let x = left + (i % 128) as f64 * width / 128.;
        let y = top + (i / 128) as f64 * 12.;
        let _ = write!(
            fig.0,
            r#"<rect x="{x:.2}" y="{y}" width="7.7" height="12" fill="rgb({r},{g},{b})"/>"#
        );
    }
    for i in 0..=5 {
        let u = i as f64 / 5.;
        let db = range[0] + (range[1] - range[0]) * u;
        fig.text(
            left + width * u,
            top + 47.,
            &format!("{db:.1}"),
            15,
            MUTED,
            "middle",
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_magnitude_is_symmetric_and_silent_for_identical_levels() {
        let scale = [-100., 0.];
        assert_eq!(index(1., 1., scale), 0);
        assert_eq!(index(0., 0., scale), 0);
        assert_eq!(index(0., 1., scale), 255);
        assert_eq!(index(1., 0., scale), 127);
        let rise = index(0.25, 1., scale);
        assert_eq!(rise, 128 + index(1., 0.25, scale));
        assert_eq!(rise, index(0., 0.25, scale));
        assert_eq!(colors()[0], colors()[128]);
    }
}
