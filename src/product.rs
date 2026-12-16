//! Product assembly. Everything below this layer is independent of JUCE.
use crate::{
    audio::{Audio, Pass, Timing, parent_dir, write_file},
    compiler::Compiled,
    sdk::{self, Resources},
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    ffi::OsStr,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    time::Instant,
};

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
    let mut page = match &c.view {
        Some(path) => {
            fs::read_to_string(path).with_context(|| format!("view {}", path.display()))?
        }
        None => include_str!("../ui/default.html").to_string(),
    };
    ensure!(
        page.len() <= 8 * 1024 * 1024 && !page.contains('\0'),
        "view must be UTF-8, under 8 MiB, with no NUL"
    );
    let model = json!({"name":c.name,"params":c.params}).to_string();
    let bridge = include_str!("../ui/bridge.js").replace("__WAVE_SCHEMA__", &model);
    let scripts = format!("<meta charset=\"utf-8\"><script>{bridge}\n</script>");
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
        "#pragma once\n#include <array>\n#include \"kernel.hpp\"\nnamespace wave {{\nstruct Parameter {{ const char *id, *label, *unit; float minimum, maximum, initial, smoothMs; }};\ninline constexpr std::array<Parameter,{}> parameters = {{{{\n",
        c.params.len()
    );
    for p in &c.params {
        writeln!(
            code,
            "  {{\"{}\",\"{}\",\"{}\",{:?}f,{:?}f,{:?}f,{:?}f}},",
            p.id,
            p.label.as_deref().unwrap_or(&p.id),
            p.unit,
            p.min,
            p.max,
            p.default,
            p.smooth_ms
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
    let mut model = crate::query::metadata(c)?;
    model["editor_hash"] = json!(blake3::hash(html.as_bytes()).to_hex().as_str());
    write_file(&dir.join("editor.html"), html)?;
    write_file(&dir.join("kernel.hpp"), &c.header)?;
    write_file(
        &dir.join("metadata.json"),
        serde_json::to_vec_pretty(&model)?,
    )?;
    Ok(())
}

pub fn build(c: &Compiled, out: &Path) -> Result<Value> {
    let now = Instant::now();
    let tools = sdk::toolchain()?;
    ensure!(
        tools.join("JUCE/CMakeLists.txt").is_file()
            && tools.join("py/bin/cmake").exists()
            && tools.join("py/bin/ninja").exists(),
        "Native build dependencies are missing. Run wave setup, then repeat the build."
    );
    fs::create_dir_all(out)?;
    let out = out.canonicalize()?;
    let gen_dir = tempfile::tempdir()?;
    emit(c, gen_dir.path())?;
    let resources = Resources::native(&c.name, &c.code)?;
    command_output(
        Command::new(resources.file("scripts/build-plugin.sh"))
            .env("WAVE_TOOLS_DIR", tools)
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

pub fn web(c: &Compiled, out: &Path, input: Option<&Path>, bpm: Option<f64>) -> Result<Value> {
    let tmp = tempfile::tempdir()?;
    emit(c, tmp.path())?;
    if let Some(tempo) = bpm {
        let model = tmp.path().join("metadata.json");
        let mut schema: Value = serde_json::from_slice(&fs::read(&model)?)?;
        schema["bpm"] = json!(tempo);
        write_file(&model, serde_json::to_vec(&schema)?)?;
    }
    let wav = tmp.path().join("loop.wav");
    let audio = match input {
        Some(p) => Audio::read(p)?,
        None => Audio::generate("demo", 10., 48000, 1000., 0.45, 1)?,
    };
    audio.write(&wav)?;
    fs::create_dir_all(parent_dir(out))?;
    let path = std::path::absolute(out)?;
    let resources = Resources::stage(sdk::WEB)?;
    command_output(
        Command::new(resources.file("web/build.sh"))
            .arg(tmp.path())
            .arg(&wav)
            .arg(&path),
    )?;
    Ok(json!({"output":path,"bytes":path.metadata()?.len(),"bpm":bpm}))
}

#[derive(clap::Args)]
pub struct Capture {
    #[arg(long, default_value = "out/editor.png")]
    out: PathBuf,
    /// Run scripts, layout and accessibility checks without producing a PNG
    #[arg(long, conflicts_with_all = ["out","scale"])]
    no_image: bool,
    /// Output pixels per CSS pixel. Use 1 for a smaller image at the same layout
    #[arg(long, default_value_t = 2, value_parser = clap::value_parser!(u32).range(1..=2))]
    scale: u32,
    #[arg(long, default_value_t = 900)]
    width: u32,
    #[arg(long, default_value_t = 560)]
    height: u32,
}
pub fn snapshot(
    file: &Path,
    capture: &Capture,
    sets: &[String],
    script: Option<&Path>,
    replay: &Replay,
) -> Result<Value> {
    let out = (!capture.no_image).then_some(capture.out.as_path());
    if let Some(dest) = out {
        crate::protect(file, dest)?;
        ensure!(
            dest.extension() == Some(OsStr::new("png")),
            "snapshot requires --out FILE.png"
        );
        if let Some(path) = &replay.input {
            crate::protect(path, dest)?;
        }
        if let Some(path) = script {
            crate::protect(path, dest)?;
        }
        fs::create_dir_all(parent_dir(dest))?;
    }
    let player = file
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm"));
    let simulate = replay.bpm.is_some()
        || replay.input.is_some()
        || replay.time.is_some()
        || replay.history.is_some();
    let mut at = None;
    let mut count = 0;
    let dir;
    let page = if player {
        ensure!(
            !simulate,
            "Use the .wave source for --time, --input, --history or --bpm. HTML previews use the embedded loop."
        );
        file.canonicalize()?
    } else {
        let c = crate::compiler::compile(file)?;
        for setting in sets {
            crate::audio::assignment(&c, setting)?;
        }
        dir = tempfile::tempdir()?;
        let path = dir.path().join("editor.html");
        let mut view = editor(&c)?;
        if simulate {
            let (packets, time) = frames(&c, sets, replay)?;
            count = packets.as_array().unwrap().len();
            at = Some(time);
            write!(
                view,
                r#"<script id="wave-snapshot-audio" type="application/json">{packets}</script>"#
            )?;
        }
        write_file(&path, view)?;
        path
    };
    let resources = Resources::stage(sdk::VIEW)?;
    let mut cmd = Command::new(resources.file("ui/runner/run.sh"));
    cmd.env("WAVE_TOOLS_DIR", sdk::toolchain()?.canonicalize()?)
        .arg(page)
        .arg("--width")
        .arg(capture.width.to_string())
        .arg("--height")
        .arg(capture.height.to_string());
    if let Some(dest) = out {
        cmd.arg("--out")
            .arg(std::path::absolute(dest)?)
            .arg("--scale")
            .arg(capture.scale.to_string());
    }
    if player {
        cmd.arg("--player");
    }
    if count > 60 {
        cmd.arg("--timeout").arg("45");
    }
    for s in sets {
        cmd.arg("--set").arg(s);
    }
    if let Some(p) = script {
        cmd.arg("--script").arg(p.canonicalize()?);
    }
    let answer = command_output(&mut cmd)?;
    let mut v: Value =
        serde_json::from_slice(&answer.stdout).context("invalid UI runner response")?;
    if let Some(time) = at {
        v["audio_time_s"] = json!(time);
        v["audio_updates"] = json!(count);
    }
    Ok(v)
}

#[derive(clap::Args)]
pub struct Replay {
    /// Simulate host tempo in quarter notes per minute. Unset uses the processor fallback
    #[arg(long,value_parser=crate::audio::tempo_value)]
    bpm: Option<f64>,
    /// Run the processor and send real analyzer frames from a WAV
    #[arg(long)]
    pub input: Option<std::path::PathBuf>,
    /// End time of the display in seconds. Without --input uses the demo
    #[arg(long)]
    time: Option<f64>,
    /// Replay up to 6 seconds of analyzer history (default 0.2 s)
    #[arg(long)]
    history: Option<f64>,
}
fn frames(c: &Compiled, sets: &[String], replay: &Replay) -> Result<(Value, f64)> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let history = replay.history.unwrap_or(0.2);
    ensure!(
        history > 0. && history <= 6.,
        "history must be greater than zero and at most 6 seconds"
    );
    let mut dry = if let Some(file) = &replay.input {
        Audio::read(file)?
    } else {
        Audio::generate("demo", 10., 48000, 1000., 0.5, 1)?
    };
    let end = if let Some(t) = replay.time {
        crate::audio::num_frames(t, dry.rate)?
    } else {
        dry.frames()
            .min((f64::from(dry.rate) * history.max(1.)).round() as usize)
    };
    ensure!(end <= dry.frames(), "snapshot time lies past the audio");
    let mut wet = dry.clone();
    for ch in [&mut dry.left, &mut dry.right, &mut wet.left, &mut wet.right] {
        ch.truncate(end);
    }
    let engine = crate::Engine::load(c)?;
    let mut k = engine.prepare(wet.rate)?;
    k.render(
        &mut wet,
        Pass {
            params: crate::audio::settings(c, sets)?,
            bpm: replay.bpm,
            timing: Timing::Aligned,
            ..Default::default()
        },
    )?;
    ensure!(
        k.faults() == 0,
        "processor recovered {} non-finite samples during snapshot",
        k.faults()
    );
    let mut packets = Vec::new();
    const N: usize = 4096;
    let fps = if wet.rate > 96000 { 60 } else { 30 };
    let updates = (history * fps as f64).ceil() as usize;
    // Round total elapsed samples, rather than accumulating drift at
    // rates that are not multiples of 30 Hz.
    let ago = |i: usize| end.saturating_sub((i * wet.rate as usize + fps / 2) / fps);
    for i in (0..updates).rev() {
        let stop = ago(i);
        if stop == 0 {
            continue;
        }
        let prev = ago(i + 1);
        let start = stop.saturating_sub(N);
        let mut data = Vec::with_capacity(16 * N);
        let mut peak = [0f32; 2];
        for (channel, signal) in [&dry.left[..], &dry.right[..], &wet.left[..], &wet.right[..]]
            .iter()
            .enumerate()
        {
            data.resize(data.len() + (N - (stop - start)) * 4, 0);
            for x in &signal[start..stop] {
                data.extend_from_slice(&x.to_le_bytes());
            }
            if channel > 1 {
                peak[channel - 2] = signal[prev..stop].iter().fold(0f32, |p, x| p.max(x.abs()));
            }
        }
        let stride = (wet.rate as f64 / 24000.).round().max(1.) as usize;
        let scope = (0..256)
            .rev()
            .map(|j| {
                stop.checked_sub(j * stride + 1)
                    .map_or(0., |n| (wet.left[n] + wet.right[n]) * 0.5)
            })
            .collect::<Vec<_>>();
        packets.push(json!({"peak":peak,"scope":scope,"bpm":replay.bpm,"analysis":{"rate":wet.rate,"head":0,"endFrame":stop,"data":STANDARD.encode(&data)}}));
    }
    Ok((Value::Array(packets), end as f64 / wet.rate as f64))
}

#[derive(clap::Args)]
pub struct Validation {
    /// An HTML player to check instead of the native product directory
    #[arg(long, conflicts_with = "out")]
    web: Option<PathBuf>,
    /// Run a trusted player through Play, UI, spectrum and bypass in muted WebKit
    #[arg(long, requires = "web")]
    play: bool,
    /// Test the live web player at a fixed audio checkpoint, returning JSON
    #[arg(long, requires = "play")]
    script: Option<PathBuf>,
    /// Open each packaged editor, automate a control and verify full-rate metering
    #[arg(long, conflicts_with = "web")]
    editor: bool,
    /// Native default 120. For a web export use the same tempo as wave web
    #[arg(long, value_parser=crate::audio::tempo_value)]
    bpm: Option<f64>,

    #[arg(long, default_value = "dist")]
    out: PathBuf,
}

/// Exercise the actual bundles in separate, process-local hosts. Inputs and
/// references are generated in Rust, including the same untrimmed latency a
/// DAW receives. No component installation or audio device is needed.
pub fn validate(c: &Compiled, settings: &Validation) -> Result<Value> {
    let out = &settings.out;
    let web = settings.web.as_deref();
    let bpm = settings.bpm;
    let play = settings.play;
    if let Some(player) = web {
        ensure!(
            player.is_file(),
            "missing {}. Run wave web first",
            player.display()
        );
    } else {
        ensure!(
            cfg!(target_os = "macos"),
            "packaged validation currently requires macOS"
        );
        for ext in ["vst3", "component"] {
            let product = out.join(format!("{}.{ext}", c.name));
            ensure!(
                product.is_dir(),
                "missing {}. Run wave build first",
                product.display()
            );
        }
    }
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    emit(c, dir)?;
    let mut signal = Audio::generate("demo", 0.5, 48000, 1000., 0.4, 1)?;
    let noise = Audio::generate("noise", 0.5, 48000, 1000., 0.02, 723)?;
    for (ch, data) in [&mut signal.left, &mut signal.right]
        .into_iter()
        .enumerate()
    {
        for (i, sample) in data.iter_mut().enumerate() {
            *sample += noise.left[if ch == 0 { i } else { noise.frames() - 1 - i }];
        }
        data[0] += 0.22;
    }
    let dry = dir.join("in.wav");
    let reference = dir.join("reference.wav");
    signal.write(&dry)?;
    let engine = crate::Engine::load(c)?;
    let mut k = engine.prepare(signal.rate)?;
    let mut measure =
        |mut audio: Audio, path: &Path, events: &[crate::audio::Event]| -> Result<()> {
            k.render(
                &mut audio,
                Pass {
                    params: crate::audio::settings(c, &[])?,
                    bpm: if web.is_some() {
                        bpm
                    } else {
                        Some(bpm.unwrap_or(120.))
                    },
                    events,
                    ..Default::default()
                },
            )?;
            ensure!(
                k.faults() == 0,
                "reference processor recovered {} non-finite values",
                k.faults()
            );
            audio.write(path)
        };
    let editor_reference = dir.join("editor.wav");
    if settings.editor {
        use crate::audio::Change::Control;
        let mut events = vec![];
        if let Some(p) = c.params.first() {
            let high = f64::from(p.default) < (f64::from(p.min) + f64::from(p.max)) * 0.5;
            let (first, last) = if high { (p.max, p.min) } else { (p.min, p.max) };
            events.extend([(8192, Control(0, first)), (16384, Control(0, last))]);
        }
        measure(signal.clone(), &editor_reference, &events)?;
    }
    measure(signal, &reference, &[])?;
    let resources = Resources::stage(if web.is_some() {
        sdk::WEB_VALIDATE
    } else {
        sdk::VALIDATE
    })?;
    let mut adapter = if let Some(player) = web {
        let mut cmd = Command::new("node");
        cmd.arg(resources.file("web/validate.cjs"))
            .arg("--web")
            .arg(player.canonicalize()?);
        cmd
    } else {
        let mut cmd = Command::new("python3");
        cmd.arg("-B")
            .arg(resources.file("host/check.py"))
            .env("WAVE_TOOLS_DIR", sdk::toolchain()?)
            .arg("--out")
            .arg(out.canonicalize()?);
        cmd
    };
    if let Some(v) = bpm {
        adapter.arg("--bpm").arg(v.to_string());
    }
    if settings.editor {
        adapter.arg("--editor-reference").arg(editor_reference);
    }
    let output = command_output(
        adapter
            .arg("--metadata")
            .arg(dir.join("metadata.json"))
            .arg("--input")
            .arg(dry)
            .arg("--reference")
            .arg(reference),
    )?;
    let mut report: Value =
        serde_json::from_slice(&output.stdout).context("invalid product validation report")?;
    ensure!(
        report["ok"] == true && report["reference"] == true,
        "product comparison failed"
    );
    if settings.editor {
        ensure!(
            ["vst3", "au"]
                .iter()
                .all(|&fmt| report[fmt]["editor"]["ok"] == true),
            "native editor was not verified"
        );
    }
    if let Some(player) = web.filter(|_| play) {
        ensure!(cfg!(target_os = "macos"), "--play needs WebKit on macOS");
        let runner = Resources::stage(sdk::VIEW)?;
        let mut cmd = Command::new(runner.file("ui/runner/run.sh"));
        cmd.env("WAVE_TOOLS_DIR", sdk::toolchain()?.canonicalize()?)
            .arg(player.canonicalize()?)
            .arg("--play");
        if let Some(path) = &settings.script {
            cmd.arg("--script").arg(
                path.canonicalize()
                    .with_context(|| format!("reading test script {}", path.display()))?,
            );
        }
        let output = command_output(&mut cmd)?;
        let result: Value =
            serde_json::from_slice(&output.stdout).context("invalid playback report")?;
        ensure!(
            ["ok", "continuous", "bypass", "wav_import", "restore"]
                .iter()
                .all(|&k| result[k] == true)
                && result["monitor_peak"] == 0,
            "browser playback check failed"
        );
        report["playback"] = result;
    }
    Ok(report)
}
