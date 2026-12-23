//! CLI summaries and JSON-RPC over newline-delimited stdin/stdout.
use crate::{Action, Cli, audio::write_file, checked, compiler, execute, lab, query};
use anyhow::{Context, Result, bail, ensure};
use clap::{Args, Parser};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, Read, Write},
    path::{Path, PathBuf},
};

#[derive(Args, Default)]
pub struct Display {
    #[arg(skip)]
    rpc: bool,
    /// Expand the summary to the complete report. Can be very large
    #[arg(long, global = true)]
    full: bool,
    /// Write the full JSON result to a file, keep stdout short
    #[arg(long, global = true)]
    save: Option<PathBuf>,
    /// Select values or columns, e.g. points.hz,points.dbfs or points.0.hz
    #[arg(long, global = true)]
    fields: Option<String>,
    /// Optionally cap stdout in bytes (128..1000000), including --full
    #[arg(long, global = true)]
    budget: Option<usize>,
    /// Machine-readable results and diagnostics
    #[arg(long, global = true)]
    json: bool,
    /// Suppress successful output
    #[arg(long, short = 'q', global = true, conflicts_with = "json")]
    quiet: bool,
}

// Keep the result contract strict. Explain the shape of the measurement the
// caller actually ran, including projections that omit unrequested metrics.
fn field_hint(v: &Value, path: &str) -> Option<String> {
    let mut parts = path.split('.');
    let first = parts.next()?;
    let next = parts.find(|part| part.parse::<usize>().is_err());
    if first == "windows" && v.get("windows").is_none() && v.get("rms").is_some() {
        let name = next.filter(|k| v.get(*k).is_some()).unwrap_or("rms");
        return Some(format!(
            "For one interval use --fields {name}. Multiple intervals use windows.{name}"
        ));
    }
    if v["windows"]
        .get(0)
        .is_some_and(|row| row.get(first).is_some())
        && v.get(first).is_none()
    {
        return Some(format!(
            "Use --fields windows.{path} for all intervals or windows.0.{path} for the first"
        ));
    }
    if v.get("requested_hz").is_some() && v.get("bin").is_some() {
        let level = if v.get("dbfs").is_some() {
            "dbfs"
        } else {
            "magnitude_db"
        };
        if first == "points" {
            let name = next.filter(|k| v.get(*k).is_some()).unwrap_or(level);
            return Some(format!(
                "One --hz frequency uses --fields {name}. Multiple frequencies use points.{name}"
            ));
        }
        if first == level {
            return Some(format!(
                "One --hz frequency returns a scalar. Use --fields {level} or omit --hz to index bins"
            ));
        }
    }
    if first == "metrics"
        && let Some(name) = next
        && v.get(name).is_some()
    {
        return Some(format!("Use --fields {name} on this result"));
    }
    if v.get("aligned").is_some() && v.get("output").is_some() && v.get("kernel_hash").is_some() {
        let candidate = path
            .strip_prefix("wet.")
            .map(str::to_owned)
            .unwrap_or_else(|| format!("metrics.{path}"));
        if let Some(rows) = crate::find::selectors("render", &candidate).ok().flatten()
            && rows["matches"][0]["path"] == candidate
        {
            return Some(format!("Use --fields {candidate} on the plugin render"));
        }
    }
    if first == "edge" && v.get("hop_seconds").is_some() && v.get("plot").is_none() {
        return Some("Add --plot out/time.png to measure the spectrogram edge".into());
    }
    if first == "gain_db" && v.get("match_gain_db").is_some() {
        return Some("For B/A gain use --window START..END --fields windows.gain_db. match_gain_db is the level matching adjustment".into());
    }
    if matches!(first, "dynamics" | "history" | "clipped_samples" | "dc")
        && v.get("channel").is_some()
        && v.get("rms").is_some()
        && v.get(first).is_none()
    {
        return Some(format!(
            "This is a single-channel measurement. Use mud analyze FILE.wav --fields {path} on the plain WAV"
        ));
    }
    if first == "history"
        && let Some(rest) = path.strip_prefix("history.")
        && let Some(row) = v["history"]["rows"].get(0)
        && (row.get(rest).is_some()
            || rest
                .parse::<usize>()
                .is_ok_and(|i| v["history"]["rows"].get(i).is_some()))
    {
        return Some(format!("Use --fields history.rows.{rest}"));
    }
    None
}

/// Canonical paths are cheap even for large arrays. A name visible only in
/// compact output (e.g. decay_ms.db60) is also a valid selector. Materialize
/// that projection once and only on a lookup miss.
fn select(value: &Value, fields: &str) -> Result<Value> {
    fn lookup(mut v: &Value, key: &str, mut path: &str) -> Result<Value> {
        loop {
            let (part, rest) = path.split_once('.').unwrap_or((path, ""));
            v = match v {
                Value::Array(rows) => match part.parse::<usize>() {
                    Ok(i) => rows.get(i),
                    // A name on an array of records selects the same field
                    // on every record. Preserve order, nulls and row count.
                    Err(_) if rows.first().is_none_or(Value::is_object) => {
                        let column = rows
                            .iter()
                            .enumerate()
                            .map(|(i, row)| {
                                ensure!(
                                    row.is_object(),
                                    "unknown field {key}. Row {i} is not a record"
                                );
                                lookup(row, key, path).with_context(|| format!("row {i}"))
                            })
                            .collect::<Result<Vec<_>>>()?;
                        return Ok(Value::Array(column));
                    }
                    Err(_) => None,
                },
                _ => v.get(part),
            }
            .with_context(|| {
                let hint = match v {
                    Value::Object(map) => {
                        let prefix = key.strip_suffix(path).unwrap_or("");
                        format!(
                            "Available here: {}",
                            map.keys()
                                .take(12)
                                .map(|k| format!("{prefix}{k}"))
                                .collect::<Vec<_>>()
                                .join(", ")
                        )
                    }
                    Value::Array(arr) => {
                        format!("Array with {} entries. Use a zero-based index", arr.len())
                    }
                    _ => "This field is a scalar".to_owned(),
                };
                format!("unknown field {key}. {hint}")
            })?;
            if rest.is_empty() {
                return Ok(v.clone());
            }
            path = rest;
        }
    }
    let mut result = json!({"ok":true});
    let mut compact = None;
    for key in fields.split(',').map(str::trim) {
        let found = lookup(value, key, key).or_else(|e| {
            let brief = compact.get_or_insert_with(|| {
                let mut brief = value.clone();
                shrink(&mut brief);
                brief
            });
            lookup(brief, key, key).map_err(|_| match field_hint(value, key) {
                Some(hint) => anyhow::anyhow!("unknown field {key}. {hint}"),
                None => e,
            })
        })?;
        result[key] = found;
    }
    Ok(result)
}
type Obj = serde_json::Map<String, Value>;

