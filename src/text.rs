//! A human-sized view of CLI results. Numeric arrays stay on disk unless requested.
use super::Action;
use serde_json::Value;
use std::{fmt::Write, path::Path};

fn append(v: &Value, out: &mut String, limit: usize) {
    match v {
        Value::String(s) => out.push_str(s),
        Value::Null => out.push('–'),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => {
            let s = n.to_string();
            out.push_str(s.strip_suffix(".0").unwrap_or(&s));
        }
        Value::Array(a) => {
            for (i, x) in a.iter().enumerate() {
                if out.len() > limit {
                    break;
                }
                if i > 0 {
                    out.push(' ');
                }
                append(x, out, limit);
            }
        }
        Value::Object(o) => {
            for (i, (key, x)) in o.iter().enumerate() {
                if out.len() > limit {
                    break;
                }
                if i > 0 {
                    out.push_str("  ");
                }
                let _ = write!(out, "{key}=");
                append(x, out, limit);
            }
        }
    }
}

fn show(v: &Value) -> String {
    let mut out = String::new();
    append(v, &mut out, usize::MAX);
    out
}

/// Stop at the first overflow. fit() handles the final line and UTF-8 boundary.
pub fn selected(v: &Value, keys: &str, limit: usize) -> String {
    let mut out = String::new();
    for key in keys.split(',').map(str::trim) {
        if out.len() > limit {
            break;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        let _ = write!(out, "{key}  ");
        append(&v[key], &mut out, limit);
    }
    out
}
fn val(v: &Value, key: &str) -> String {
    show(&v[key])
}
fn array(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn layout_summary(v: &Value) -> String {
    let sizes = array(&v["layouts"]);
    let mut lines = Vec::new();
    let mut checked = 0;
    let mut drawn = None;
    for row in sizes {
        checked += row["checked"].as_u64().unwrap_or(0);
        if let Some(count) = row["canvas_labels"].as_u64() {
            *drawn.get_or_insert(0) += count;
        }
        let issues = array(&row["issues"]);
        let labels = row["unlabeled"].as_u64().unwrap_or_default();
        let scroll = array(&row["scroll"]);
        if issues.is_empty()
            && labels == 0
            && scroll.is_empty()
            && row["omitted"].as_u64().unwrap_or(0) == 0
        {
            continue;
        }
        let mut line = format!("{}×{}", row["width"], row["height"]);
        if labels > 0 {
            let _ = write!(line, "  {labels} unlabeled");
        }
        if !scroll.is_empty() {
            let _ = write!(line, "  scroll {}", show(&row["scroll"]));
        }
        for issue in issues {
            let _ = write!(line, "\n  {}", show(issue));
        }
        if let Some(extra) = row["omitted"].as_u64().filter(|&x| x > 0) {
            let _ = write!(line, "\n  +{extra} more");
        }
        lines.push(line);
    }
    let mut out = format!(
        "{} sizes  {checked} control checks  {} sizes flagged",
        sizes.len(),
        lines.len()
    );
    if let Some(count) = drawn {
        let _ = write!(out, "  {count} canvas labels");
    }
    if let Some(dir) = v["output"].as_str() {
        let _ = write!(out, "  {dir}");
    }
    if let Some(t) = v["audio_time_s"].as_f64() {
        let _ = write!(out, "  {t:.3}s");
    }
    for line in lines {
        let _ = write!(out, "\n{line}");
    }
    if !v["script"].is_null() {
        let _ = write!(out, "\n{}", show(&v["script"]));
    }
    out
}
fn band_checks(out: &mut String, scope: &Value) {
    for b in array(&scope["bands"]) {
        let _ = write!(
            out,
            "  {}–{} Hz {} {} dB",
            show(&b["hz"][0]),
            show(&b["hz"][1]),
            val(b, "channel"),
            if let Some(db) = b["outside_db"].as_f64() {
                let bound = if b["outside_db_upper_bound"] == true {
                    "≤"
                } else {
                    ""
                };
                format!("outside {bound}{db:.3}")
            } else {
                match b["gain_db"].as_f64() {
                    Some(gain) if gain != 0. && gain.abs() < 0.0005 => format!("{gain:.2e}"),
                    _ => decimal(&b["gain_db"], 3),
                }
            }
        );
    }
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
// Keep tables readable without presenting a nonzero measurement as zero.
fn measured(n: f64, digits: usize) -> String {
    if n != 0. && n.abs() < 10f64.powi(-(digits as i32)) {
        format!("{n:.3e}")
    } else {
        format!("{n:.digits$}")
    }
}

pub(crate) fn decimal(v: &Value, digits: usize) -> String {
    v.as_f64()
        .map(|n| measured(n, digits))
        .unwrap_or_else(|| "–".into())
}
fn loudness(m: &Value) -> String {
    format!(
        "{} LUFS  {} dBTP  peak {} dBFS  clips {}",
        decimal(&m["lufs"], 3),
        decimal(&m["true_peak_dbtp"], 3),
        decimal(&m["peak_dbfs"], 3),
        val(m, "clipped_samples")
    )
}
pub fn details(v: &Value, budget: usize) -> String {
    let mut out = String::new();
    if let Some(obj) = v.as_object() {
        for (k, x) in obj {
            if k != "ok" {
                let _ = write!(out, "{k}  ");
                append(x, &mut out, budget);
                out.push('\n');
                if out.len() > budget {
                    break;
                }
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
    let suffix = "… use --fields or --save result.json\n";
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
pub(crate) fn workload(out: &mut String, w: &Value) {
    let _ = write!(
        out,
        "\n{}× oversampling  {} Hz internal  {} frames  latency {} host samples",
        w["oversample"], w["internal_rate"], w["internal_frames"], w["latency_samples"]
    );
    for stage in array(&w["stages"]) {
        let _ = write!(
            out,
            "\n  {}  {}  FFT {}  hop {} ({:.3} ms)  {:.0} bins/s/channel  {}",
            val(stage, "name"),
            val(stage, "output"),
            stage["fft_size"],
            stage["hop_samples"],
            stage["hop_ms"].as_f64().unwrap_or_default(),
            stage["bins_per_second_per_channel"]
                .as_f64()
                .unwrap_or_default(),
            if stage["linked_mask"] == true {
                "shared stereo mask"
            } else {
                "per channel"
            }
        );
        if stage["spread"] == true {
            let _ = write!(
                out,
                "  spread over {} steps, {} samples apart",
                stage["work_slots"], stage["slot_spacing_samples"]
            );
        }
    }
}

pub fn format(action: &Action, v: &Value) -> String {
    use crate::{Analysis, Output};
    use Action::*;
    let s = |k: &str| val(v, k);
    let f = |k: &str| decimal(&v[k], 2);
    let dst = || path(&v["output"]);
    match action {
        Check { .. } => String::new(),
        Try(_) => crate::trial::text(v),
        Explain(_) => {
            let w = &v["workload"];
            let mut out = format!(
                "{}  {} Hz  {} host frames  {:.1} µs deadline",
                s("name"),
                w["rate"],
                w["block"],
                w["deadline_us"].as_f64().unwrap()
            );
            workload(&mut out, w);
            for scope in array(&v["scopes"]) {
                let _ = write!(out, "\n\n{}  ×{}", val(scope, "scope"), scope["calls"]);
                if let Some(why) = scope["sharing"].as_str() {
                    let _ = write!(out, "\n  {why}");
                }
                for (key, label) in v["rates"].as_object().unwrap() {
                    let names = array(&scope["bindings"])
                        .iter()
                        .filter(|b| b["evaluation"] == *key)
                        .map(|b| val(b, "name"))
                        .collect::<Vec<_>>();
                    if !names.is_empty() {
                        let _ = write!(out, "\n  {}  {}", show(label), names.join(", "));
                    }
                }
            }
            for note in array(&v["notes"]) {
                let _ = write!(out, "\n{}", show(note));
            }
            let _ = write!(out, "\n{}", s("measurement"));
            out
        }
        Lang { .. } => crate::lang::text(v),
        Guide => s("text"),
        Commands { .. } | Describe { .. } => crate::catalog::format(action, v),
        Search { docs: true, .. } if v["text"].is_string() => s("text"),
        Search { .. } => {
            let mut out = String::new();
            let matches = array(&v["matches"]);
            for item in matches {
                out.push_str(&val(item, "path"));
                if item["category"] != "docs"
                    && let Some(detail) = item["type"]
                        .as_str()
                        .or_else(|| item["summary"].as_str())
                        .filter(|s| !s.is_empty())
                {
                    let _ = write!(out, "  {detail}");
                }
                if item["type"].is_string()
                    && let Some(example) = item["example"].as_str()
                {
                    let _ = write!(out, "  {example}");
                }
                out.push('\n');
            }
            if let Some(name) = matches
                .iter()
                .find_map(|row| row["path"].as_str()?.strip_prefix("mud "))
            {
                let _ = writeln!(out, "Usage and example    mud describe {name}");
            }
            if matches.iter().any(|row| row["category"] == "docs") {
                out.push_str("Read a section with mud search --docs WORDS.\n");
            }
            if out.is_empty() {
                "No matches. Try fewer words or run mud guide.".into()
            } else {
                out
            }
        }
        Setup | Update { .. } | SelfInstall { .. } => s("message"),
        Analyze {
            mode: Some(Analysis::Decay { .. }),
            ..
        } => crate::decay::summary(v),
        Analyze {
            mode: Some(Analysis::Probe(_)),
            ..
        } => crate::experiments::probe_text(v),
        Analyze {
            mode: Some(Analysis::Sweep(_)),
            ..
        } => crate::experiments::sweep_text(v),
        Init { .. } => {
            let mut lines = vec![format!(
                "{}  {}  {}",
                path(&v["source"]),
                s("code"),
                s("vendor")
            )];
            for key in ["created", "kept"] {
                let paths = array(&v[key]);
                if !paths.is_empty() {
                    lines.push(format!(
                        "{key}  {}",
                        paths.iter().map(show).collect::<Vec<_>>().join("  ")
                    ));
                }
            }
            if !array(&v["created"]).is_empty() {
                lines.push("For multi-stage DSP, split stages into dsp/ files. See mud search --docs \"DSP modules\".".into());
            }
            lines.push(s("next"));
            lines.join("\n")
        }
        New { .. } if v["kind"].is_string() => path(&v["source"]),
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
            if v["vendor"] != crate::project::DEFAULT_VENDOR {
                let _ = write!(out, "  vendor {}", s("vendor"));
            }
            let w = &v["workload"];
            let _ = write!(
                out,
                "  {}  {} Hz × {} frames  {} µs budget",
                if w["offline"] == true {
                    "offline"
                } else {
                    "live"
                },
                w["rate"],
                w["block"],
                decimal(&w["deadline_us"], 2)
            );
            workload(&mut out, w);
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
                for opt in array(&p["choices"]) {
                    let _ = write!(out, "  {}={}", val(opt, "label"), val(opt, "value"));
                }
                if let Some(label) = p["label"].as_str() {
                    let _ = write!(out, "  \"{label}\"");
                }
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
        Portable { .. } => format!("{}  {}  {}", s("name"), path(&v["dir"]), s("configure")),
        Rehearse { .. } => {
            let mut out = format!(
                "{}  native {}×{}  {} frames at {} fps  {}",
                s("name"),
                s("width"),
                s("height"),
                s("frames"),
                s("fps"),
                path(&v["capture"])
            );
            if let Some(draws) = v.get("metal_draws") {
                out.push_str(&format!("  {draws} Metal draws"));
            }
            if let Some(movie) = v.get("movie") {
                out.push_str(&format!("\n{}", path(movie)));
            }
            if let Some(diff) = v.get("comparison") {
                out.push_str(&format!("  {} changed pixels", diff["changed_pixels"]));
            }
            out
        }
        Validate { .. } => {
            let mut out = format!(
                "{}  {} Hz  {} frames  latency {} samples  {} controls",
                s("name"),
                s("rate"),
                s("frames"),
                s("latency_samples"),
                s("parameters")
            );
            if v["format"] == "vst3" {
                return format!(
                    "{out}\nVST3  peak error {}  editor opens {}  Vulkan shaders {}",
                    s("max_abs"),
                    s("editor_opens"),
                    s("shaders")
                );
            }
            if v["format"] == "web" {
                let _ = write!(
                    out,
                    "\nWebAudio  peak error {:.3e}  RMS error {:.3e}  bypass {}  build matched",
                    v["max_abs"].as_f64().unwrap_or_default(),
                    v["rms"].as_f64().unwrap_or_default(),
                    val(v, "bypass")
                );
                if let Some(p) = v.get("playback") {
                    let _ = write!(
                        out,
                        "\nWebKit  {}  {} frames  {} spectra  {}  bypass {}  WAV loaded and restored  monitor silent",
                        val(p, "engine"),
                        p["frames"],
                        p["spectrum_callbacks"],
                        if p["parameter_updated"] == true {
                            "control updated"
                        } else {
                            "no controls"
                        },
                        val(p, "bypass")
                    );
                    if let Some(wav) = p.get("export") {
                        let _ = write!(
                            out,
                            "\nSave WAV  {} Hz × {}  peak error {:.3e}  bypass exact",
                            wav["rate"],
                            wav["frames"],
                            wav["max_abs"].as_f64().unwrap_or_default()
                        );
                    }
                    if let Some(result) = p.get("script") {
                        let _ = write!(out, "\n{result}");
                    }
                }
                return out;
            }
            for (key, name) in [("vst3", "VST3"), ("au", "AUv2")] {
                let p = &v[key];
                let _ = write!(
                    out,
                    "\n{name}  peak error {:.3e}  state {}  bypass {}  build matched",
                    p["max_abs"].as_f64().unwrap_or_default(),
                    val(p, "state"),
                    val(p, "bypass")
                );
                if let Some(e) = p.get("editor") {
                    if e["kind"] == "native" {
                        let direction = if e["editor_to_host"] == true {
                            format!("{} ↔ host", val(e, "parameter"))
                        } else {
                            format!("{} controls", val(e, "controls"))
                        };
                        let _ = write!(
                            out,
                            "\n      native  {direction}  PCM error {:.2e}  reopened {}",
                            e["automation_max_abs"].as_f64().unwrap_or_default(),
                            val(e, "reopened")
                        );
                        continue;
                    }
                    let _ = write!(
                        out,
                        "\n      editor  {}  PCM error {:.2e}  {} frames  {} FFT probes  reopened {}",
                        if e["parameter"].is_null() {
                            "no controls".to_owned()
                        } else {
                            format!("{} ↔ host", val(e, "parameter"))
                        },
                        e["automation_max_abs"].as_f64().unwrap_or_default(),
                        val(e, "audio_frames"),
                        val(e, "spectrum_bins"),
                        val(e, "reopened")
                    );
                }
            }
            out
        }
        Emit { .. } => format!("{}  {}", path(&v["dir"]), s("files")),
        Package(_) => format!("{}  {}", dst(), s("status")),
        Build { .. } | Ci { .. } => array(&v["products"])
            .iter()
            .map(path)
            .collect::<Vec<_>>()
            .join("\n"),
        Ui { .. } | Web { .. } => dst(),
        Snapshot { .. } if v.get("layouts").is_some() => layout_summary(v),
        Snapshot { .. } => format!(
            "{}  {}{}×{}  {} controls  {} unlabeled  {} errors{}{}{}",
            if v["output"].is_null() {
                "checked".to_owned()
            } else {
                dst()
            },
            if let Some(player) = v.get("player") {
                format!(
                    "player {}×{}  editor ",
                    player["geometry"]["width"], player["geometry"]["height"]
                )
            } else {
                String::new()
            },
            v["geometry"]["width"],
            v["geometry"]["height"],
            v["accessibility"]["controlCount"],
            array(&v["accessibility"]["unlabeled"]).len(),
            array(&v["errors"]).len(),
            if let Some(count) = v["audio_updates"].as_u64() {
                format!("  {count} audio updates to {}s", f("audio_time_s"))
            } else {
                String::new()
            },
            {
                let row = &v["layout"];
                let mut summary = String::new();
                if let Some(count) = row["canvas_labels"].as_u64() {
                    let _ = write!(summary, "  {count} canvas labels");
                }
                let issues =
                    array(&row["issues"]).len() as u64 + row["omitted"].as_u64().unwrap_or(0);
                if issues > 0 {
                    let _ = write!(
                        summary,
                        "  {issues} layout findings (--fields layout.issues)"
                    );
                }
                summary
            },
            if v["script"].is_null() {
                String::new()
            } else {
                format!("\n{}", s("script"))
            }
        ),
        Render {
            mode: Some(Output::Generate { .. }),
            ..
        }
        | Render {
            mode: Some(Output::Listen(_)),
            ..
        } => {
            let mut line = format!("{}  {} frames  {} Hz", dst(), s("frames"), s("rate"));
            if v.get("format").is_some_and(|format| format == "pcm16") {
                line.push_str(&format!("  PCM16  {} dB gain", f("gain_db")));
            }
            line
        }
        Render {
            mode: Some(Output::Audition(_)),
            ..
        } => audition(v),
        Render {
            mode: Some(Output::Focus(_)),
            ..
        } => format!(
            "{}  {}–{}s  {}–{} Hz  Δ {} Hz  shoulder {} Hz\n{} dBFS RMS  {} dBFS peak at {}s source  {} of stereo energy{}",
            dst(),
            decimal(&v["offset_s"], 6),
            decimal(&v["end_s"], 6),
            s("low_hz"),
            s("high_hz"),
            s("bin_hz"),
            f("transition_hz"),
            decimal(&v["rms_dbfs"], 3),
            decimal(&v["peak_dbfs"], 3),
            decimal(&v["source_peak_s"], 6),
            percent(&v["energy_share"]),
            notices(v)
        ),
        Render { mode: None, .. } => {
            let mut out = format!(
                "{}  {} frames  {} Hz  {} faults  {} ms DSP\n{}",
                dst(),
                s("frames"),
                s("rate"),
                s("faults"),
                f("process_ms"),
                metrics(&v["metrics"], true)
            );
            if v["latency_samples"].as_u64().unwrap_or(0) > 0 {
                let _ = write!(
                    out,
                    "\nlatency {} samples  {}",
                    s("latency_samples"),
                    if v["aligned"] == true {
                        "compensated"
                    } else {
                        "included, use --align to compensate"
                    }
                );
            }
            if let Some(file) = v["midi_output"].as_str() {
                let _ = write!(out, "\n{}  {} MIDI events", file, s("midi_output_events"));
            }
            tail(&mut out, v);
            out
        }
        Analyze { mode: None, .. } if v["windows"].is_array() => {
            let mut out = String::new();
            for row in array(&v["windows"]) {
                if row["points"].is_array()
                    || row["periodic"].is_object()
                    || row["bands"].is_array()
                    || row["reference_rms"].is_number()
                {
                    let _ = writeln!(
                        out,
                        "{}..{} s  {}",
                        val(row, "start_s"),
                        val(row, "end_s"),
                        format(action, row)
                    );
                    continue;
                }
                let _ = writeln!(
                    out,
                    "{}..{} s  RMS {}  peak {}  {} frames",
                    val(row, "start_s"),
                    val(row, "end_s"),
                    decimal(&row["rms"], 6),
                    decimal(&row["peak"], 6),
                    val(row, "frames")
                );
            }
            out.trim_end().into()
        }
        Analyze { mode: None, .. }
            if v["metrics"].is_object() || v["max_third_difference"].is_object() =>
        {
            crate::measure::summary(v)
        }
        Analyze { mode: None, .. } if v["points"].is_array() => {
            let mut out = String::from(
                "interval s             L peak    R peak   RMS dBFS   LUFS-M    corr   width",
            );
            for row in array(&v["points"]) {
                let _ = write!(
                    out,
                    "\n{}–{}  {:>8}  {:>8}  {:>9}  {:>7}  {:>6}  {:>6}",
                    decimal(&row["start_s"], 6),
                    decimal(&row["end_s"], 6),
                    decimal(&row["left_dbfs"], 3),
                    decimal(&row["right_dbfs"], 3),
                    decimal(&row["rms_dbfs"], 3),
                    decimal(&row["momentary_lufs"], 3),
                    decimal(&row["correlation"], 3),
                    decimal(&row["width"], 3)
                );
            }
            out
        }
        Analyze { mode: None, .. } => format!(
            "{} Hz  {} s\n{}",
            s("sample_rate"),
            decimal(&v["seconds"], 6),
            metrics(v, false)
        ),
        Analyze {
            mode: Some(Analysis::Spectrum { .. }),
            ..
        }
        | Analyze {
            mode: Some(Analysis::Response { .. }),
            ..
        } if v["points"].is_array() => frequency_rows(v),
        Analyze {
            mode: Some(Analysis::Spectrum { hz, .. }),
            ..
        } if hz.len() == 1 && (v["stereo"].is_object() || v["reference"].is_object()) => {
            frequency_rows(v)
        }
        Analyze {
            mode: Some(Analysis::Spectrum { hz, .. }),
            ..
        } if hz.len() == 1 => format!(
            "{}  {} Hz  {} dBFS  bin {}  requested {} Hz  Δ {} Hz",
            s("channel"),
            s("hz"),
            decimal(&v["dbfs"], 4),
            s("bin"),
            s("requested_hz"),
            s("bin_hz")
        ),
        Analyze {
            mode: Some(Analysis::Spectrum { .. }),
            ..
        } => spectrum(v),
        Analyze {
            mode: Some(Analysis::Spectrogram { .. }),
            ..
        } => spectrogram(v),
        Analyze {
            mode: Some(Analysis::Response { hz, .. }),
            ..
        } if hz.len() == 1 => format!(
            "{}  {} Hz  {} dB  {}°  group delay {} samples  requested {} Hz{}",
            s("channel"),
            s("hz"),
            decimal(&v["magnitude_db"], 4),
            decimal(&v["phase_deg"], 4),
            decimal(&v["group_delay_samples"], 6),
            s("requested_hz"),
            notices(&v["summary"])
        ),
        Analyze {
            mode: Some(Analysis::Response { .. }),
            ..
        } => response(v),
        Analyze {
            mode: Some(Analysis::Harmonics { .. }),
            ..
        } => harmonics(v),
        Analyze {
            mode: Some(Analysis::Compare { .. }),
            ..
        } => compare(v),
        Test { case, file, .. } => {
            let mut out = if case.is_some() {
                format!("{}  1 named case passed  {} faults", s("name"), s("faults"))
            } else if v["replay"] == true {
                format!(
                    "{}  stress replay  {} faults  {} frames",
                    s("name"),
                    s("faults"),
                    s("stress_frames")
                )
            } else {
                format!(
                    "{}  {} checks passed  {} faults  max block Δ {}  {} frames",
                    s("name"),
                    s("checks"),
                    s("faults"),
                    s("max_block_delta"),
                    s("stress_frames")
                )
            };
            if let Some(stress) = v.get("stress") {
                let _ = write!(
                    out,
                    "\nstress peak {}  {} dBFS  {} frame {}  --replay {}",
                    decimal(&v["stress_peak"], 6),
                    decimal(&stress["peak_dbfs"], 3),
                    val(stress, "channel"),
                    val(stress, "frame"),
                    val(stress, "case")
                );
                if stress["over_full_scale"] == true {
                    let _ = write!(
                        out,
                        "\n! HEADROOM  {} samples above 0 dBFS in this case. Check output gain before playback.",
                        val(stress, "over_samples")
                    );
                    for key in ["initial", "target"] {
                        if let Some(params) = stress[key].as_object().filter(|m| !m.is_empty()) {
                            let _ = write!(out, "\n  {key}");
                            for (id, value) in params.iter().take(8) {
                                let _ = write!(out, "  {id}={}", decimal(value, 6));
                            }
                            if params.len() > 8 {
                                let _ = write!(out, "  … --fields stress.{key}");
                            }
                        }
                    }
                    if v["replay"] != true {
                        let file = file.to_string_lossy();
                        let arg = if file
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b"-_./".contains(&c))
                        {
                            file.into_owned()
                        } else if cfg!(windows) {
                            format!("\"{file}\"")
                        } else {
                            format!("'{}'", file.replace('\'', "'\\''"))
                        };
                        let _ = write!(
                            out,
                            "\n  mud test {} --replay {} --out out/stress.wav",
                            arg,
                            val(stress, "case")
                        );
                    }
                }
                if v["silent"] == true {
                    out.push_str("\n! Silent stress output. Check the stimulus before relying on these results.");
                }
            }
            if let Some(path) = v["output"].as_str() {
                let _ = write!(out, "\n{path}");
            }
            for case in array(&v["cases"]) {
                let _ = write!(out, "\n{}", val(case, "name"));
                if case["values"].as_object().is_some_and(|v| !v.is_empty()) {
                    let _ = write!(out, "  {}", val(case, "values"));
                }
                band_checks(&mut out, case);
                for w in array(&case["windows"]) {
                    let _ = write!(
                        out,
                        "\n  frames [{}..{})",
                        val(w, "start_frame"),
                        val(w, "end_frame")
                    );
                    if w["values"].as_object().is_some_and(|v| !v.is_empty()) {
                        let _ = write!(out, "  {}", val(w, "values"));
                    }
                    band_checks(&mut out, w);
                }
            }
            out
        }
        Bench { matrix: true, .. } => {
            let realtime = v["realtime"] == true;
            let mut out = format!(
                "{}  {} stereo kernel callbacks  {}  {} misses\n    Hz   frames     mean %   p99.9 %     max %   misses",
                s("name"),
                s("total_callbacks"),
                if v["automated"] == true {
                    "automated"
                } else {
                    "fixed"
                },
                s("deadline_misses")
            );
            if realtime {
                out.push_str("  finish %");
            }
            for r in array(&v["rows"]) {
                let _ = write!(
                    out,
                    "\n{:>6}   {:>6}   {:>8.3}   {:>7.2}   {:>7.2}   {:>6}{}{}",
                    val(r, "rate"),
                    val(r, "block"),
                    r["mean_budget_pct"].as_f64().unwrap(),
                    r["p999_budget_pct"].as_f64().unwrap(),
                    r["max_budget_pct"].as_f64().unwrap(),
                    val(r, "deadline_misses"),
                    if r["deadline_met"] == false { " !" } else { "" },
                    if r["silent"] == true { " silent" } else { "" }
                );
                if let Some(finish) = r["max_response_budget_pct"].as_f64() {
                    let _ = write!(out, "  {finish:>8.2}");
                }
            }
            if let Some(cpu) = v["cpu_deadline_misses"].as_u64() {
                let _ = write!(out, "\n{cpu} thread CPU overruns");
            }
            if realtime {
                let _ = write!(
                    out,
                    "  {} kernel-only misses\nmacOS real-time thread. Finish and misses include wake delay.",
                    s("kernel_deadline_misses")
                );
            } else {
                out.push_str("\nUnpaced stress test. Misses count callback time only.");
            }
            out
        }
        Bench { .. } => {
            let us = |k: &str| v["callback_ns"][k].as_f64().unwrap_or(0.) / 1000.;
            let mut out = format!(
                "{}  {} Hz × {} frames  {} stereo callbacks\nµs  mean {:.3}  p50 {:.3}  p95 {:.3}  p99 {:.3}  p99.9 {:.3}  max {:.3}\n{:.2} µs budget  mean {}%  p99.9 {}%  max {}%  {}{} misses{}",
                s("name"),
                s("rate"),
                s("block"),
                s("iterations"),
                us("mean"),
                us("p50"),
                us("p95"),
                us("p99"),
                us("p999"),
                us("max"),
                v["deadline_ns"].as_f64().unwrap_or_default() / 1000.,
                decimal(&v["mean_budget_pct"], 4),
                decimal(&v["p999_budget_pct"], 2),
                decimal(&v["max_budget_pct"], 2),
                if v["deadline_misses"].as_u64().unwrap_or_default() > 0 {
                    "! "
                } else {
                    ""
                },
                s("deadline_misses"),
                if v["silent"] == true {
                    "\n! Silent benchmark output. Check the stimulus before relying on these results."
                } else {
                    ""
                }
            );
            if let Some(cpu) = v["cpu_deadline_misses"].as_u64() {
                let maximum = v["callback_cpu_ns"]["max"].as_f64().unwrap() / 1000.;
                let _ = write!(out, "\nThread CPU  max {maximum:.3} µs  {cpu} overruns");
            }
            if let Some(finish) = v["max_response_budget_pct"].as_f64() {
                let _ = write!(
                    out,
                    "\nmacOS real-time thread  worst finish {finish:.2}% including wake delay  {} kernel-only misses",
                    v["kernel_deadline_misses"]
                );
            } else {
                out.push_str("\nUnpaced stress test. Misses count callback time only.");
            }
            workload(&mut out, &v["workload"]);
            if v["alternate_workload"].is_object() {
                out.push_str("\nAutomated quality change (both paths can run during a transition)");
                workload(&mut out, &v["alternate_workload"]);
            }
            out
        }
        Doctor => format!(
            "{}\nSDK  MUD_TOOLS_DIR    Kernels  MUD_CACHE\nParallel jobs  --jobs overrides MUD_JOBS, then CMAKE_BUILD_PARALLEL_LEVEL",
            details(v, usize::MAX).trim_end()
        ),
        Serve | Lsp => unreachable!(),
    }
}

fn time(v: &Value) -> String {
    if v["start_s"].is_number() {
        format!("{}–{}s", decimal(&v["start_s"], 2), decimal(&v["end_s"], 2))
    } else {
        "–".into()
    }
}
fn percent(v: &Value) -> String {
    v.as_f64()
        .map(|x| format!("{}%", measured(100. * x, 2)))
        .unwrap_or_else(|| "–".into())
}
fn signed(v: &Value) -> String {
    v.as_f64()
        .map(|x| {
            format!(
                "{}{}",
                if x.is_sign_negative() { "" } else { "+" },
                measured(x, 3)
            )
        })
        .unwrap_or_else(|| "–".into())
}
fn notices(d: &Value) -> String {
    let mut out = String::new();
    for warning in array(&d["warnings"]) {
        let _ = write!(
            out,
            "  {}",
            if warning.is_string() {
                show(warning)
            } else {
                val(warning, "code")
            }
        );
        if warning["duration_s"].is_number() {
            let _ = write!(out, " {}s", decimal(&warning["duration_s"], 2));
        }
    }
    if !out.is_empty() {
        out.insert_str(0, "\n!");
    }
    out
}
fn metrics(v: &Value, brief: bool) -> String {
    let d = &v["dynamics"];
    let mut out = format!(
        "{}  RMS {} dBFS  crest {} dB",
        loudness(v),
        decimal(&v["rms_dbfs"], 3),
        decimal(&v["crest_db"], 3)
    );
    let _ = write!(
        out,
        "\nwidth {}  correlation {}  R−L {} dB  mono loss {} dB",
        decimal(&v["width"], 6),
        decimal(&v["correlation"], 6),
        signed(&d["balance_db"]),
        decimal(&d["mono_loss_db"], 3)
    );
    if !brief {
        let _ = write!(
            out,
            "\ncentroid {} Hz  rolloff95 {} Hz  DC {}  invalid {}",
            decimal(&v["centroid_hz"], 3),
            decimal(&v["rolloff_95_hz"], 3),
            decimal(&v["dc"], 6),
            v["non_finite"]
        );
        if let Some(b) = v["band_power_fractions"].as_array() {
            let _ = write!(
                out,
                "\npower <80/250/2k/6k/above Hz  {}",
                b.iter().map(percent).collect::<Vec<_>>().join("  ")
            );
        }
        if d["loudest"].is_object() {
            let _ = write!(
                out,
                "\nloudest {}  {} dBFS RMS  peak frame {}  max step {} at {}s",
                time(&d["loudest"]),
                decimal(&d["loudest"]["rms_dbfs"], 3),
                val(v, "peak_frame"),
                decimal(&v["max_step"], 4),
                decimal(&d["max_step"]["at_s"], 5)
            );
        }
        if d["onset_s"].is_number() {
            let _ = write!(
                out,
                "\nactive {}–{}s  gate {} dBFS  LRA {} LU",
                decimal(&d["onset_s"], 6),
                decimal(&d["active_end_s"], 6),
                val(d, "gate_dbfs"),
                decimal(&v["lra_lu"], 1)
            );
        }
    }
    out.push_str(&notices(d));
    if d["first_clip"].is_object() {
        let _ = write!(
            out,
            "\nfirst full scale {}s {}  frame {}",
            decimal(&d["first_clip"]["at_s"], 5),
            val(&d["first_clip"], "channel"),
            d["first_clip"]["frame"]
        );
    }
    let mono = &d["worst_mono"];
    if mono["mono_null"] == true || mono["loss_db"].as_f64().unwrap_or(0.) > 0.01 {
        let loss = if mono["mono_null"] == true {
            "null".to_owned()
        } else {
            format!("{} dB loss", decimal(&mono["loss_db"], 3))
        };
        let _ = write!(
            out,
            "\nworst mono {}  {}  correlation {}",
            time(mono),
            loss,
            decimal(&mono["correlation"], 6)
        );
    }
    out
}
fn frequency_rows(v: &Value) -> String {
    let transfer = v.get("phase_deg").is_some();
    let spatial = v["stereo"].is_object();
    let mut out = format!(
        "{}  Δ {} Hz\nrequested Hz    bin Hz  {}",
        val(v, "channel"),
        decimal(&v["bin_hz"], 4),
        if transfer {
            " gain dB   phase °   delay smp"
        } else if v.get("reference").is_some() {
            " avg dBFS  hold dBFS   ref dBFS   Δ dB"
        } else {
            " avg dBFS  hold dBFS"
        }
    );
    if spatial {
        out.push_str("     R−L °     coh²  mono loss dB");
    }
    let rows = if v["points"].is_array() {
        array(&v["points"])
    } else {
        std::slice::from_ref(v)
    };
    for p in rows {
        let _ = write!(
            out,
            "\n{:>12} {:>9}",
            show(&p["requested_hz"]),
            decimal(&p["hz"], 4)
        );
        let keys: &[&str] = if transfer {
            &["magnitude_db", "phase_deg", "group_delay_samples"]
        } else {
            &["dbfs", "hold_dbfs"]
        };
        for &key in keys {
            let _ = write!(out, " {:>9}", decimal(&p[key], 3));
        }
        if p.get("reference").is_some() {
            let _ = write!(
                out,
                " {:>10} {:>7}",
                decimal(&p["reference"]["dbfs"], 3),
                decimal(&p["delta_db"], 3)
            );
        }
        if spatial {
            let _ = write!(
                out,
                " {:>9} {:>8} {:>10}",
                decimal(&p["rl_phase_deg"], 2),
                decimal(&p["coherence"], 6),
                if p["mono_null"] == true {
                    "null".to_owned()
                } else {
                    decimal(&p["mono_loss_db"], 3)
                }
            );
        }
    }
    out.push_str(&notices(&v["summary"]));
    out
}
fn spectrum(v: &Value) -> String {
    let summary = &v["summary"];
    let mut out = format!(
        "{}  {} bins  Δ {} Hz  {} windows",
        val(v, "channel"),
        v["fft_size"].as_u64().unwrap_or_default() / 2 + 1,
        decimal(&v["bin_hz"], 4),
        v["windows"]
    );
    if summary["silent"] == true {
        return format!("{out}\nsilence");
    }
    if let Some(reference) = v.get("reference") {
        let _ = write!(
            out,
            "\nreference {}  peak {} Hz / {} dBFS  centroid {} Hz",
            path(&reference["source"]),
            decimal(&reference["peak_hz"], 3),
            decimal(&reference["peak_dbfs"], 3),
            decimal(&reference["summary"]["centroid_hz"], 3)
        );
    }
    let peaks = array(&summary["peaks"])
        .iter()
        .map(|p| format!("{} / {}", decimal(&p["hz"], 3), decimal(&p["dbfs"], 3)))
        .collect::<Vec<_>>();
    if peaks.is_empty() {
        out.push_str("\nNo distinct tonal peaks");
    } else {
        let _ = write!(out, "\npeaks Hz / dBFS  {}", peaks.join("   "));
    }
    let first = &v["tracks"][0];
    if let Some(share) = first["persistence"].as_f64() {
        let _ = write!(out, "\nlead peak  {:.1}% of windows", 100. * share);
        if let Some(drift) = first["drift_hz"].as_f64() {
            let _ = write!(out, "  span {drift:.4} Hz");
        }
    }
    if let Some(relative) = summary["secondary_dbc"].as_f64() {
        let _ = write!(out, "\nsecond peak  {relative:.2} dBc");
    }
    if let Some(bias) = summary["window_bias_db"].as_f64() {
        let _ = write!(
            out,
            "\n! Hann RMS differs from clip by {bias:+.2} dB. Check edge transients with analyze spectrogram"
        );
    }
    let _ = write!(
        out,
        "\nclip RMS {}  Hann RMS {} dBFS  centroid {} Hz  rolloff95 {} Hz  flatness {}",
        decimal(&summary["clip_rms_dbfs"], 3),
        decimal(&summary["rms_dbfs"], 3),
        decimal(&summary["centroid_hz"], 3),
        decimal(&summary["rolloff_95_hz"], 3),
        decimal(&summary["flatness"], 5)
    );
    if v["stereo"].is_object() {
        let p = &v["stereo"]["worst_fold"];
        if p.is_object() {
            let loss = if p["mono_null"] == true {
                "null".to_owned()
            } else {
                format!("{} dB", decimal(&p["mono_loss_db"], 3))
            };
            let _ = write!(
                out,
                "\nworst fold {loss} at bin {} Hz  {} dBFS  R−L {}°  coh² {}  gate {} dBFS",
                decimal(&p["hz"], 4),
                decimal(&p["dbfs"], 3),
                decimal(&p["rl_phase_deg"], 2),
                decimal(&p["coherence"], 6),
                decimal(&v["stereo"]["gate_dbfs"], 3)
            );
        }
    }
    let edges = array(&summary["band_edges_hz"]);
    let _ = write!(out, "\nband Hz / power");
    for (e, p) in edges.windows(2).zip(array(&summary["band_power_pct"])) {
        let _ = write!(out, "  {}–{} {}%", show(&e[0]), show(&e[1]), decimal(p, 2));
    }
    out
}
fn spectrogram(v: &Value) -> String {
    let a = &v["summary"];
    let mut out = format!(
        "{}  {} frames × {} bins  hop {:.5} ms  Δ {} Hz",
        val(v, "channel"),
        v["frames"],
        v["bins"],
        v["hop_seconds"].as_f64().unwrap_or(0.) * 1000.,
        decimal(&v["bin_hz"], 4)
    );
    if let Some(n) = a["silent_windows"].as_u64() {
        let _ = write!(out, "  {n} silent");
    }
    if let Some(edge) = v.get("edge").filter(|e| e["marked"] == true) {
        let _ = write!(
            out,
            "\nsharp edge  {}s  frame {}  {}  {} dB above local RMS",
            decimal(&edge["time_s"], 7),
            edge["frame"],
            val(edge, "channel"),
            decimal(&edge["contrast_db"], 2)
        );
    }
    if let Some(unseen) = v.get("unmeasured") {
        let _ = write!(
            out,
            "\n! {} unmeasured frames  {} per gap  {} tail",
            unseen["frames"], v["gap_frames"], v["unused_tail_frames"]
        );
        if let Some(db) = unseen["peak_dbfs"].as_f64() {
            let _ = write!(
                out,
                "  peak {} dBFS at {}s",
                measured(db, 3),
                decimal(&unseen["peak_s"], 6)
            );
        }
    }
    if let Some(page) = v.get("selection") {
        let start = page["windows"]["offset"].as_u64().unwrap_or_default();
        let first = page["bins"]["offset"].as_u64().unwrap_or_default();
        let count = page["bins"]["count"].as_u64().unwrap_or_default();
        let step = v["bin_hz"].as_f64().unwrap_or_default();
        let t0 = v["first_center_s"].as_f64().unwrap_or_default();
        let dt = v["hop_seconds"].as_f64().unwrap_or_default();
        let _ = write!(out, "\nrow  center s     bin dBFS   Hz →");
        for k in first..first + count {
            let _ = write!(out, " {:>9.3}", k as f64 * step);
        }
        for (i, row) in array(&v["dbfs"]).iter().enumerate() {
            let j = start + i as u64;
            let _ = write!(out, "\n{j:>6}  {:>11.6}            ", t0 + j as f64 * dt);
            for cell in array(row) {
                let _ = write!(out, " {:>9}", decimal(cell, 3));
            }
        }
        return out;
    }
    if let Some(points) = v["points"].as_array() {
        out.push_str("\nrequested s      Hz    center s        Hz      dBFS");
        for p in points {
            let _ = write!(
                out,
                "\n{:>10} {:>8}  {:>10} {:>9} {:>9}{}",
                show(&p["requested_s"]),
                show(&p["requested_hz"]),
                decimal(&p["time_s"], 6),
                decimal(&p["hz"], 4),
                decimal(&p["dbfs"], 3),
                if p["covered"] == false {
                    "  ! outside window"
                } else if p["partial"] == true {
                    "  edge"
                } else {
                    ""
                }
            );
        }
        return out;
    }
    if a["silent"] == true {
        return format!("{out}\nmeasured windows silent");
    }
    let _ = write!(
        out,
        "\nloudest {}s ({} dBFS RMS)  brightest {}s ({} Hz)",
        decimal(&a["loudest"]["time_s"], 3),
        decimal(&a["loudest"]["rms_dbfs"], 3),
        decimal(&a["brightest"]["time_s"], 3),
        decimal(&a["brightest"]["centroid_hz"], 3)
    );
    if a["largest_change"].is_object() {
        let _ = write!(
            out,
            "\nlargest spectral change {} at {}s",
            decimal(&a["largest_change"]["distance"], 3),
            decimal(&a["largest_change"]["time_s"], 3)
        );
    }
    let _ = write!(
        out,
        "\ntime             dominant Hz   RMS dBFS   centroid Hz"
    );
    for row in array(&a["slices"]) {
        let _ = write!(
            out,
            "\n{:<16} {:>11} {:>10} {:>13}",
            time(row),
            decimal(&row["dominant_hz"], 3),
            decimal(&row["rms_dbfs"], 3),
            decimal(&row["centroid_hz"], 3)
        );
    }
    out
}
fn response(v: &Value) -> String {
    let a = &v["summary"];
    let mut out = format!(
        "{}  {} bins  Δ {} Hz  onset {} ms  capture {} ms  impulse {}",
        val(v, "channel"),
        array(&v["hz"]).len(),
        decimal(&v["bin_hz"], 4),
        decimal(&a["onset_ms"], 3),
        decimal(&a["capture_ms"], 2),
        val(v, "amplitude")
    );
    out.push_str(&notices(a));
    if a["silent"] == true {
        return format!("{out}\nsilent capture");
    }
    let _ = write!(
        out,
        "\nmax {} dB at {} Hz  min {} dB at {} Hz  nulls {}",
        decimal(&a["maximum"]["magnitude_db"], 3),
        decimal(&a["maximum"]["hz"], 3),
        decimal(&a["minimum"]["magnitude_db"], 3),
        decimal(&a["minimum"]["hz"], 3),
        a["null_count"]
    );
    let _ = write!(out, "\n       Hz       dB    phase °   delay samples");
    for row in array(&a["bookmarks"]) {
        let _ = write!(
            out,
            "\n{:>9} {:>8} {:>10} {:>14}",
            decimal(&row["hz"], 3),
            decimal(&row["magnitude_db"], 3),
            decimal(&row["phase_deg"], 3),
            decimal(&row["group_delay_samples"], 5)
        );
    }
    out.push_str("\nDual-mono impulse. Only linear time-invariant effects have a fixed response.");
    out
}
fn harmonics(v: &Value) -> String {
    let a = &v["summary"];
    let order = v["max_order"].as_u64().unwrap_or_default();
    let (thd, series) = if order > 1 {
        (
            format!(
                "{} dB ({}%)",
                decimal(&v["thd_db"], 3),
                decimal(&v["thd_percent"], 4)
            ),
            if order == 2 {
                "H2".into()
            } else {
                format!("H2–{order}")
            },
        )
    } else {
        ("unavailable".into(), "no in-band overtones".into())
    };
    let mut out = format!(
        "{}  {} Hz  {} dBFS  THD {thd}  THD+N {} dB",
        val(v, "channel"),
        decimal(&v["fundamental_hz"], 3),
        decimal(&v["fundamental_dbfs"], 3),
        decimal(&v["thdn_db"], 3)
    );
    let _ = write!(
        out,
        "\n{series}  odd {} dBc  even {} dBc  residual {} dBFS RMS  DC {}",
        decimal(&a["odd_dbc"], 3),
        decimal(&a["even_dbc"], 3),
        decimal(&a["residual_dbfs"], 3),
        decimal(&v["dc"], 6)
    );
    for part in array(&a["strongest"]) {
        let _ = write!(
            out,
            "\nH{:<3} {:>9} Hz  {:>8} dBc  {:>8} dBFS",
            part["order"],
            decimal(&part["hz"], 3),
            decimal(&part["dbc"], 3),
            decimal(&part["dbfs"], 3)
        );
    }
    let alias = &a["strongest_alias"];
    if alias.is_object() {
        let _ = write!(
            out,
            "\nfolded candidates {} dBc  strongest H{} at {} Hz ({} dBc)",
            decimal(&v["alias_candidate_dbc"], 3),
            alias["order"],
            decimal(&alias["hz"], 3),
            decimal(&alias["dbc"], 3)
        );
    }
    out.push_str(&notices(a));
    out
}
fn measured_change(v: &Value) -> String {
    let gain = signed(&v["delta_db"]);
    if v["delta_upper_bound"] == true {
        format!("≤{gain}")
    } else {
        gain
    }
}
fn detail(out: &mut String, v: &Value) {
    let info = &v["detail"];
    if !info.is_object() {
        return;
    }
    for (key, title) in [("loss", "cut"), ("gain", "boost")] {
        let x = &info[key];
        if x.is_object() {
            let _ = write!(
                out,
                "  {title} {} Hz {} dB",
                decimal(&x["hz"], 3),
                measured_change(x)
            );
        }
    }
    let peak = &info["peak"];
    if peak.is_object() {
        let _ = write!(
            out,
            "  B−A {} dBFS at {}s",
            decimal(&peak["dbfs"], 3),
            decimal(&peak["at_s"], 4)
        );
        if peak["hz"].is_number() {
            let _ = write!(out, " / {} Hz", decimal(&peak["hz"], 3));
        }
    }
}

fn compare(v: &Value) -> String {
    let mut focused = String::new();
    if let Some(bands) = v["bands"].as_array() {
        let timed = v["windows"].is_array();
        let _ = write!(
            focused,
            "Focus  FFT {}  {} Hz/bin  RMS dBFS, gain dB  gate {} dBFS\n     Low Hz    High Hz",
            val(&bands[0], "fft_size"),
            decimal(&bands[0]["bin_hz"], 3),
            decimal(&bands[0]["gain_gate_dbfs"], 0)
        );
        if timed {
            focused.push_str("    Start s      End s");
        }
        focused.push_str("          A          B         Δ        B−A     L Δ     R Δ");
        for row in bands {
            let _ = write!(
                focused,
                "\n{:>11} {:>10}",
                val(row, "low_hz"),
                val(row, "high_hz")
            );
            if timed {
                let _ = write!(
                    focused,
                    " {:>10} {:>10}",
                    decimal(&row["start_s"], 6),
                    decimal(&row["end_s"], 6)
                );
            }
            let delta = row["gain_db"]
                .as_f64()
                .map(|g| {
                    if g.abs() < 0.00005 && g != 0. {
                        format!("{g:+.2e}")
                    } else {
                        format!("{g:+.4}")
                    }
                })
                .unwrap_or_else(|| "–".into());
            let _ = write!(
                focused,
                " {:>10} {:>10} {:>9} {:>10} {:>7} {:>7}",
                decimal(&row["a"]["rms_dbfs"], 3),
                decimal(&row["b"]["rms_dbfs"], 3),
                delta,
                decimal(&row["difference_dbfs"], 2),
                signed(&row["left_gain_db"]),
                signed(&row["right_gain_db"])
            );
            if !array(&row["warnings"]).is_empty() {
                let _ = write!(focused, "  {}", val(row, "warnings"));
            }
        }
        if v.get("a").is_none() {
            return focused;
        }
        focused.push('\n');
    }
    if let Some(windows) = v["windows"].as_array() {
        focused
            .push_str("start s    end s         Δ dB      L dB      R dB     B−A dBFS      corr");
        for row in windows {
            let _ = write!(
                focused,
                "\n{:<10} {:<10} {:>7} {:>9} {:>9} {:>12} {:>9}",
                decimal(&row["start_s"], 6),
                decimal(&row["end_s"], 6),
                signed(&row["gain_db"]),
                signed(&row["left_gain_db"]),
                signed(&row["right_gain_db"]),
                decimal(&row["difference_dbfs"], 2),
                decimal(&row["correlation"], 4)
            );
        }
        if v.get("a").is_none() {
            return focused;
        }
        focused.push('\n');
    }
    let s = &v["spectral_change"];
    let d = &v["changes"];
    let mut out = format!(
        "{focused}A {} LUFS  B {} LUFS  match {} dB ({})  correlation {}\nB−A {} dBFS RMS  matched {} dBFS  level {} dB  high/low {} dB",
        decimal(&v["a"]["lufs"], 2),
        decimal(&v["b"]["lufs"], 2),
        signed(&v["match_gain_db"]),
        val(v, "match_method"),
        decimal(&v["correlation"], 4),
        decimal(&v["difference_dbfs"], 2),
        decimal(&v["matched_difference_dbfs"], 2),
        signed(&s["rms_delta_db"]),
        signed(&s["balance_delta_db"])
    );
    let _ = write!(out, "\nWelch {} Hz/bin", decimal(&v["detail"]["bin_hz"], 3));
    detail(&mut out, v);
    if let Some(rows) = v["points"].as_array() {
        out.push_str("\n  bin Hz     A dBFS     B dBFS      Δ dB    B−A dBFS");
        for p in rows {
            let _ = write!(
                out,
                "\n{:>9}  {:>9}  {:>9}  {:>8}   {:>9}",
                decimal(&p["hz"], 4),
                decimal(&p["a_dbfs"], 2),
                decimal(&p["b_dbfs"], 2),
                measured_change(p),
                decimal(&p["residual_dbfs"], 2)
            );
        }
        return out;
    }
    let _ = write!(
        out,
        "\npower moved {} across bands  {} across bins  lag {} samples ({})",
        percent(&s["redistributed_fraction"]),
        percent(&s["bin_redistributed_fraction"]),
        val(&s["lag"], "samples"),
        val(&s["lag"], "status")
    );
    let _ = write!(out, "\nHz              Δ dB    relative dB    power A → B");
    for row in array(&s["bands"]) {
        let name = format!("{}–{}", val(row, "low_hz"), val(row, "high_hz"));
        let _ = write!(
            out,
            "\n{name:<12} {:>8}   {:>10}  {:>9} → {}",
            signed(&row["delta_db"]),
            signed(&row["relative_db"]),
            percent(&row["a_fraction"]),
            percent(&row["b_fraction"])
        );
    }
    let _ = write!(
        out,
        "\nlargest residual {}  {} dBFS   largest level change {}  {} dB",
        time(&d["worst_residual"]),
        decimal(&d["worst_residual"]["rms_dbfs"], 2),
        time(&d["worst_level"]),
        signed(&d["worst_level"]["delta_db"])
    );
    let _ = write!(
        out,
        "\nwidth Δ {} at {}  gained {}s  lost {}s",
        signed(&d["worst_width"]["delta"]),
        time(&d["worst_width"]),
        decimal(&d["gained_audio_s"], 2),
        decimal(&d["lost_audio_s"], 2)
    );
    for k in ["matched", "difference"] {
        if v[k].is_string() {
            let _ = write!(out, "\n{k}  {}", path(&v[k]));
        }
    }
    out
}

fn tail(out: &mut String, v: &Value) {
    let t = &v["tail"];
    if t.is_object() {
        let _ = write!(
            out,
            "\ntail {}/{} frames at {} dBFS{}",
            t["kept_frames"],
            t["padded_frames"],
            decimal(&t["threshold_dbfs"], 2),
            if t["guard_clipped"] == true {
                "  guard clipped, increase --tail"
            } else {
                ""
            }
        );
    }
}

fn audition(v: &Value) -> String {
    let cmp = &v["compare"];
    let s = &cmp["spectral_change"];
    let d = &cmp["changes"];
    let clip = &v["clip"];
    let mut out = format!(
        "{}  {} Hz  {} frames  {} faults  {} ms DSP  latency {} samples compensated\n{}  {}",
        val(v, "name"),
        v["rate"],
        v["frames"],
        v["faults"],
        decimal(&v["process_ms"], 2),
        v["latency_samples"],
        path(&v["dir"]),
        val(v, "files")
    );
    tail(&mut out, v);
    let _ = write!(
        out,
        "\nclip {}  {}s each from {}s  match {} dB",
        val(clip, "order"),
        decimal(&clip["each_s"], 2),
        decimal(&clip["start_s"], 3),
        signed(&cmp["match_gain_db"])
    );
    let _ = write!(
        out,
        "\n{} → {} LUFS  B−A {} dBFS RMS  high/low {} dB  power moved {}",
        decimal(&cmp["a"]["lufs"], 2),
        decimal(&cmp["b"]["lufs"], 2),
        decimal(&cmp["difference_dbfs"], 2),
        signed(&s["balance_delta_db"]),
        percent(&s["redistributed_fraction"])
    );
    let _ = write!(
        out,
        "\nWelch {} Hz/bin",
        decimal(&cmp["detail"]["bin_hz"], 2)
    );
    detail(&mut out, cmp);
    let change = &s["largest_shift"];
    if change.is_object() {
        let _ = write!(
            out,
            "\nlargest shift {}  {} dB relative  width Δ {} at {}",
            val(change, "band"),
            signed(&change["relative_db"]),
            signed(&d["worst_width"]["delta"]),
            time(&d["worst_width"])
        );
    }
    if let Some(worst) = v["stereo"]["worst_fold"].as_object() {
        let loss = if worst["mono_null"] == true {
            "null".to_owned()
        } else {
            format!("{} dB", decimal(&worst["mono_loss_db"], 2))
        };
        let _ = write!(
            out,
            "\nworst mono fold {loss} at {} Hz  gate {} dBFS",
            decimal(&worst["hz"], 2),
            decimal(&v["stereo"]["gate_dbfs"], 2)
        );
    }
    let _ = write!(out, "\nwet  {}", metrics(&cmp["b"], true));
    out
}
