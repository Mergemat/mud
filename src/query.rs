use crate::{
    audio::write_file,
    compiler::{self, Compiled},
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs,
    path::Path,
};

pub fn inspect(
    c: &Compiled,
    vendor: &str,
    rate: u32,
    block: usize,
    sets: &[String],
    offline: bool,
) -> Result<Value> {
    crate::audio::check_rate(rate)?;
    crate::audio::check_block(block)?;
    let mut params = crate::audio::settings(c, sets)?;
    if offline {
        crate::audio::apply_offline(c, &mut params, &mut Vec::new());
    }
    let mut data = metadata(c, vendor)?;
    data["workload"] = workload(c, rate, block, &params);
    data["workload"]["offline"] = json!(offline);
    Ok(data)
}

/// Count the work scheduled for one steady path. Keep nominal metadata and
/// actual callback measurements separate from these clock conversions.
pub fn workload(c: &Compiled, rate: u32, block: usize, params: &[f32]) -> Value {
    let value = |id: &Option<String>, default| {
        id.as_ref().map_or(default, |id| {
            params[c.params.iter().position(|p| p.id == *id).unwrap()] as usize
        })
    };
    let factor = value(&c.oversample_param, c.oversample);
    let internal_rate = rate as usize * factor;
    let expansion = c.timing.expansion(rate);
    let stages = c
        .spectral_stages
        .iter()
        .map(|s| {
            let n = value(&s.fft_param, s.fft_size) * expansion * factor;
            let overlap = value(&s.overlap_param, s.overlap);
            let hop = n / overlap;
            let hops = internal_rate as f64 / hop as f64;
            let bins = n / 2 + 1;
            // Mirror TransformBank::configure for the active path. The
            // detector has its own reaction clock and no inverse transform.
            let spread = s.spread && hop >= 8;
            let (slots, spacing) = if !spread {
                (1, 0)
            } else if s.output != "bellGain" && n >= 2048 {
                let slots = 32 * (n / 8192).max(1);
                (slots, n / 16 / slots)
            } else {
                let slices = if n == 64 || hop == 8 {
                    4
                } else if n >= 8192 {
                    16
                } else {
                    8
                };
                let stages = if s.output == "bellGain" {
                    slices - 1
                } else {
                    slices + 1
                };
                (stages, (n / 16).min(hop / 2) / slices)
            };
            json!({
                "name": s.name, "output": s.output, "fft_size": n, "overlap": overlap,
                "hop_samples": hop, "hop_ms": 1000. / hops, "hops_per_second": hops,
                "bins": bins, "bins_per_second_per_channel": bins as f64 * hops,
                "resolution_hz": internal_rate as f64 / n as f64,
                "linked_mask": s.linked_mask, "spread": spread,
                "work_slots": slots, "slot_spacing_samples": spacing
            })
        })
        .collect::<Vec<_>>();
    json!({
        "rate":rate, "block":block, "deadline_us":block as f64 * 1e6 / rate as f64,
        "latency_samples":c.timing.at(rate), "oversample":factor, "internal_rate":internal_rate,
        "internal_frames":block * factor, "stages":stages
    })
}

