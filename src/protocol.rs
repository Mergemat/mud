//! Bounded CLI summaries and JSON-RPC over newline-delimited stdin/stdout.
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
    /// Return full precision and all bins. May be large
    #[arg(long, global = true)]
    full: bool,
    /// Write the full JSON result to a file, keep stdout short
    #[arg(long, global = true)]
    save: Option<PathBuf>,
    /// Select values or columns, e.g. points.hz,points.dbfs or points.0.hz
    #[arg(long, global = true)]
    fields: Option<String>,
    /// Limit result bytes even with --full (128..1000000, default 1024 or unlimited for --full)
    #[arg(long, global = true)]
    budget: Option<usize>,
    /// Machine-readable results and diagnostics
    #[arg(long, global = true)]
    json: bool,
    /// Suppress successful output
    #[arg(long, short = 'q', global = true, conflicts_with = "json")]
    quiet: bool,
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
                    Value::Object(map) => format!(
                        "Available here: {}",
                        map.keys().take(20).cloned().collect::<Vec<_>>().join(", ")
                    ),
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
            lookup(brief, key, key).map_err(|_| e)
        })?;
        result[key] = found;
    }
    Ok(result)
}
// Rounding an amplitude saves bytes. Rounding a query or an interval can
// move it across a sample boundary, even in a ten-second recording.
fn coordinate(key: &str) -> bool {
    key.ends_with("_s")
        || key.starts_with("requested_")
        || matches!(
            key,
            "Hz" | "hz" | "low_hz" | "high_hz" | "hop_seconds" | "seconds"
        )
}
fn shrink_rows(rows: &mut Value, exact: &[usize]) {
    if let Value::Array(rows) = rows {
        for row in rows {
            if let Value::Array(cells) = row {
                for (i, cell) in cells.iter_mut().enumerate() {
                    if !exact.contains(&i) {
                        shrink(cell);
                    }
                }
            }
        }
    }
}