fn shrink_ui_and_product(map: &mut Obj) {
    if map.contains_key("geometry")
        && map.contains_key("accessibility")
        && map.contains_key("controls")
    {
        // Keep both viewports and failures. Exact per-control bounds,
        // canvases and values stay queryable via --fields or --save.
        map.remove("controls");
        map.remove("values");
        map.remove("screenshot");
        if let Some(layout) = map.get_mut("layout").and_then(Value::as_object_mut) {
            let count = layout
                .get("issues")
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            let total = count as u64 + layout.get("omitted").and_then(Value::as_u64).unwrap_or(0);
            layout.retain(|k, _| k == "canvas_labels");
            layout.insert("findings".into(), json!(total));
        }
        if let Some(Value::Object(g)) = map.get_mut("geometry") {
            g.retain(|k, _| {
                matches!(
                    k.as_str(),
                    "width" | "height" | "overflowX" | "overflowY" | "devicePixelRatio"
                )
            });
        }
        if let Some(Value::Object(a)) = map.get_mut("accessibility") {
            a.retain(|k, _| {
                matches!(
                    k.as_str(),
                    "controlCount" | "visibleCount" | "unlabeled" | "focusableAriaHidden"
                )
            });
        }
    }
    // A validation result is only useful if both packaged formats
    // fit together. Timings and per-probe counts stay selectable.
    if map.contains_key("vst3") && map.contains_key("au") {
        for format in ["vst3", "au"] {
            if let Some(Value::Object(info)) = map.get_mut(format) {
                info.retain(|k, _| {
                    matches!(
                        k.as_str(),
                        "ok" | "max_abs"
                            | "ports_max_abs"
                            | "receipt"
                            | "bypass"
                            | "state"
                            | "editor"
                    )
                });
                if let Some(Value::Object(editor)) = info.get_mut("editor") {
                    editor.retain(|k, _| {
                        matches!(
                            k.as_str(),
                            "ok" | "parameter"
                                | "automation_max_abs"
                                | "spectrum_max_db"
                                | "reopened"
                                | "host_to_editor"
                                | "editor_to_host"
                                | "transactions"
                                | "bypass"
                        )
                    });
                }
            }
        }
    }
    if let Some(stress) = map.get_mut("stress").and_then(Value::as_object_mut) {
        stress.retain(|key, _| {
            matches!(
                key.as_str(),
                "case"
                    | "frame"
                    | "time_s"
                    | "channel"
                    | "peak_dbfs"
                    | "change_frame"
                    | "over_full_scale"
                    | "over_samples"
            )
        });
    }
}

fn shrink_spectral_and_tables(map: &mut Obj) {
    // Elide bulky raw inputs before serializing. A summary never claims
    // to contain an array when it only includes a fraction of its data.
    for key in [
        "hz",
        "dbfs",
        "hold_dbfs",
        "magnitude_db",
        "phase_deg",
        "group_delay_samples",
    ]
    .into_iter()
    .chain(crate::lab::STEREO_FIELDS.iter().copied())
    {
        if let Some(n) = map.get(key).and_then(Value::as_array).map(Vec::len) {
            map.remove(key);
            map.insert("arrays_omitted".into(), json!(true));
            map.entry("bins").or_insert(json!(n));
        }
    }
    if let Some(Value::Array(tracks)) = map.get_mut("tracks") {
        tracks.truncate(1);
    }
    // A frequency lookup already carries local values and reference
    // measurements. Do not repeat whole-spectrum statistics per query.
    if map.contains_key("peak_bin")
        && (map.contains_key("requested_hz") || map.contains_key("points"))
    {
        map.remove("summary");
        map.remove("stereo");
        map.remove("tracks");
    }
    if map.contains_key("sample_rate")
        && map
            .get("bands")
            .and_then(|b| b.get(0))
            .is_some_and(|b| b.get("passband_hz").is_some())
        && let Some(Value::Array(bands)) = map.remove("bands")
    {
        let timed = map.remove("windows").is_some();
        let mut columns = vec!["low_hz", "high_hz"];
        if timed {
            columns.extend(["start_s", "end_s"]);
        }
        columns.extend([
            "a_dbfs",
            "b_dbfs",
            "gain_db",
            "difference_dbfs",
            "left_gain_db",
            "right_gain_db",
        ]);
        let mut table = vec![];
        let mut warnings = vec![];
        for row in &bands {
            let mut cells = vec![row["low_hz"].clone(), row["high_hz"].clone()];
            if timed {
                cells.extend([row["start_s"].clone(), row["end_s"].clone()]);
            }
            cells.extend([row["a"]["rms_dbfs"].clone(), row["b"]["rms_dbfs"].clone()]);
            cells.extend(
                [
                    "gain_db",
                    "difference_dbfs",
                    "left_gain_db",
                    "right_gain_db",
                ]
                .map(|key| row[key].clone()),
            );
            if row["warnings"].as_array().is_some_and(|w| !w.is_empty()) {
                warnings.push(json!([table.len(), row["warnings"]]));
            }
            table.push(Value::Array(cells));
        }
        map.insert("count".into(), json!(table.len()));
        if let Some(first) = bands.first() {
            map.insert("fft_size".into(), first["fft_size"].clone());
            map.insert("bin_hz".into(), first["bin_hz"].clone());
            map.insert("gain_gate_dbfs".into(), first["gain_gate_dbfs"].clone());
        }
        if !warnings.is_empty() {
            map.insert("band_warnings".into(), Value::Array(warnings));
        }
        map.insert("columns".into(), json!(columns));
        map.insert("table".into(), Value::Array(table));
    }
    if map.get("windows").is_some_and(Value::is_array)
        && map.contains_key("sample_rate")
        && let Some(Value::Array(rows)) = map.remove("windows")
    {
        map.insert("count".into(), json!(rows.len()));
        map.insert(
            "columns".into(),
            json!([
                "start_s", "end_s", "gain_dB", "L_dB", "R_dB", "B-A_dBFS", "corr"
            ]),
        );
        map.insert(
            "table".into(),
            Value::Array(
                rows.iter()
                    .map(|r| {
                        json!([
                            r["start_s"],
                            r["end_s"],
                            r["gain_db"],
                            r["left_gain_db"],
                            r["right_gain_db"],
                            r["difference_dbfs"],
                            r["correlation"]
                        ])
                    })
                    .collect(),
            ),
        );
    }
}