pub fn metadata(c: &Compiled, vendor: &str) -> Result<Value> {
    let mut data = serde_json::to_value(c)?;
    let bank = crate::project::presets(c)?;
    if !bank.is_empty() {
        data["presets"] = json!(bank);
    }
    data["kind"] = json!(crate::project::product(c)?.0);
    data["vendor"] = json!(vendor);
    data["plugin_version"] = json!(crate::project::version(c)?);
    data["editor_kind"] = json!(if c.scene.is_some() { "native" } else { "html" });
    data["param_count"] = json!(c.params.len());
    data["symbol_count"] = json!(c.symbols.as_array().unwrap().len());
    data["kernel_hash"] = json!(
        blake3::hash(crate::project::kernel(c)?.as_bytes())
            .to_hex()
            .as_str()
    );
    Ok(data)
}
pub fn graph(c: &Compiled) -> Value {
    let entries = c
        .symbols
        .as_array()
        .unwrap()
        .iter()
        .map(|s| (s["name"].as_str().unwrap(), s["deps"].clone()))
        .collect::<BTreeMap<_, _>>();
    json!({"name":c.name,"dependencies":entries})
}
fn symbol<'a>(c: &'a Compiled, name: &str) -> Result<&'a Value> {
    c.symbols
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == name)
        .with_context(|| format!("unknown symbol {name}. Use symbols for available definitions"))
}
pub fn affected(c: &Compiled, name: &str, only_direct: bool) -> Result<Value> {
    let defs = c.symbols.as_array().unwrap();
    if !matches!(name, "channel" | "samplerate" | "bpm" | "beat" | "hasTempo")
        && !(matches!(name, "input" | "other")
            && (c.fft_size == 0
                || c.spectral_stages
                    .first()
                    .is_some_and(|s| s.name != "spectral")))
        && !(c.fft_size != 0
            && matches!(
                name,
                "bin"
                    | "frequency"
                    | "resolution"
                    | "hop"
                    | "magnitude"
                    | "real"
                    | "imag"
                    | "otherMagnitude"
                    | "otherReal"
                    | "otherImag"
                    | "binMag"
                    | "binReal"
                    | "binImag"
                    | "otherBinMag"
                    | "otherBinReal"
                    | "otherBinImag"
            ))
    {
        symbol(c, name)?;
    }
    let mut reverse = BTreeMap::<&str, Vec<&str>>::new();
    for item in defs {
        for dep in item["deps"].as_array().unwrap() {
            reverse
                .entry(dep.as_str().unwrap())
                .or_default()
                .push(item["name"].as_str().unwrap());
        }
    }
    let mut queue = VecDeque::from([name]);
    let mut seen = BTreeSet::new();
    while let Some(next) = queue.pop_front() {
        for &v in reverse.get(next).into_iter().flatten() {
            if v != name && seen.insert(v) && !only_direct {
                queue.push_back(v);
            }
        }
    }
    Ok(json!({"symbol":name,"direct":only_direct,"dependents":seen}))
}

pub fn definition(c: &Compiled, name: &str) -> Result<Value> {
    definition_from(c, name, None, None)
}

pub fn definition_from(
    c: &Compiled,
    name: &str,
    root: Option<&Path>,
    overlay: Option<&str>,
) -> Result<Value> {
    let mut info = symbol(c, name)?.clone();
    let file = info["file"].as_str().context("missing file")?;
    let on_disk;
    let src = if let Some(text) = overlay.filter(|_| {
        file == "<memory>"
            || root
                .and_then(|r| r.canonicalize().or_else(|_| std::path::absolute(r)).ok())
                .as_deref()
                == Some(Path::new(file))
    }) {
        text
    } else {
        on_disk = fs::read_to_string(file)?;
        &on_disk
    };
    let line = info["line"].as_u64().unwrap() as usize;
    if let (Some(a), Some(b)) = (info["expr_start"].as_u64(), info["expr_end"].as_u64()) {
        info["expression"] = json!(src.get(a as usize..b as usize));
    }
    info["source"] = json!(src.lines().nth(line - 1).unwrap_or("").trim());
    Ok(info)
}