fn shrink(v: &mut Value) {
    match v {
        Value::Object(map) => {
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
                    let total =
                        count as u64 + layout.get("omitted").and_then(Value::as_u64).unwrap_or(0);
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
            if map.contains_key("text") && map.contains_key("command") {
                // Prefer the readable contract. The whole parser schema is
                // still available via --fields arguments, --save or --full.
                map.remove("arguments");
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
                        "case" | "frame" | "time_s" | "channel" | "peak_dbfs" | "change_frame"
                    )
                });
            }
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
            // Elide bulky raw inputs before serializing. A summary never claims
            // to contain an array when it only includes a fraction of its data.
            for key in [
                "hz",
                "dbfs",
                "hold_dbfs",
                "magnitude_db",
                "phase_deg",
                "group_delay_samples",
                "phase_rad",
                "unwrapped_phase_rad",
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
            if map.contains_key("clipped_settings")
                && let Some(Value::Array(rows)) = map.get_mut("rows")
            {
                // Keep the global event even in a large sweep. Explicit selectors
                // and saved reports retain every per-setting interval.
                for row in rows {
                    if let Some(fields) = row.as_object_mut() {
                        fields.remove("worst_mono");
                    }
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
            // An explicit time query is a request for the actual intervals.
            // Keep up to three typical points inside a 1 KiB response.
            if map.contains_key("history")
                && map.contains_key("points")
                && map.contains_key("peak_channels")
            {
                map.retain(|key, _| {
                    matches!(
                        key.as_str(),
                        "ok" | "points"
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
                detail.retain(|k, _| {
                    matches!(k.as_str(), "bin_hz" | "bins" | "loss" | "gain" | "peak")
                });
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
            if map.contains_key("params") && map.contains_key("kernel_hash") {
                map.remove("symbols");
            }
            if map.contains_key("id") && map.contains_key("smooth_ms") {
                // These values may be fed back into a host. Rounding a
                // bound or default can move it outside its declared range.
                return;
            }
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
                        fields.retain(|key, _| {
                            matches!(key.as_str(), "kind" | "name" | "type" | "line")
                        });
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
            let coordinates: Vec<_> = map
                .get("columns")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .enumerate()
                .filter_map(|(i, key)| key.as_str().is_some_and(coordinate).then_some(i))
                .collect();
            for (key, val) in map.iter_mut() {
                match key.as_str() {
                    "table" => shrink_rows(val, &coordinates),
                    "slice_s_hz_dbfs" => shrink_rows(val, &[0]),
                    "groups_dbfs_settings_rate_start_s_end_s" => shrink_rows(val, &[3, 4]),
                    name if coordinate(name) && val.is_number() => (),
                    _ => shrink(val),
                }
            }
        }
        Value::Array(a) => {
            for val in a {
                shrink(val);
            }
        }
        Value::Number(n) if n.is_f64() => {
            let x = n.as_f64().unwrap();
            if x != 0.0 && x.abs() < 1e15 {
                let scale = 10.0f64.powf(5. - x.abs().log10().floor());
                if scale.is_finite() {
                    *v = json!((x * scale).round() / scale);
                }
            }
        }
        _ => {}
    }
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
    let mut out =
        json!({"ok":true,"truncated":true,"hint":"--full with --fields","rows_omitted":count});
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
            let top = keys.split(',').map(|k| k.trim().split('.').next().unwrap());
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
                    .is_some_and(|f| f.eq_ignore_ascii_case(crate::project::CONFIG)
                        || f.eq_ignore_ascii_case(crate::project::LEGACY_CONFIG)),
                "mud.toml and mud.json are reserved for project settings. Save results to a different file"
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

    // --full requests detail. Only the implicit cap can be lifted.
    fn limit(&self) -> Option<usize> {
        self.budget.or((!self.full).then_some(1024))
    }

    pub fn print(&self, action: &Action, value: Value, out: &mut impl Write) -> Result<()> {
        if self.json {
            let data = self.present(value)?;
            serde_json::to_writer(&mut *out, &data)?;
            out.write_all(b"\n")?;
            return Ok(());
        }
        let v = self.project(value)?;
        if !self.quiet {
            let budget = self.limit().unwrap_or(usize::MAX);
            let mut s = if let Some(keys) = &self.fields {
                crate::text::selected(&v, keys, budget)
            } else {
                if self.full && !matches!(action, Action::Describe { field: Some(_), .. }) {
                    let mut details = crate::text::details(&v, budget);
                    if let Some(p) = &self.save {
                        details.push_str(&format!("saved {}\n", p.display()));
                    }
                    if details.len() <= budget {
                        out.write_all(details.as_bytes())?;
                        return Ok(());
                    }
                }
                let mut summary = crate::text::format(action, &v);
                if let Some(p) = v["plot"].as_str() {
                    summary.push_str(&format!("\nplot  {p}"));
                }
                if self.full {
                    summary.insert_str(0, "Summary only · details exceed --budget\n");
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

    pub fn present(&self, v: Value) -> Result<Value> {
        let mut v = self.project(v)?;
        if let Some(p) = &self.save {
            v["saved"] = json!(p);
        }
        let Some(budget) = self.limit() else {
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
        if self.fields.is_none() {
            if self.full && size(&v) < budget {
                return Ok(v);
            }
            shrink(&mut v);
            if self.full {
                v["truncated"] = Value::Bool(true);
                v["hint"] = json!("--fields KEY or --save result.json");
            }
        }
        if size(&v) < budget {
            return Ok(v);
        }
        if let Some(offset) = v["selection"]["windows"]["offset"].as_u64()
            && let Some(rows) = v["dbfs"].as_array()
        {
            // The next page starts at the first row the caller did not
            // receive. A truncated response must never skip part of a page.
            let mut page = json!({"ok":true, "truncated":true,"hint":"--full or a smaller page",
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
            "narrow the field name or add --full"
        } else if self.fields.is_some() {
            "--full with --fields or --save result.json"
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
            "clipped_settings",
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
            "faults",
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
        return json!(d);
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
            json!({"name":"mud","version":env!("CARGO_PKG_VERSION"),"methods":["capabilities","check","inspect","symbols","graph","run"],"transport":"jsonrpc-lines","precision":"--full"}),
        ),
        "check" | "inspect" | "symbols" | "graph" => {
            let file = p["path"].as_str().map(Path::new);
            let vendor = file.map(crate::project::vendor).transpose()?;
            let c = match (file, p["source"].as_str()) {
                (Some(path), Some(source)) => compiler::compile_overlay(path, source)?,
                (Some(path), None) => compiler::compile(path)?,
                (None, Some(source)) => compiler::compile_str(source)?,
                _ => bail!("provide path or source"),
            };
            let mut v = match method {
                "check" => checked(&c),
                "symbols" => json!({"symbols":c.symbols}),
                "graph" => query::graph(&c),
                _ => {
                    if let Some(id) = p["symbol"].as_str() {
                        query::definition_from(&c, id, file, p["source"].as_str())?
                    } else {
                        query::metadata(
                            &c,
                            vendor.as_deref().unwrap_or(crate::project::DEFAULT_VENDOR),
                        )?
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
                return display.present(v);
            }
            if let Some(keys) = p["fields"].as_str() {
                v = select(&v, keys)?;
            }
            Ok(v)
        }
        "run" => {
            let mut args = vec![String::from("mud")];
            args.extend(serde_json::from_value::<Vec<String>>(p["args"].clone())?);
            let cli = Cli::try_parse_from(args)?;
            ensure!(
                !matches!(cli.action, Action::Serve | Action::Lsp | Action::Mcp { .. }),
                "cannot nest protocol processes"
            );
            cli.display.validate()?;
            cli.display.present(execute(&cli.action, &cli.display)?)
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
