//! Measurements by known repeat interval. The audio timeline and the previous
//! two panels share the same horizontal axis, including leading silence.
use super::*;

pub(super) fn draw(f: &mut Figure, v: &Value, seconds: f64) {
    let periods = array(&v["periods"]);
    let loudest = periods
        .iter()
        .filter_map(|r| r["rms_dbfs"].as_f64())
        .reduce(f64::max);
    let gate = loudest.map(|l| l - 90.);
    let active = |r: &Value| {
        gate.zip(r["rms_dbfs"].as_f64())
            .is_some_and(|(floor, db)| db >= floor)
    };
    let top = |key: &str, step: f64| {
        let absolute = periods
            .iter()
            .filter(|r| active(r))
            .filter_map(|r| r[key].as_f64())
            .map(f64::abs)
            .fold(0., f64::max);
        step * (absolute / step).ceil().max(1.)
    };
    let balance = top("balance_db", 6.).max(12.);
    let crest = top("crest_db", 12.);
    let centroid = top("centroid_hz", 500.);
    let centers =
        |row: &Value| L + W * (num(&row["start_s"]) + num(&row["end_s"])) / (2. * seconds);
    let note = format!(
        "{} windows    ·    {:.3} ms    ·    start {:.3} ms",
        periods.len(),
        num(&v["period_ms"]),
        num(&v["start_ms"])
    );
    f.text(L, 735., "By repeat", 23, INK, "start");
    f.text(L + W, 735., &note, 17, INK, "end");
    for (index, (title, key, lo, hi, color)) in [
        (
            "Stereo balance   /   right minus left   ·   dB",
            "balance_db",
            -balance,
            balance,
            AMBER,
        ),
        ("Crest factor   /   dB", "crest_db", 0., crest, "#b99afb"),
        (
            "Spectral centroid   /   Hz",
            "centroid_hz",
            0.,
            centroid,
            CYAN,
        ),
    ]
    .iter()
    .enumerate()
    {
        let panel = Y {
            top: 800. + index as f64 * 205.,
            height: 140.,
            lo: *lo,
            hi: *hi,
        };
        f.chart_title(panel, title);
        panel.grid(f, 4);
        f.time(panel, seconds, index == 2);
        if index == 0 {
            trace_key(f, 923., panel.top - 17., CYAN, "Left");
            trace_key(f, 1028., panel.top - 17., AMBER, "Right");
        }
        let mut previous = None;
        let radius = if periods.len() <= 120 { 3.8 } else { 1.8 };
        for row in periods {
            if !active(row) {
                previous = None;
                continue;
            }
            let x = centers(row);
            let Some(value) = row[*key].as_f64() else {
                if index == 0 && (row["side"] == "L" || row["side"] == "R") {
                    let (y, ink, dy) = if row["side"] == "L" {
                        (panel.bottom(), CYAN, -8.)
                    } else {
                        (panel.top, AMBER, 8.)
                    };
                    let _ = write!(f.0, r#"<path d="M{x} {y}l-4 {dy}h8Z" fill="{ink}"/>"#);
                }
                previous = None;
                continue;
            };
            let y = panel.y(value);
            let ink = if index == 0 && value < 0. {
                CYAN
            } else {
                *color
            };
            if let Some((old_x, old_y)) = previous {
                f.line(old_x, old_y, x, y, if index == 0 { MUTED } else { ink });
            }
            let fill = if row["partial"] == true {
                "#0c141e"
            } else {
                ink
            };
            let _ = write!(
                f.0,
                r#"<circle cx="{x:.2}" cy="{y:.2}" r="{radius}" fill="{fill}" stroke="{ink}" stroke-width="1.3"/>"#
            );
            previous = Some((x, y));
        }
    }
    f.text(L,1421.,"Midpoints   ·   triangle = single channel   ·   hollow = partial   ·   hide below strongest RMS −90 dB",16,MUTED,"start");
}