/// Replace a single expression by source span. Re-check the root with a virtual
/// overlay first. A rejected edit never reaches the file system.
pub fn edit(
    path: &Path,
    name: &str,
    expr: &str,
    apply: bool,
    expect: Option<&str>,
) -> Result<Value> {
    Ok(replacement(path, name, expr, apply, expect)?.0)
}
pub fn replacement(
    path: &Path,
    name: &str,
    expr: &str,
    apply: bool,
    expect: Option<&str>,
) -> Result<(Value, Compiled, Compiled)> {
    ensure!(
        !expr.contains([';', '{', '}', '\n', '\r']) && !expr.contains("//") && expr.len() <= 4096,
        "provide one expression with no semicolon or comment"
    );
    let c = compiler::compile(path)?;
    let sym = symbol(&c, name)?;
    let kind = sym["kind"].as_str().unwrap_or("");
    ensure!(
        matches!(kind, "let" | "observe" | "output"),
        "edit supports let, observe and output definitions"
    );
    let file = Path::new(sym["file"].as_str().context("missing file")?).canonicalize()?;
    let old = fs::read_to_string(&file)?;
    let begin = sym["expr_start"]
        .as_u64()
        .context("missing start of expression")? as usize;
    let end = sym["expr_end"]
        .as_u64()
        .context("missing end of expression")? as usize;
    let rhs = old.get(begin..end).context("outdated source location")?;
    ensure!(
        !rhs.contains("//"),
        "an edit would remove an embedded comment"
    );
    if let Some(expected) = expect {
        ensure!(
            expected == rhs.trim(),
            "edit precondition failed: expression has changed"
        );
    }
    let prior = rhs.trim();
    let mut new = old.clone();
    new.replace_range(begin..end, expr);
    let mut checked = compiler::compile_overlays(
        path,
        &std::collections::HashMap::from([(file.clone(), new.clone())]),
    )?;
    checked.entry = c.entry.clone();
    let affected = affected(&checked, name, false)?;
    if apply {
        ensure!(
            old == fs::read_to_string(&file)?,
            "source changed. Retry with a fresh inspection"
        );
        write_file(&file, new)?;
    }
    Ok((
        json!({"applied":apply,"file":file,"symbol":name,"before":prior,"after":expr,"affected":affected["dependents"]}),
        c,
        checked,
    ))
}

#[derive(clap::Args)]
pub struct Explain {
    pub file: std::path::PathBuf,
    /// Focus on a stage or binding. Use stage.name to disambiguate locals.
    #[arg(long)]
    pub symbol: Option<String>,
    #[arg(long, default_value_t = 48000)]
    pub rate: u32,
    #[arg(long, default_value_t = 128)]
    pub block: usize,
    /// Choose a live parameter value, e.g. quality=High
    #[arg(long)]
    pub set: Vec<String>,
    /// Inspect the host bounce settings
    #[arg(long)]
    pub offline: bool,
}

pub fn explain(args: &Explain) -> Result<Value> {
    crate::audio::check_rate(args.rate)?;
    crate::audio::check_block(args.block)?;
    let (c, mut scopes) = compiler::explain(&args.file)?;
    let mut params = crate::audio::settings(&c, &args.set)?;
    if args.offline {
        crate::audio::apply_offline(&c, &mut params, &mut Vec::new());
    }
    let mut work = workload(&c, args.rate, args.block, &params);
    work["offline"] = json!(args.offline);
    if let Some(symbol) = &args.symbol {
        scopes.retain_mut(|scope| {
            if scope["scope"] == *symbol {
                return true;
            }
            let name = scope["scope"].as_str().unwrap().to_owned();
            let rows = scope["bindings"].as_array_mut().unwrap();
            rows.retain(|b| {
                let binding = b["name"].as_str().unwrap();
                symbol == binding || *symbol == format!("{name}.{binding}")
            });
            !rows.is_empty()
        });
        ensure!(
            !scopes.is_empty(),
            "Unknown or inactive binding '{symbol}'. Omit --symbol for all active scopes."
        );
    }
    let mut notes = vec![];
    if scopes.iter().any(|s| s["calls"].as_u64().unwrap() > 1) {
        notes.push("Repeated stage calls have separate FFTs and histories. Reuse a let when consumers need the same signal.");
    }
    if !c.spectral_stages.is_empty() {
        notes.push("Controls are sampled at each hop. A shared mask still transforms both channels. Bin rates are per channel per call.");
    }
    if c.oversample_param.is_some() || !c.offline_quality.is_empty() {
        notes.push(
            "This is one steady setting. Compare --offline and benchmark changes with --automate.",
        );
    }
    Ok(
        json!({"name":c.name,"workload":work,"scopes":scopes,"notes":notes,
        "rates":{"block":"once per kernel block","control":"at block start and while controls ramp","frame":"once per internal frame","channel":"per channel per internal frame","hop":"per spectral hop","bin":"per bin per hop","stereo_stage":"one stereo transform stream per call site","call_site":"depends on the caller"},
        "measurement":"Static schedule. Use mud bench for measured callback time and deadline misses."}),
    )
}