fn shrink_experiments(map: &mut Obj) {
    if map.contains_key("clipped_settings")
        && let Some(Value::Array(rows)) = map.get_mut("rows")
    {
        // Keep the global event even in a large sweep. Explicit selectors
        // and saved reports retain every per-setting interval.
        let count = rows.len();
        rows.truncate(8);
        for row in rows.iter_mut() {
            if let Some(fields) = row.as_object_mut() {
                fields.retain(|k, _| {
                    matches!(
                        k.as_str(),
                        "settings"
                            | "source"
                            | "lufs"
                            | "lufs_delta"
                            | "true_peak_dbtp"
                            | "rms_dbfs"
                            | "correlation"
                            | "clipped_samples"
                            | "faults"
                    )
                });
            }
        }
        if count > rows.len() {
            map.insert("rows_omitted".into(), json!(count - 8));
        }
        if let Some(Value::Array(inputs)) = map.get_mut("inputs") {
            inputs.truncate(4);
        }
    }
    if map.contains_key("together")
        && map["count"] != 1
        && let Some(Value::Array(rows)) = map.remove("rows")
    {
        // Compact form keeps measurements for several frequencies even
        // under a small output budget. --fields reads the original rows.
        if map.contains_key("rates") {
            for key in ["kernel_hash", "block", "aligned", "warmup_frames", "frames"] {
                map.remove(key);
            }
            if map["fixed"] == json!([]) {
                map.remove("fixed");
            }
        }
        let mut groups = Vec::new();
        let mut table = Vec::new();
        for row in rows.iter().take(8) {
            let group = row["series"].as_u64().unwrap_or_default() as usize;
            if group >= groups.len() {
                let mut meta = vec![row["input_dbfs"].clone(), row["settings"].clone()];
                if map.contains_key("rates") {
                    meta.extend([
                        row["rate"].clone(),
                        row["start_s"].clone(),
                        row["end_s"].clone(),
                    ]);
                }
                groups.push(Value::Array(meta));
            }
            table.push(json!([
                group,
                row["hz"],
                row["left"]["gain_db"],
                row["right"]["gain_db"],
                row["left"]["phase_deg"],
                row["thd_db"]
            ]));
        }
        let key = if map.contains_key("rates") {
            "groups_dbfs_settings_rate_start_s_end_s"
        } else {
            "groups_dbfs_settings"
        };
        map.insert(key.into(), json!(groups));
        map.insert(
            "columns".into(),
            json!(["group", "Hz", "L_dB", "R_dB", "L_deg", "THD_L_dB"]),
        );
        if table.len() < rows.len() {
            map.insert("rows_omitted".into(), json!(rows.len() - table.len()));
        }
        map.insert("table".into(), json!(table));
    }
}

fn shrink_decay(map: &mut Obj) {
    if map.contains_key("rt60") && map.contains_key("crossings") {
        map.retain(|k, _| {
            matches!(
                k.as_str(),
                "ok" | "sample_rate" | "seconds" | "rt60" | "warnings" | "saved" | "plot" | "hint"
            )
        });
        if let Some(rows) = map["rt60"]["bands"].as_array_mut() {
            for row in rows {
                if let Some(obj) = row.as_object_mut() {
                    obj.retain(|k, _| !k.ends_with("_r_squared"));
                }
            }
        }
    }
    if map.contains_key("crossings") && map.contains_key("event_count") {
        if let Some(Value::Object(drops)) = map.remove("crossings") {
            let compact = drops
                .into_iter()
                .map(|(k, r)| (k, r["elapsed_ms"].clone()))
                .collect::<serde_json::Map<_, _>>();
            map.insert("decay_ms".into(), Value::Object(compact));
        }
        if let Some(Value::Array(periods)) = map.remove("periods") {
            // A diffuse tail can contain hundreds of local attacks.
            // Keep period measurements ahead of these heuristic peaks.
            map.retain(|key, _| {
                matches!(
                    key.as_str(),
                    "ok" | "sample_rate"
                        | "period_ms"
                        | "period_count"
                        | "start_ms"
                        | "event_count"
                        | "decay_ms"
                        | "silent"
                        | "warnings"
                        | "plot"
                        | "saved"
                )
            });
            map.insert(
                "columns".into(),
                json!([
                    "start_s",
                    "rms_dBFS",
                    "step_dB",
                    "peak_dBFS",
                    "crest_dB",
                    "R-L_dB",
                    "Hz",
                    "peak_ms"
                ]),
            );
            let table: Vec<_> = periods
                .iter()
                .take(8)
                .map(|r| {
                    json!([
                        r["start_s"],
                        r["rms_dbfs"],
                        r["step_db"],
                        r["peak_dbfs"],
                        r["crest_db"],
                        if r["balance_db"].is_number() {
                            &r["balance_db"]
                        } else {
                            &r["side"]
                        },
                        r["centroid_hz"],
                        r["peak_ms"]
                    ])
                })
                .collect();
            if periods.last().is_some_and(|r| r["partial"] == true) {
                map.insert("last_partial".into(), json!(true));
            }
            if periods.len() > table.len() {
                map.insert("rows_omitted".into(), json!(periods.len() - table.len()));
            }
            map.insert("table".into(), Value::Array(table));
        }
        if let Some(Value::Array(events)) = map.remove("events") {
            map.insert(
                "first_ms_channel_db".into(),
                json!(
                    events
                        .iter()
                        .take(4)
                        .map(|r| json!([r["elapsed_ms"], r["channel"], r["relative_db"]]))
                        .collect::<Vec<_>>()
                ),
            );
        }
    }
}

