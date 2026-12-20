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
    let checked = compiler::compile_overlays(
        path,
        &std::collections::HashMap::from([(file.clone(), new.clone())]),
    )?;
    let affected = affected(&checked, name, false)?;
    if apply {
        ensure!(
            old == fs::read_to_string(&file)?,
            "source changed. Retry with a fresh inspection"
        );
        write_file(&file, new)?;
    }
    Ok(
        json!({"applied":apply,"file":file,"symbol":name,"before":prior,"after":expr,"affected":affected["dependents"]}),
    )
}
