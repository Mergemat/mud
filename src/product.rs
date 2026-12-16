//! Product assembly. Everything below this layer is independent of JUCE.
use crate::{
    audio::{Audio, parent_dir, write_file},
    compiler::Compiled,
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    env,
    ffi::OsStr,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    time::Instant,
};

pub fn root() -> PathBuf {
    if let Some(d) = env::var_os("WAVE_ROOT") {
        return d.into();
    }
    if let Ok(bin) = env::current_exe() {
        for base in bin.ancestors().skip(1).take(4) {
            if base.join("ui/bridge.js").is_file() && base.join("host").is_dir() {
                return base.to_owned();
            }
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

pub fn command_output(cmd: &mut Command) -> Result<Output> {
    let out = cmd
        .output()
        .with_context(|| format!("running {}", cmd.get_program().to_string_lossy()))?;
    if !out.status.success() {
        let msg = if !out.stderr.is_empty() {
            &out.stderr
        } else {
            &out.stdout
        };
        let bytes = &msg[msg.len().saturating_sub(900)..];
        bail!(
            "{} ({}): {}",
            cmd.get_program().to_string_lossy(),
            out.status,
            String::from_utf8_lossy(bytes).trim()
        );
    }
    Ok(out)
}

pub fn editor(c: &Compiled) -> Result<String> {
    let dir = root().join("ui");
    let path = c.view.clone().unwrap_or_else(|| dir.join("default.html"));
    let mut page = fs::read_to_string(&path).with_context(|| format!("view {}", path.display()))?;
    ensure!(
        page.len() <= 8 * 1024 * 1024 && !page.contains('\0'),
        "view must be UTF-8, under 8 MiB, with no NUL"
    );
    let model = json!({"name":c.name,"params":c.params}).to_string();
    let bridge = include_str!("../ui/bridge.js").replace("__WAVE_SCHEMA__", &model);
    let kit = fs::read_to_string(dir.join("kit.js"))
        .context("WaveKit is missing. Set WAVE_ROOT to your Wave installation")?;
    let scripts =
        format!("<meta charset=\"utf-8\"><script>{bridge}\n</script><script>{kit}\n</script>");
    let lc = page.to_ascii_lowercase();
    if let Some(i) = lc.find("<head>").map(|i| i + 6).or_else(|| {
        lc.find("<head ")
            .and_then(|off| lc[off..].find('>').map(|end| off + end + 1))
    }) {
        page.insert_str(i, &scripts);
    } else {
        let start = if lc.trim_start().starts_with("<!doctype") {
            lc.find('>').map_or(0, |i| i + 1)
        } else {
            0
        };
        page.insert_str(start, &scripts);
    }
    Ok(page)
}

fn adapter(c: &Compiled, page: &str) -> Result<String> {
    let mut code = format!(
        "#pragma once\n#include <array>\n#include \"kernel.hpp\"\nnamespace wave {{\nstruct Parameter {{ const char *id, *unit; float minimum, maximum, initial, smoothMs; }};\ninline constexpr std::array<Parameter,{}> parameters = {{{{\n",
        c.params.len()
    );
    for p in &c.params {
        writeln!(
            code,
            "  {{\"{}\",\"{}\",{:?}f,{:?}f,{:?}f,{:?}f}},",
            p.id, p.unit, p.min, p.max, p.default, p.smooth_ms
        )?;
    }
    writeln!(
        code,
        "}}}};\ninline constexpr double tailSeconds = {:?};",
        c.tail_seconds
    )?;
    // Escape the terminator even for HTML containing literal strings of C++.
    let tag = format!(
        "w{}",
        &blake3::hash(page.as_bytes()).to_hex().as_str()[..14]
    );
    ensure!(
        !page.contains(&format!("){tag}\"")),
        "view contains generated literal terminator"
    );
    writeln!(
        code,
        "inline constexpr const char *editorHTML = R\"{tag}({page}){tag}\";\n}}"
    )?;
    Ok(code)
}

pub fn emit(c: &Compiled, dir: &Path) -> Result<()> {
    let html = editor(c)?;
    write_file(&dir.join("plugin.hpp"), adapter(c, &html)?)?;
    write_file(&dir.join("editor.html"), html)?;
    write_file(&dir.join("kernel.hpp"), &c.header)?;
    write_file(&dir.join("metadata.json"), serde_json::to_vec_pretty(c)?)?;
    Ok(())
}

pub fn build(c: &Compiled, out: &Path) -> Result<Value> {
    let now = Instant::now();
    fs::create_dir_all(out)?;
    let out = out.canonicalize()?;
    let gen_dir = tempfile::tempdir()?;
    emit(c, gen_dir.path())?;
    command_output(
        Command::new(root().join("scripts/build-plugin.sh"))
            .arg(gen_dir.path())
            .arg(&c.name)
            .arg(&c.code)
            .arg(&out),
    )?;
    let products = ["vst3", "component", "app"].map(|ext| out.join(format!("{}.{ext}", c.name)));
    for p in &products {
        ensure!(
            p.join("Contents/MacOS").join(&c.name).is_file(),
            "missing product {}",
            p.display()
        );
    }
    Ok(
        json!({"products":products,"seconds":now.elapsed().as_secs_f64(),"name":c.name,"code":c.code}),
    )
}

pub fn web(c: &Compiled, out: &Path, input: Option<&Path>) -> Result<Value> {
    let tmp = tempfile::tempdir()?;
    emit(c, tmp.path())?;
    let wav = tmp.path().join("loop.wav");
    let audio = match input {
        Some(p) => Audio::read(p)?,
        None => Audio::generate("demo", 10., 48000, 1000., 0.45, 1)?,
    };
    ensure!(audio.rate == 48000, "web audition loop must be 48 kHz");
    audio.write(&wav)?;
    fs::create_dir_all(parent_dir(out))?;
    let path = std::path::absolute(out)?;
    command_output(
        Command::new(root().join("web/build.sh"))
            .arg(tmp.path())
            .arg(&wav)
            .arg(&path),
    )?;
    Ok(json!({"output":path,"bytes":path.metadata()?.len()}))
}

pub fn snapshot(
    c: &Compiled,
    out: &Path,
    width: u32,
    height: u32,
    sets: &[String],
    script: Option<&Path>,
) -> Result<Value> {
    ensure!(
        out.extension() == Some(OsStr::new("png")),
        "snapshot requires --out FILE.png"
    );
    fs::create_dir_all(parent_dir(out))?;
    let dir = tempfile::tempdir()?;
    let page = dir.path().join("editor.html");
    write_file(&page, editor(c)?)?;
    let mut cmd = Command::new(root().join("ui/runner/run.sh"));
    cmd.arg(page)
        .arg("--out")
        .arg(std::path::absolute(out)?)
        .arg("--width")
        .arg(width.to_string())
        .arg("--height")
        .arg(height.to_string());
    for s in sets {
        crate::audio::assignment(c, s)?;
        cmd.arg("--set").arg(s);
    }
    if let Some(p) = script {
        cmd.arg("--script").arg(p.canonicalize()?);
    }
    let answer = command_output(&mut cmd)?;
    serde_json::from_slice(&answer.stdout).context("invalid UI runner response")
}