fn shrink_meters(map: &mut Obj) {
    // An explicit time query is a request for the actual intervals.
    if map.contains_key("history")
        && map.contains_key("points")
        && map.contains_key("peak_channels")
    {
        map.retain(|key, _| {
            matches!(
                key.as_str(),
                "ok" | "points"
                    | "start_s"
                    | "end_s"
                    | "sample_rate"
                    | "frames"
                    | "seconds"
                    | "plot"
                    | "saved"
                    | "clipped_samples"
                    | "over_samples"
                    | "non_finite"
            )
        });
    }
    if let Some(Value::Object(history)) = map.get_mut("history") {
        history.remove("rows");
        // Detailed channel levels and power shares remain selectable.
        // Keep room for timing, warnings and loudness at normal budgets.
        if map.contains_key("peak_channels") {
            for key in [
                "peak_channels",
                "rms_channels",
                "true_peak_channels",
                "dc_channels",
                "mid_peak_frame",
                "side_peak_frame",
                "mid_peak",
                "side_peak",
                "mid_rms",
                "side_rms",
                "band_power_fractions",
                "band_edges_hz",
                "true_peak",
            ] {
                map.remove(key);
            }
        }
    }
    if let Some(Value::Object(detail)) = map.get_mut("detail") {
        detail.retain(|k, _| matches!(k.as_str(), "bin_hz" | "bins" | "loss" | "gain" | "peak"));
        for selector in ["gain", "loss", "peak"] {
            if let Some(Value::Object(x)) = detail.get_mut(selector) {
                x.retain(|k, _| {
                    matches!(
                        k.as_str(),
                        "hz" | "delta_db" | "delta_upper_bound" | "at_s" | "dbfs"
                    )
                });
            }
        }
    }
    // Keep the measurements that let a caller pick the next query.
    if let Some(Value::Object(summary)) = map.get_mut("summary") {
        if let Some(Value::Array(slices)) = summary.remove("slices") {
            let rows = slices
                .iter()
                .map(|r| json!([r["start_s"], r["dominant_hz"], r["rms_dbfs"]]))
                .collect();
            summary.insert("slice_s_hz_dbfs".into(), Value::Array(rows));
            summary.remove("band_edges_hz");
        }
        if let Some(Value::Array(points)) = summary.get_mut("bookmarks") {
            points.retain(|point| {
                [100., 1000., 10000.].iter().any(|hz| {
                    point["hz"]
                        .as_f64()
                        .is_some_and(|v| (v - hz).abs() < 0.25 * hz)
                })
            });
        }
        for key in ["peaks", "strongest"] {
            if let Some(Value::Array(items)) = summary.get_mut(key) {
                items.truncate(4);
            }
        }
    }
    if let Some(Value::Object(dyns)) = map.get_mut("dynamics") {
        dyns.retain(|k, _| {
            matches!(
                k.as_str(),
                "onset_s"
                    | "active_end_s"
                    | "balance_db"
                    | "mono_loss_db"
                    | "warnings"
                    | "first_clip"
                    | "worst_mono"
            )
        });
    }
    if let Some(Value::Object(dyns)) = map.get_mut("changes") {
        dyns.retain(|k, _| {
            matches!(
                k.as_str(),
                "worst_level" | "worst_residual" | "gained_audio_s" | "lost_audio_s"
            )
        });
    }
    if let Some(Value::Object(s)) = map.get_mut("spectral_change") {
        s.retain(|k, _| {
            matches!(
                k.as_str(),
                "rms_delta_db"
                    | "balance_delta_db"
                    | "largest_shift"
                    | "bin_redistributed_fraction"
                    | "redistributed_fraction"
                    | "lag"
            )
        });
    }
    if let Some(Value::Object(sr)) = map.get_mut("reference") {
        sr.retain(|k, _| {
            matches!(
                k.as_str(),
                "source" | "peak_hz" | "peak_dbfs" | "dbfs" | "hz"
            )
        });
    }
    if map.contains_key("compare") && map.contains_key("clip") {
        // The complete audition is also available in report.json.
        for (name, fields) in [
            ("spectrogram", &["loudest", "largest_change", "silent"][..]),
            (
                "spectrum",
                &["centroid_hz", "rolloff_95_hz", "clip_rms_dbfs"][..],
            ),
        ] {
            if let Some(Value::Object(meter)) = map.get_mut(name) {
                meter.retain(|key, _| fields.contains(&key.as_str()));
            }
        }
    }
    if let Some(Value::Object(summary)) = map.get_mut("compare") {
        summary.retain(|k, _| {
            matches!(
                k.as_str(),
                "match_gain_db"
                    | "difference_dbfs"
                    | "correlation"
                    | "matched_difference_dbfs"
                    | "detail"
                    | "a"
                    | "b"
            )
        });
    }
}

fn shrink_symbols_and_harmonics(map: &mut Obj) {
    if map.contains_key("byte_start") && map.contains_key("kind") {
        for key in [
            "byte_start",
            "byte_end",
            "expr_start",
            "expr_end",
            "end_line",
            "end_column",
        ] {
            map.remove(key);
        }
        if map.contains_key("expression") {
            map.remove("source");
        }
    }
    if map.contains_key("thd")
        && let Some(Value::Array(records)) = map.remove("harmonics")
    {
        map.insert("harmonic_count".into(), json!(records.len()));
        for key in ["alias_candidates", "unresolved_alias_orders"] {
            if let Some(Value::Array(rows)) = map.get_mut(key) {
                let total = rows.len();
                rows.truncate(4);
                if total > 4 {
                    map.insert(format!("{key}_omitted"), json!(total - 4));
                }
            }
        }
        let mut partials = records
            .into_iter()
            .filter(|x| x["order"].as_u64().is_some_and(|n| n > 1) && x["dbc"].is_number())
            .collect::<Vec<_>>();
        partials.sort_by(|a, b| b["dbc"].as_f64().partial_cmp(&a["dbc"].as_f64()).unwrap());
        let top = partials
            .iter()
            .take(3)
            .map(|p| json!({"order":p["order"],"dbc":p["dbc"]}))
            .collect::<Vec<_>>();
        map.insert("strongest".into(), json!(top));
    }
    if let Some(Value::Array(records)) = map.get_mut("symbols") {
        for row in records {
            if let Some(fields) = row.as_object_mut() {
                fields.retain(|key, _| matches!(key.as_str(), "kind" | "name" | "type" | "line"));
            }
        }
    }
    if let Some(Value::Object(metrics)) = map.get_mut("metrics") {
        metrics.retain(|key, _| {
            matches!(
                key.as_str(),
                "peak"
                    | "rms"
                    | "peak_dbfs"
                    | "rms_dbfs"
                    | "lufs"
                    | "true_peak_dbtp"
                    | "clipped_samples"
                    | "non_finite"
                    | "correlation"
                    | "centroid_hz"
            )
        });
    }
    for key in ["a", "b"] {
        if let Some(Value::Object(metrics)) = map.get_mut(key) {
            metrics.retain(|key, _| {
                matches!(
                    key.as_str(),
                    "rms_dbfs" | "peak_dbfs" | "lufs" | "true_peak_dbtp"
                )
            });
        }
    }
}

