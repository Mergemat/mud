//! A separate time-domain measurement. Never brighten FFT cells to mark an edge.
use super::*;
use serde_json::json;

const RADIUS: usize = 72;
const SPAN: usize = RADIUS * 2 + 1;
const MARK_DB: f64 = 15.;

#[derive(Clone, Copy, Default)]
struct Peak {
    frame: usize,
    second: bool,
    ratio: f64,
    power: f64,
}

pub(super) fn draw(
    fig: Option<&mut Figure>,
    rate: f64,
    signal: &[f32],
    right: Option<&[f32]>,
) -> Value {
    let mut peaks = vec![Peak::default(); WIDTH];
    measure(signal, false, &mut peaks);
    if let Some(r) = right {
        measure(r, true, &mut peaks);
    }
    let strongest =
        peaks.iter().copied().fold(
            Peak::default(),
            |a, b| if b.ratio > a.ratio { b } else { a },
        );
    if let Some(fig) = fig {
        strip(fig, &peaks);
    }
    if strongest.ratio <= 1. {
        return Value::Null;
    }
    json!({
        "frame":strongest.frame, "time_s":strongest.frame as f64 / rate,
        "contrast_db":10. * strongest.ratio.log10(),
        "marked":10. * strongest.ratio.log10() >= MARK_DB,
        "level_dbfs":10. * strongest.power.log10(),
        "channel":if right.is_none() {"selected"} else if strongest.second {"right"} else {"left"}
    })
}

fn strip(fig: &mut Figure, peaks: &[Peak]) {
    // Keep the original time and frequency grid. Quiet edges stay below
    // the orange ticks, which remain visible in a downscaled overview.
    fig.text(L - 12., 17., "Edges", 14, MUTED, "end");
    fig.line(L, 22., L + W, 22., GRID);
    let mut path = String::new();
    let mut marks = String::new();
    for (i, peak) in peaks.iter().enumerate() {
        let db = 10. * peak.ratio.log10();
        if db <= 6. {
            continue;
        }
        let x = L + (i as f64 + 0.5) / 2.;
        let _ = write!(path, "M{x} 22V{:.1}", 22. - (db - 6.).min(14.));
        if db >= MARK_DB {
            let _ = write!(marks, "M{x} 4V24");
        }
    }
    let _ = write!(
        fig.0,
        r#"<path d="{path}" stroke="{CYAN}" stroke-width=".5"/><path d="{marks}" stroke="{ORANGE}" stroke-width="2"/>"#
    );
}

fn measure(signal: &[f32], second: bool, peaks: &mut [Peak]) {
    // Fourth difference with unity gain at Nyquist. Center each estimate
    // on a real sample, without padding the file with artificial edges.
    let energy = |i: usize| {
        let [a, b, c, d, e] = signal[i..i + 5].first_chunk::<5>().unwrap().map(f64::from);
        ((a + e - 4. * (b + d) + 6. * c) / 16.).powi(2)
    };
    let n = signal.len().saturating_sub(4);
    let mut ring = [0.; SPAN];
    let mut sum = 0.;
    let mut end = 0;
    for i in 0..n {
        let start = i.saturating_sub(RADIUS);
        if i > RADIUS {
            sum -= ring[(start - 1) % SPAN];
        }
        while end < n && end <= i + RADIUS {
            let v = energy(end);
            sum += v;
            ring[end % SPAN] = v;
            end += 1;
        }
        let power = ring[i % SPAN];
        // Local crest factor with a −100 dBFS power floor for quantization noise.
        let ratio = power / (sum.max(power) / (end - start) as f64 + 1e-10);
        let frame = i + 2;
        let p = &mut peaks[frame * WIDTH / signal.len()];
        if ratio > p.ratio {
            *p = Peak {
                frame,
                second,
                ratio,
                power,
            };
        }
    }
}
