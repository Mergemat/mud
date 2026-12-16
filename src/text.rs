//! A human-sized view of CLI results. Numeric arrays stay on disk unless requested.
use super::Action;
use serde_json::Value;
use std::{fmt::Write, path::Path};

fn show(n: &Value) -> String {
    match n {
        Value::String(s) => s.clone(),
        Value::Null => String::from("–"),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n
            .to_string()
            .strip_suffix(".0")
            .map(str::to_owned)
            .unwrap_or_else(|| n.to_string()),
        Value::Array(a) => a.iter().map(show).collect::<Vec<_>>().join(" "),
        Value::Object(o) => o
            .iter()
            .map(|(k, v)| format!("{k}={}", show(v)))
            .collect::<Vec<_>>()
            .join("  "),
    }
}
fn val(v: &Value, key: &str) -> String {
    show(&v[key])
}
fn array(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn param(v: &Value, key: &str) -> String {
    // Model values are f32. Preserve the shortest round-trippable spelling.
    v[key]
        .as_f64()
        .map(|n| (n as f32).to_string())
        .unwrap_or_else(|| val(v, key))
}
fn unit(v: &Value) -> &str {
    match v["unit"].as_str() {
        Some("Float") | None => "",
        Some(u) => u,
    }
}
fn path(v: &Value) -> String {
    let path = Path::new(v.as_str().unwrap_or_default());
    if let Ok(cwd) = std::env::current_dir()
        && let Ok(rel) = path.strip_prefix(cwd)
    {
        return rel.display().to_string();
    }
    path.display().to_string()
}
fn decimal(v: &Value, digits: usize) -> String {
    v.as_f64()
        .map(|n| format!("{n:.digits$}"))
        .unwrap_or_else(|| "–".into())
}
fn loudness(m: &Value) -> String {
    format!(
        "{} LUFS  {} dBTP  peak {} dBFS  clips {}",
        decimal(&m["lufs"], 2),
        decimal(&m["true_peak_dbtp"], 2),
        decimal(&m["peak_dbfs"], 2),
        val(m, "clipped_samples")
    )
}
fn all(v: &Value) -> String {
    let mut out = String::new();
    if let Some(obj) = v.as_object() {
        for (k, x) in obj {
            if k != "ok" {
                let _ = writeln!(out, "{k}  {}", show(x));
            }
        }
    }
    out
}
pub fn fit(mut s: String, budget: usize) -> String {
    if s.is_empty() {
        return s;
    }
    if !s.ends_with('\n') {
        s.push('\n');
    }
    if s.len() <= budget {
        return s;
    }
    let suffix = "… use --fields, --save or --full\n";
    let n = budget.saturating_sub(suffix.len());
    let mut end = n;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    if let Some(line) = s[..end].rfind('\n').filter(|i| *i > n / 2) {
        end = line + 1
    }
    s.truncate(end);
    s.push_str(suffix);
    s
}
pub fn format(action: &Action, v: &Value, fields: Option<&str>, full: bool) -> String {
    use Action::*;
    if let Some(keys) = fields {
        return keys
            .split(',')
            .map(|k| k.trim())
            .map(|k| format!("{k}  {}", show(&v[k])))
            .collect::<Vec<_>>()
            .join("\n");
    }
    if full {
        return all(v);
    }
    let s = |k: &str| val(v, k);
    let f = |k: &str| decimal(&v[k], 2);
    let dst = || path(&v["output"]);
    match action {
        Check { .. } => String::new(),
        Skill { topic } => match topic.as_deref().unwrap_or("start") {
            "start" => format!(
                "{}\n{}\nwave skill {}\n{}",
                s("language"),
                array(&v["flow"])
                    .iter()
                    .map(|a| format!("wave {}", show(a)))
                    .collect::<Vec<_>>()
                    .join("\n"),
                array(&v["topics"])
                    .iter()
                    .map(show)
                    .collect::<Vec<_>>()
                    .join("|"),
                s("hint")
            ),
            "syntax" => format!(
                "{}{}\n{}\n{}",
                s("sample"),
                s("types"),
                s("body"),
                s("files")
            ),
            "dsp" => format!("{}\n{}\n{}", s("scope"), s("math"), s("memory")),
            "ui" => format!(
                "{}\n{}\n{}",
                s("default"),
                s("custom"),
                array(&v["test"])
                    .iter()
                    .map(show)
                    .collect::<Vec<_>>()
                    .join("\n")
            ),
            "audio" => format!(
                "{}\n{}",
                s("units"),
                array(&v["commands"])
                    .iter()
                    .map(show)
                    .collect::<Vec<_>>()
                    .join("\n")
            ),
            _ => all(v),
        },
        New { .. } => format!("{}  {}", path(&v["source"]), s("code")),
        Inspect {
            symbol: Some(_), ..
        } => {
            let mut out = format!(
                "{} {}  {}  {}:{}:{}",
                s("kind"),
                s("name"),
                s("type"),
                path(&v["file"]),
                s("line"),
                s("column")
            );
            if v["expression"].is_string() {
                let _ = write!(out, "\n{} = {}", s("name"), s("expression"));
            } else if v["source"].is_string() {
                let _ = write!(out, "\n{}", s("source"));
            }
            if !array(&v["deps"]).is_empty() {
                let _ = write!(out, "\nuses {}", s("deps"));
            }
            out
        }
        Inspect { symbol: None, .. } => {
            let mut out = format!("{}  {}", s("name"), s("code"));
            if v["tail_seconds"].as_f64().unwrap_or(0.) > 0. {
                let _ = write!(out, "  tail {}s", s("tail_seconds"));
            }
            for p in array(&v["params"]) {
                let _ = write!(
                    out,
                    "\n{}  {}{}  {}..{}",
                    val(p, "id"),
                    param(p, "default"),
                    unit(p),
                    param(p, "min"),
                    param(p, "max")
                );
                if p["smooth_ms"].as_f64().unwrap_or(0.) > 0. {
                    let _ = write!(out, "  smooth {}ms", param(p, "smooth_ms"));
                }
            }
            if !array(&v["observations"]).is_empty() {
                let _ = write!(out, "\ntaps  {}", s("observations"));
            }
            if v["view"].is_string() {
                let _ = write!(out, "\nview  {}", path(&v["view"]));
            }
            out
        }
        Symbols { .. } => array(&v["symbols"])
            .iter()
            .map(|a| {
                format!(
                    "{} {}  {}  {}:{}",
                    val(a, "kind"),
                    val(a, "name"),
                    val(a, "type"),
                    path(&a["file"]),
                    val(a, "line")
                )
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Graph { .. } => v["dependencies"]
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(_, vs)| !array(vs).is_empty())
            .map(|(k, vs)| format!("{k} <- {}", show(vs)))
            .collect::<Vec<_>>()
            .join("\n"),
        References { .. } | Affected { .. } => s("dependents"),
        Edit { .. } => format!(
            "{} {}  {} → {}\naffected  {}",
            if v["applied"] == true {
                "edited"
            } else {
                "preview"
            },
            s("symbol"),
            s("before"),
            s("after"),
            s("affected")
        ),
        Emit { .. } => format!("{}  {}", path(&v["dir"]), s("files")),
        Build { .. } => array(&v["products"])
            .iter()
            .map(path)
            .collect::<Vec<_>>()
            .join("\n"),
        Ui { .. } | Web { .. } => dst(),
        Snapshot { .. } => format!(
            "{}  {}×{}  {} controls  {} unlabeled  {} errors{}",
            dst(),
            v["geometry"]["width"],
            v["geometry"]["height"],
            v["accessibility"]["controlCount"],
            array(&v["accessibility"]["unlabeled"]).len(),
            array(&v["errors"]).len(),
            if v["script"].is_null() {
                String::new()
            } else {
                format!("\n{}", s("script"))
            }
        ),
        Generate { .. } | Listen { .. } => {
            format!("{}  {} frames  {} Hz", dst(), s("frames"), s("rate"))
        }
        Render(_) => format!(
            "{}  {} frames  {} Hz  {}\n{} faults  {} ms DSP",
            dst(),
            s("frames"),
            s("rate"),
            loudness(&v["metrics"]),
            s("faults"),
            f("process_ms")
        ),
        Analyze { .. } => format!(
            "{}  {} Hz  {} s\nRMS {} dBFS  correlation {}  centroid {} Hz  DC {}  invalid {}",
            loudness(v),
            s("sample_rate"),
            f("seconds"),
            f("rms_dbfs"),
            decimal(&v["correlation"], 4),
            f("centroid_hz"),
            decimal(&v["dc"], 6),
            s("non_finite")
        ),
        Spectrum { hz: Some(_), .. } => {
            format!("{} Hz  {} dBFS  bin {}", f("hz"), f("dbfs"), s("bin"))
        }
        Spectrum { .. } => format!(
            "peak {} Hz  {} dBFS  {} bins  Δ {} Hz  {} windows",
            f("peak_hz"),
            f("peak_dbfs"),
            array(&v["hz"]).len(),
            f("bin_hz"),
            s("windows")
        ),
        Spectrogram { .. } => format!(
            "{} frames × {} bins  hop {}  Δ {} Hz",
            s("frames"),
            array(&v["hz"]).len(),
            s("hop"),
            f("bin_hz")
        ),
        Response { hz: Some(_), .. } => format!(
            "{} Hz  {} dB  {}°  group delay {} samples",
            f("hz"),
            f("magnitude_db"),
            f("phase_deg"),
            f("group_delay_samples")
        ),
        Response { .. } => format!(
            "{} bins  Δ {} Hz  onset {} samples  peak at {}  {} Hz\nUse --hz FREQ for magnitude, phase and group delay",
            array(&v["hz"]).len(),
            f("bin_hz"),
            v["time"]["onset_samples"],
            v["time"]["peak_frame"],
            s("sample_rate")
        ),
        Harmonics { .. } => {
            let mut parts = array(&v["harmonics"])
                .iter()
                .filter(|p| p["order"].as_u64().unwrap_or(0) > 1 && p["dbc"].is_number())
                .collect::<Vec<_>>();
            parts.sort_by(|a, b| b["dbc"].as_f64().partial_cmp(&a["dbc"].as_f64()).unwrap());
            let top = parts
                .iter()
                .take(3)
                .map(|p| format!("H{} {} dBc", p["order"], decimal(&p["dbc"], 1)))
                .collect::<Vec<_>>()
                .join("  ");
            format!(
                "{} Hz  THD {} dB  THD+N {} dB\n{top}",
                f("fundamental_hz"),
                f("thd_db"),
                f("thdn_db")
            )
        }
        Compare { .. } => {
            let mut out = format!(
                "A {} LUFS  B {} LUFS  match {} dB  difference {} dBFS  correlation {}",
                decimal(&v["a"]["lufs"], 2),
                decimal(&v["b"]["lufs"], 2),
                f("match_gain_db"),
                f("difference_dbfs"),
                decimal(&v["correlation"], 4)
            );
            for k in ["matched", "difference"] {
                if v[k].is_string() {
                    let _ = write!(out, "\n{k}  {}", path(&v[k]));
                }
            }
            out
        }
        Test { .. } => format!(
            "{}  {} checks passed  {} faults  max block Δ {}",
            s("name"),
            s("checks"),
            s("faults"),
            s("max_block_delta")
        ),
        Bench { .. } => {
            let us = |k: &str| v["callback_ns"][k].as_f64().unwrap_or(0.) / 1000.;
            format!(
                "{}  {} Hz × {} frames  {} stereo callbacks\nmean {:.3} µs  p50 {:.3}  p95 {:.3}  p99 {:.3}  max {:.3}  budget {}%  {} misses",
                s("name"),
                s("rate"),
                s("block"),
                s("iterations"),
                us("mean"),
                us("p50"),
                us("p95"),
                us("p99"),
                us("max"),
                decimal(&v["mean_budget_pct"], 4),
                s("deadline_misses")
            )
        }
        Doctor | Serve | Lsp | Mcp => all(v),
    }
}