// Compact the shape of a result, never its measurements. A retained number
// must round-trip identically through summaries, field queries and saved JSON.
fn shrink(v: &mut Value) {
    match v {
        Value::Object(map) => {
            shrink_ui_and_product(map);
            if map.contains_key("selection")
                && map.contains_key("hop_seconds")
                && map.contains_key("dbfs")
            {
                map.remove("summary");
                return;
            }
            // Assertion endpoints are a frequency interval, not FFT columns.
            if (map.contains_key("outside_db") || map.contains_key("gain_db"))
                && map.contains_key("channel")
                && map
                    .get("hz")
                    .and_then(Value::as_array)
                    .is_some_and(|a| a.len() == 2)
            {
                return;
            }
            shrink_spectral_and_tables(map);
            shrink_experiments(map);
            shrink_decay(map);
            shrink_meters(map);
            if map.contains_key("params") && map.contains_key("kernel_hash") {
                map.remove("symbols");
            }
            if map.contains_key("id") && map.contains_key("smooth_ms") {
                return;
            }
            shrink_symbols_and_harmonics(map);
            for value in map.values_mut() {
                shrink(value);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(shrink),
        _ => {}
    }
}

/// Select whole records before either formatter runs. Only called after
/// saving the complete result and never on explicit fields or full reports.
fn summarize(action: &Action, v: &mut Value) -> Option<String> {
    use crate::{Analysis, Output};
    use Action::*;
    let detail = match action {
        Analyze {
            mode: Some(Analysis::Spectrum { hz, .. }),
            ..
        }
        | Analyze {
            mode: Some(Analysis::Response { hz, .. }),
            ..
        } if hz.len() == 1 => "the detailed single-bin report".into(),
        Analyze {
            mode: Some(Analysis::Spectrum { fft, .. }),
            ..
        }
        | Analyze {
            mode: Some(Analysis::Response { fft, .. }),
            ..
        } => {
            format!("all {} frequency bins", fft / 2 + 1)
        }
        Analyze {
            mode: Some(Analysis::Spectrogram { page: Some(_), .. }),
            ..
        } => "page metadata and whole-file statistics".into(),
        Analyze {
            mode: Some(Analysis::Spectrogram { .. }),
            ..
        } => format!("the {} × {} time-frequency grid", v["frames"], v["bins"]),
        Analyze { mode: None, .. } if v["metrics"].is_object() => {
            v.as_object_mut()?.remove("values");
            "all reported observations".into()
        }
        Analyze { mode: None, .. } if v["max_third_difference"].is_object() => return None,
        Analyze { mode: None, .. } => {
            let frames = v["frames"].as_u64()?;
            let rate = v["sample_rate"].as_u64()?;
            let rows = crate::lab::history_rows(frames as usize, rate as u32);
            return Some(format!(
                "{rows} level windows. Use --at SECONDS for specific times or --fields history.rows.0 for one row. Save all with --save report.json."
            ));
        }
        Analyze {
            mode: Some(Analysis::Harmonics { .. }),
            ..
        } => format!("all {} harmonic orders and alias estimates", v["max_order"]),
        Analyze {
            mode: Some(Analysis::Compare { bands, window, .. }),
            ..
        } if !bands.is_empty() || !window.is_empty() => {
            "channel measurements for each region".into()
        }
        Analyze {
            mode: Some(Analysis::Compare { .. }),
            ..
        } => "spectral bins and time windows".into(),
        Analyze {
            mode: Some(Analysis::Probe(_)),
            ..
        }
        | Analyze {
            mode: Some(Analysis::Sweep(_)),
            ..
        } if v["count"] == 1 => "the complete measurement".into(),
        Analyze {
            mode: Some(Analysis::Probe(_)),
            ..
        }
        | Analyze {
            mode: Some(Analysis::Sweep(_)),
            ..
        } => format!("all {} measurement rows", v["count"]),
        Analyze {
            mode: Some(Analysis::Decay { rt60: true, .. }),
            ..
        } => {
            // The event list is only shown in the full report.
            if let Some(warnings) = v["warnings"].as_array_mut() {
                warnings.retain(|w| w != "events_limited");
            }
            "decay crossings, peaks and fit quality".into()
        }
        Analyze {
            mode: Some(Analysis::Decay {
                period_ms: Some(_), ..
            }),
            ..
        } => format!("all {} decay periods and detected peaks", v["period_count"]),
        Analyze {
            mode: Some(Analysis::Decay { .. }),
            ..
        } => "decay crossings and detected peaks".into(),
        Render {
            mode: Some(Output::Focus(_)),
            ..
        } => "passband and timing details".into(),
        Render {
            mode: Some(Output::Audition(_)),
            ..
        } => "the complete dry and wet comparison".into(),
        Render { mode: None, .. } => "render settings and channel measurements".into(),
        Bench { matrix: true, .. } => {
            for row in v["rows"].as_array_mut()? {
                row.as_object_mut()?.retain(|k, _| {
                    matches!(
                        k.as_str(),
                        "rate"
                            | "block"
                            | "realtime"
                            | "deadline_ns"
                            | "mean_budget_pct"
                            | "p999_budget_pct"
                            | "max_budget_pct"
                            | "max_response_budget_pct"
                            | "kernel_deadline_misses"
                            | "cpu_deadline_misses"
                            | "deadline_misses"
                            | "deadline_met"
                            | "faults"
                            | "silent"
                    )
                });
            }
            "all timing measurements per setting".into()
        }
        Bench { .. } => "all timing measurements".into(),
        Test { case: None, .. } => {
            let cases = v.get_mut("cases")?.as_array_mut()?;
            let count = cases.len();
            cases.truncate(4);
            if count > 4 {
                v["cases_omitted"] = json!(count - 4);
            }
            "case and stress details".into()
        }
        Test { .. } => "all case measurements".into(),
        Inspect { symbol: None, .. } | Symbols { .. } | Search { .. } => {
            let (key, limit) = match action {
                Inspect { .. } => ("params", 8),
                Symbols { .. } => ("symbols", 16),
                _ => ("matches", if v.get("command").is_some() { 12 } else { 5 }),
            };
            let rows = v.get_mut(key)?.as_array_mut()?;
            let count = rows.len();
            if count <= limit {
                return None;
            }
            rows.truncate(limit);
            v[format!("{key}_omitted")] = json!(count - limit);
            if matches!(action, Search { docs: true, .. }) {
                return None;
            }
            format!("all {count} {key}")
        }
        _ => return None,
    };
    Some(format!("Use --full for {detail}."))
}

/// Keep explicitly requested columns aligned when they exceed the budget.
/// Otherwise a prefix of one column and a whole second column can look paired.
fn column_prefix(
    v: &mut Value,
    budget: usize,
    size: &mut impl FnMut(&Value) -> usize,
) -> Option<Value> {
    let mut names = Vec::new();
    let mut metadata = Vec::new();
    let mut count = None;
    for (key, column) in v.as_object()? {
        if key == "ok" {
            continue;
        }
        let Some(n) = column.as_array().map(Vec::len) else {
            // Keep scalar context such as the sample rate beside a selected
            // column. Let the general budget handler reduce large records.
            if column.is_object() || size(column) >= budget {
                return None;
            }
            metadata.push(key.clone());
            continue;
        };
        if count.is_some_and(|old| old != n) {
            return None;
        }
        count = Some(n);
        names.push(key.clone());
    }
    let count = count?;
    if count == 0 {
        return None;
    }
    let mut out = json!({"ok":true,"truncated":true,"hint":"omit --budget","rows_omitted":count});
    for name in &names {
        out[name] = json!([]);
    }
    for name in metadata {
        out[&name] = v[&name].clone();
    }
    let mut bytes = size(&out);
    if bytes >= budget {
        return None;
    }
    let mut kept = 0;
    for i in 0..count {
        for name in &names {
            bytes += usize::from(i > 0) + size(&v[name][i]);
            if bytes >= budget {
                break;
            }
        }
        if bytes >= budget {
            break;
        }
        kept += 1;
    }
    for name in names {
        v[&name].as_array_mut()?.truncate(kept);
        out[&name] = v[&name].take();
    }
    out["rows_omitted"] = json!(count - kept);
    Some(out)
}

impl Display {
    pub fn progress(&self) -> bool {
        !self.rpc && !self.json && !self.quiet && self.fields.is_none()
    }

    pub fn build_settings(&self, jobs: Option<u32>) -> Result<crate::toolchain::Build> {
        crate::toolchain::Build::new(jobs, self.progress())
    }

    pub fn protect_input(&self, input: &Path) -> Result<()> {
        if let Some(path) = &self.save {
            crate::protect(input, path)?;
        }
        Ok(())
    }
    /// Avoid building the large numeric matrices that would only be dropped
    /// by the bounded text / JSON projections.
    pub fn needs(&self, key: &str) -> bool {
        self.full
            || self.save.is_some()
            || self.fields.as_ref().is_some_and(|keys| {
                keys.split(',')
                    .any(|s| s.trim().split('.').next() == Some(key))
            })
    }
    // Keep DSP selection independent of the wire format. Plots and saved
    // reports need full evidence, even if stdout names just one number.
    pub fn analysis(&self, points: bool, plot: bool) -> lab::Analysis {
        if self.save.is_some() || plot {
            return lab::Analysis::REPORT;
        }
        if let Some(keys) = &self.fields {
            let top = keys.split(',').map(|k| {
                let mut path = k.trim().split('.');
                match path.next() {
                    Some("windows") => path
                        .find(|s| s.parse::<usize>().is_err())
                        .unwrap_or("windows"),
                    other => other.unwrap_or_default(),
                }
            });
            return lab::Analysis::selected(top.chain(points.then_some("history")));
        }
        if self.full {
            return lab::Analysis::REPORT;
        }
        if points {
            // Compact JSON also reports whole-file clip and over counts.
            return lab::Analysis::selected(["history", "clipped_samples"].into_iter());
        }
        if self.json {
            lab::Analysis::REPORT
        } else {
            lab::Analysis::SUMMARY
        }
    }
    pub fn render_metrics(&self) -> Option<lab::Analysis> {
        if self.save.is_some() {
            return Some(lab::Analysis::SUMMARY);
        }
        let Some(keys) = &self.fields else {
            return (!self.quiet).then_some(lab::Analysis::SUMMARY);
        };
        if keys.split(',').any(|k| k.trim() == "metrics") {
            return Some(lab::Analysis::SUMMARY);
        }
        let mut metrics = keys
            .split(',')
            .filter_map(|k| k.trim().strip_prefix("metrics.")?.split('.').next())
            .peekable();
        metrics.peek()?;
        Some(lab::Analysis::selected(metrics).without_history())
    }
    /// Numeric matrix selectors can use just the named STFT windows.
    /// Saving a report, requesting the full matrix or a whole-file statistic
    /// always takes precedence. Other fields are metadata and --at points.
    pub fn time_rows(&self, page: bool) -> Option<Vec<usize>> {
        if self.save.is_some() {
            return None;
        }
        let mut rows = vec![];
        for key in self.fields.as_ref()?.split(',').map(str::trim) {
            let mut path = key.split('.');
            match path.next()? {
                "dbfs" if page => (), // Returned indices are local to the rectangle.
                "dbfs" => rows.push(path.next()?.parse().ok()?),
                "summary" | "unmeasured" | "arrays_omitted" => return None,
                _ => (),
            }
        }
        Some(rows)
    }

    /// An explicit field outside the selection, file or full report always
    /// wins over a focused query, even in combination with a byte budget.
    pub fn can_limit_to(&self, fields: &[&str]) -> bool {
        !self.full
            && self.save.is_none()
            && self.fields.as_ref().is_none_or(|keys| {
                keys.split(',')
                    .all(|s| fields.contains(&s.trim().split('.').next().unwrap_or("")))
            })
    }
    pub fn validate(&self) -> Result<()> {
        if let Some(budget) = self.budget {
            ensure!(
                (128..=1000000).contains(&budget),
                "--budget must be 128..1000000"
            );
        }
        if let Some(keys) = &self.fields {
            ensure!(
                keys.split(',')
                    .all(|k| k.split('.').all(|p| !p.trim().is_empty())),
                "use non-empty field names"
            );
        }
        if let Some(p) = &self.save {
            ensure!(
                !p.file_name()
                    .is_some_and(|f| f.eq_ignore_ascii_case(crate::project::CONFIG)),
                "mud.toml is reserved for project settings. Save results to a different file"
            );
            // Models are project assets with the same extension as CLI reports.
            if p.is_file()
                && p.metadata()?.len() <= 16 * 1024 * 1024
                && let Ok(data) = serde_json::from_reader::<_, Value>(std::fs::File::open(p)?)
            {
                ensure!(
                    !(data.get("version").is_some()
                        && data.get("inputs").is_some()
                        && data["layers"].is_array()),
                    "--save would overwrite a model asset"
                );
            }
            ensure!(
                p.extension().is_some_and(|e| e == "json"),
                "--save requires a .json path"
            );
        }
        Ok(())
    }
    fn project(&self, mut v: Value) -> Result<Value> {
        let Some(keys) = &self.fields else {
            if let Some(path) = &self.save {
                write_file(path, serde_json::to_vec(&v)?)?;
            }
            return Ok(v);
        };
        let key = keys.trim();
        if self.save.is_none() && !key.contains([',', '.']) && v.get(key).is_some() {
            // A raw matrix can be millions of values. Move it when possible.
            let mut selection = json!({"ok": true});
            selection[key] = v[key].take();
            return Ok(selection);
        }
        let selection = select(&v, keys)?;
        if let Some(path) = &self.save {
            write_file(path, serde_json::to_vec(&v)?)?;
        }
        Ok(selection)
    }

    pub fn print(&self, action: &Action, value: Value, out: &mut impl Write) -> Result<()> {
        if self.json {
            let data = self.present(value, Some(action))?;
            serde_json::to_writer(&mut *out, &data)?;
            out.write_all(b"\n")?;
            return Ok(());
        }
        let mut v = self.project(value)?;
        if !self.quiet {
            let budget = self.budget.unwrap_or(usize::MAX);
            let mut s = if let Some(keys) = &self.fields {
                crate::text::selected(&v, keys, budget)
            } else {
                let manual = matches!(
                    action,
                    Action::Lang { .. }
                        | Action::Guide
                        | Action::Describe { .. }
                        | Action::Search { .. }
                        | Action::Commands { .. }
                );
                if self.full && !manual {
                    let mut details = crate::text::details(&v, budget);
                    if let Some(p) = &self.save {
                        details.push_str(&format!("saved {}\n", p.display()));
                    }
                    if details.len() <= budget {
                        out.write_all(details.as_bytes())?;
                        return Ok(());
                    }
                }
                let hint = if self.full {
                    None
                } else {
                    summarize(action, &mut v)
                };
                let mut summary = crate::text::format(action, &v);
                if let Some(p) = v["plot"].as_str() {
                    summary.push_str(&format!("\nplot  {p}"));
                }
                if self.full && !manual {
                    summary.insert_str(0, "Summary only · details exceed --budget\n");
                } else if let Some(hint) = hint {
                    summary.push('\n');
                    summary.push_str(&hint);
                }
                summary
            };
            if let Some(p) = &self.save {
                if !s.is_empty() {
                    s.push('\n');
                }
                s.push_str(&format!("saved {}", p.display()));
            }
            out.write_all(crate::text::fit(s, budget).as_bytes())?;
        }
        Ok(())
    }

    fn present(&self, v: Value, action: Option<&Action>) -> Result<Value> {
        let mut v = self.project(v)?;
        if let Some(p) = &self.save {
            v["saved"] = json!(p);
        }
        if !self.full && self.fields.is_none() {
            let hint = action.and_then(|a| summarize(a, &mut v));
            if !v["observations"].is_number() || !v["metrics"].is_object() {
                shrink(&mut v);
            }
            if let Some(hint) = hint {
                v["hint"] = Value::String(hint);
            }
        }
        let Some(budget) = self.budget else {
            return Ok(v);
        };
        // Stop measuring at the user's byte budget. Never allocate a serialized
        // copy of a multi-million-cell array just to find out that it won't fit.
        let mut scratch = vec![0u8; budget - 1];
        let mut size = |value: &Value| {
            let mut remaining = &mut scratch[..];
            if serde_json::to_writer(&mut remaining, value).is_err() {
                budget
            } else {
                budget - 1 - remaining.len()
            }
        };
        if size(&v) < budget {
            return Ok(v);
        }
        if self.full && self.fields.is_none() {
            shrink(&mut v);
            v["truncated"] = Value::Bool(true);
            v["hint"] = json!("--fields KEY or --save result.json");
            if size(&v) < budget {
                return Ok(v);
            }
        }
        if let Some(offset) = v["selection"]["windows"]["offset"].as_u64()
            && let Some(rows) = v["dbfs"].as_array()
        {
            // The next page starts at the first row the caller did not
            // receive. A truncated response must never skip part of a page.
            let mut page = json!({"ok":true, "truncated":true,"hint":"omit --budget or use a smaller page",
                "selection":v["selection"], "dbfs":[], "rows_omitted":rows.len()});
            let mut n = 0;
            let mut bytes = size(&page) + 20; // reserve room for a new next offset
            for row in rows {
                bytes += usize::from(n > 0) + size(row);
                if bytes >= budget {
                    break;
                }
                n += 1;
            }
            page["rows_omitted"] = json!(rows.len() - n);
            page["selection"]["windows"]["count"] = json!(n);
            if n < rows.len() {
                page["selection"]["windows"]["next"] = json!(offset + n as u64);
            }
            page["dbfs"] = Value::Array(rows[..n].to_vec());
            if size(&page) < budget {
                return Ok(page);
            }
        }
        if self.fields.is_some()
            && let Some(prefix) = column_prefix(&mut v, budget, &mut size)
        {
            return Ok(prefix);
        }
        let hint = if v.get("matches").is_some() && v.get("command").is_some() {
            "narrow the field name or omit --budget"
        } else if self.fields.is_some() {
            "omit --budget or use --save result.json"
        } else {
            "--fields KEY or --save result.json"
        };
        let mut result = json!({"ok":true,"truncated":true,"hint":hint});
        let obj = v.as_object_mut().context("expected object")?;
        // Give machines typed prefixes instead of changing arrays into
        // dictionaries or compact strings when the byte budget is tight.
        // Only whole records fit. The full object remains selectable.
        for key in [
            "command",
            "query",
            "count",
            "matches",
            "name",
            "code",
            "checks",
            "stress_peak",
            "stress",
            "max_block_delta",
            "param_count",
            "symbol_count",
            "latency_samples",
            "params",
            "symbols",
            "text",
            "dir",
            "files",
            "clip",
            "script",
            "errors",
            "audio_time_s",
            "audio_updates",
            "screenshot",
            "saved",
            "plot",
            "clipped_settings",
            "faults",
            "columns",
            "band_warnings",
            "groups_dbfs_settings",
            "groups_dbfs_settings_rate_start_s_end_s",
            "rates",
            "period_count",
            "period_ms",
            "start_ms",
            "last_partial",
            "table",
            "windows",
            "periods",
            "worst_mono",
            "rows",
            "rows_omitted",
            "points",
            "detail",
            "clips",
            "input_count",
            "ranges",
            "warnings",
            "onset_s",
            "event_count",
            "regular_spacing_ms",
            "decay_ms",
            "first_ms_channel_db",
            "output",
            "selection",
            "arrays_omitted",
            "requested_hz",
            "hz",
            "dbfs",
            "magnitude_db",
            "phase_deg",
            "group_delay_samples",
            "hold_dbfs",
            "delta_db",
            "left_dbfs",
            "right_dbfs",
            "mid_dbfs",
            "side_dbfs",
            "rl_phase_deg",
            "coherence",
            "mono_loss_db",
            "mono_null",
            "stereo",
            "summary",
            "spectral_change",
            "changes",
            "dynamics",
            "history",
            "metrics",
            "reference",
            "frames",
            "rate",
            "peak_dbfs",
            "rms_dbfs",
            "lufs",
            "true_peak_dbtp",
            "peak_hz",
            "thd",
            "thdn",
            "kernel_hash",
            "peak",
            "rms",
            "clipped_samples",
            "non_finite",
            "correlation",
            "bins",
            "fft_size",
        ] {
            if let Some(val) = obj.remove(key) {
                // Bound a prefix in one pass. Avoid repeatedly serializing
                // large arrays while looking for a suitable length.
                if let Value::Array(mut items) = val {
                    result[key] = json!([]);
                    let base = size(&result);
                    let mut bytes = base;
                    let mut n = 0;
                    for item in &items {
                        bytes += usize::from(n > 0) + size(item);
                        if bytes >= budget {
                            break;
                        }
                        n += 1;
                    }
                    if base >= budget || n == 0 && !items.is_empty() {
                        result.as_object_mut().unwrap().remove(key);
                    } else {
                        items.truncate(n);
                        result[key] = Value::Array(items);
                    }
                } else {
                    result[key] = val;
                    if size(&result) >= budget {
                        result.as_object_mut().unwrap().remove(key);
                    }
                }
            }
        }
        obj.remove("truncated");
        obj.remove("hint");
        let mut keys: Vec<_> = obj.keys().cloned().collect();
        keys.sort_by_cached_key(|k| size(&obj[k]));
        for key in keys {
            result[&key] = obj.remove(&key).unwrap();
            if size(&result) >= budget {
                result.as_object_mut().unwrap().remove(&key);
                break;
            }
        }
        Ok(result)
    }
}
pub fn diagnostic(e: &anyhow::Error) -> Value {
    if let Some(d) = e.downcast_ref::<compiler::Diagnostic>() {
        let mut v = json!(d);
        if d.advice.is_none()
            && let Some(hint) = d.hint()
        {
            v["fix_hint"] = json!(hint);
        }
        return v;
    }
    if let Some(d) = e.downcast_ref::<crate::product::UiDiagnostic>() {
        return json!(d);
    }
    let text = format!("{e:#}");
    json!({"code":"MUD","message":text.chars().take(1000).collect::<String>()})
}

fn dispatch(method: &str, p: &Value) -> Result<Value> {
    match method {
        "capabilities" => Ok(
            json!({"name":"mud","version":env!("CARGO_PKG_VERSION"),"methods":["capabilities","check","inspect","symbols","graph","run"],"transport":"jsonrpc-lines","precision":"roundtrip"}),
        ),
        "check" | "inspect" | "symbols" | "graph" => {
            let file = p["path"].as_str().map(Path::new);
            let mut v = if method == "check"
                && p["source"]
                    .as_str()
                    .is_some_and(crate::measure::source_is_plan)
            {
                crate::measure::check_source(
                    file.unwrap_or(Path::new("<memory>")),
                    p["source"].as_str().unwrap(),
                )?
            } else if method == "check"
                && p["source"].is_null()
                && file.is_some_and(crate::measure::is_plan)
            {
                crate::measure::check_file(file.unwrap())?
            } else {
                let vendor = file.map(crate::project::vendor).transpose()?;
                let c = match (file, p["source"].as_str()) {
                    (Some(path), Some(source)) => compiler::compile_overlay(path, source)?,
                    (Some(path), None) => compiler::compile(path)?,
                    (None, Some(source)) => compiler::compile_str(source)?,
                    _ => bail!("provide path or source"),
                };
                match method {
                    "check" => checked(&c),
                    "symbols" => json!({"symbols":c.symbols}),
                    "graph" => query::graph(&c),
                    _ => {
                        if let Some(id) = p["symbol"].as_str() {
                            query::definition_from(&c, id, file, p["source"].as_str())?
                        } else {
                            query::inspect(
                                &c,
                                vendor.as_deref().unwrap_or(crate::project::DEFAULT_VENDOR),
                                serde_json::from_value(
                                    p.get("rate").cloned().unwrap_or(json!(48000)),
                                )?,
                                serde_json::from_value(
                                    p.get("block").cloned().unwrap_or(json!(128)),
                                )?,
                                &serde_json::from_value::<Vec<String>>(
                                    p.get("set").cloned().unwrap_or(json!([])),
                                )?,
                                serde_json::from_value(
                                    p.get("offline").cloned().unwrap_or(json!(false)),
                                )?,
                            )?
                        }
                    }
                }
            };
            v["ok"] = json!(true);
            if let Some(limit) = p.get("budget") {
                let display = Display {
                    budget: Some(
                        serde_json::from_value(limit.clone())
                            .context("expected integer budget in bytes")?,
                    ),
                    fields: p["fields"].as_str().map(str::to_owned),
                    json: true,
                    ..Display::default()
                };
                display.validate()?;
                return display.present(v, None);
            }
            if let Some(keys) = p["fields"].as_str() {
                v = select(&v, keys)?;
            }
            Ok(v)
        }
        "run" => {
            let mut args = vec![String::from("mud")];
            args.extend(serde_json::from_value::<Vec<String>>(p["args"].clone())?);
            let mut cli = Cli::try_parse_from(args)?;
            ensure!(
                !matches!(cli.action, Action::Serve | Action::Lsp),
                "cannot nest protocol processes"
            );
            cli.display.validate()?;
            cli.display.rpc = true;
            cli.display
                .present(execute(&cli.action, &cli.display)?, Some(&cli.action))
        }
        _ => bail!("method not found"),
    }
}

pub fn request(bytes: &[u8]) -> Option<Value> {
    let r: Value = match serde_json::from_slice(bytes) {
        Ok(v) => v,
        Err(_) => {
            return Some(
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}),
            );
        }
    };
    let id = &r["id"];
    let method = r["method"].as_str().unwrap_or("");
    if r["jsonrpc"] != "2.0"
        || method.is_empty()
        || !(id.is_number() || id.is_string() || id.is_null())
    {
        return Some(
            json!({"jsonrpc":"2.0","id":null,"error":{"code":-32600,"message":"Invalid Request"}}),
        );
    }
    let mut reply = json!({"jsonrpc":"2.0","id":id});
    if !r["params"].is_null() && !r["params"].is_object() {
        reply["error"] = json!({"code":-32602,"message":"Provide an object for params"});
    } else {
        match dispatch(method, &r["params"]) {
            Ok(v) => reply["result"] = v,
            Err(e) => {
                let data = diagnostic(&e);
                let code = if e.to_string() == "method not found" {
                    -32601
                } else {
                    -32000
                };
                reply["error"] = json!({"code":code,"message":data["message"],"data":data});
            }
        }
    }
    r.get("id").map(|_| reply)
}

pub fn serve() -> Result<()> {
    let mut input = io::stdin().lock();
    let mut out = io::stdout().lock();
    let mut line = Vec::new();
    loop {
        line.clear();
        const LIMIT: u64 = 8 * 1024 * 1024;
        if input
            .by_ref()
            .take(LIMIT + 1)
            .read_until(b'\n', &mut line)?
            == 0
        {
            break;
        }
        if line.len() as u64 > LIMIT {
            if !line.ends_with(b"\n") {
                input.skip_until(b'\n')?;
            }
            writeln!(
                out,
                "{}",
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32600,"message":"Request exceeds 8 MiB"}})
            )?;
            out.flush()?;
            continue;
        }
        if let Some(v) = request(&line) {
            serde_json::to_writer(&mut out, &v)?;
            out.write_all(b"\n")?;
            out.flush()?;
        }
    }
    Ok(())
}
