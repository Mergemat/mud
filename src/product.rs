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

pub(crate) const DEFAULT_VIEW: &str = include_str!("../ui/default.html");

/// Pair the optional editor code with its declarations. No editor module
/// depends on the build host or contributes bytes to an unrelated plugin.
fn library(path: &Path) -> Option<(&'static str, &'static str)> {
    macro_rules! resources {
        ($name:literal) => {
            Some((
                include_str!(concat!("../ui/lib/", $name, ".js")),
                include_str!(concat!("../ui/lib/", $name, ".d.ts")),
            ))
        };
    }
    match path.to_str()? {
        "mud:presets" => resources!("presets"),
        "mud:compare" => resources!("compare"),
        "mud:history" => resources!("history"),
        _ => None,
    }
}

/// A script can use this declaration from tsc, a language server or a JS
/// project with checkJs. Only expose knobs that exist in this processor.
pub fn editor_types(c: &Compiled) -> String {
    let ids = if c.params.is_empty() {
        "never".into()
    } else {
        c.params
            .iter()
            .map(|p| json!(p.id).to_string())
            .collect::<Vec<_>>()
            .join(" | ")
    };
    if c.scene.is_some() {
        let signals = c
            .analysis
            .keys()
            .map(|id| json!(id).to_string())
            .collect::<Vec<_>>()
            .join(" | ");
        let signals = if signals.is_empty() {
            "never"
        } else {
            &signals
        };
        return include_str!("../ui/scene.d.ts")
            .replacen("type MUDId = string;", &format!("type MUDId = {ids};"), 1)
            .replacen(
                "type MUDSignal = string;",
                &format!("type MUDSignal = {signals};"),
                1,
            );
    }
    let mut types = include_str!("../ui/mud.d.ts").replacen(
        "type MUDId = string;",
        &format!("type MUDId = {ids};"),
        1,
    );
    for path in &c.scripts {
        if let Some((_, declarations)) = library(path) {
            types.push_str(declarations);
        }
    }
    types
}

fn editor_parts(c: &Compiled) -> Result<(String, String)> {
    let page = if let Some(scene) = &c.scene {
        // The offline browser player shares the scene, but cannot run Metal.
        // Strip native code here so it never appears in a published page.
        let mut preview = scene.clone();
        if let Some((file, audio)) = crate::project::factory(c)? {
            let mut high = vec![0f32; 2048];
            let mut low = vec![0f32; 2048];
            let mut rms = vec![0f32; 2048];
            for j in 0..2048 {
                let begin = j * audio.frames() / 2048;
                let end = (begin + 1).max((j + 1) * audio.frames() / 2048);
                let mut energy = 0.;
                for i in begin..end {
                    let (l, r) = (audio.left[i], audio.right[i]);
                    high[j] = high[j].max(l).max(r);
                    low[j] = low[j].min(l).min(r);
                    energy += f64::from(l).powi(2) + f64::from(r).powi(2);
                }
                rms[j] = (energy / (2 * (end - begin)) as f64).sqrt() as f32;
            }
            preview["clip"] = json!({"name":file,"ms":audio.frames() as f64*1000./audio.rate as f64,"high":high,"low":low,"rms":rms});
        }
        let presets = crate::project::presets(c)?;
        if !presets.is_empty() {
            preview["presets"] = json!(presets);
        }
        let mut wgsl = false;
        let object = preview.as_object_mut().unwrap();
        object.remove("cpp");
        let program = object.remove("js").unwrap_or_default();
        let canvas = if program.is_string() {
            concat!(
                include_str!("../ui/signals.js"),
                "\n",
                include_str!("../ui/canvas.js")
            )
        } else {
            ""
        };
        let program = program.as_str().unwrap_or("");
        if let Some(nodes) = preview["nodes"].as_array_mut() {
            for node in nodes.iter_mut().filter(|n| n["type"] == "Shader") {
                if node["wgsl"].is_string() {
                    wgsl = true;
                } else {
                    node["type"] = json!("Box");
                }
                node.as_object_mut().unwrap().remove("spirv");
                node.as_object_mut().unwrap().remove("source");
            }
        }
        let json = preview.to_string().replace('<', "\\u003c");
        let gpu = if wgsl {
            include_str!("../ui/wgsl.js")
        } else {
            ""
        };
        let assets = if preview["nodes"].as_array().is_some_and(|layers| {
            layers
                .iter()
                .any(|n| n["type"] == "Image" || n["type"] == "Mesh")
        }) {
            include_str!("../ui/assets.js")
        } else {
            ""
        };
        let js = include_str!("../ui/scene.js").replacen("__MUD_SCENE__", &json, 1);
        format!(
            "<!doctype html><html><head><meta charset=\"utf-8\"></head><body><script>{gpu}\n{program}\n{canvas}\n{assets}\n{js}</script></body></html>"
        )
    } else {
        match &c.view {
            Some(path) => {
                fs::read_to_string(path).with_context(|| format!("view {}", path.display()))?
            }
            None => DEFAULT_VIEW.to_string(),
        }
    };
    ensure!(
        page.len() <= 8 * 1024 * 1024 && !page.contains('\0'),
        "view must be UTF-8, under 8 MiB, with no NUL"
    );
    let model = json!({"name":c.name,"params":c.params}).to_string();
    let mut bridge = include_str!("../ui/bridge.js").replace("__MUD_SCHEMA__", &model);
    for path in &c.scripts {
        let local;
        let source = match library(path) {
            Some((source, _)) => source,
            None => {
                ensure!(
                    path.metadata()?.len() <= 8 * 1024 * 1024,
                    "script exceeds 8 MiB"
                );
                local = fs::read_to_string(path)
                    .with_context(|| format!("script {}", path.display()))?;
                &local
            }
        };
        ensure!(
            page.len() + bridge.len() + source.len() <= 8 * 1024 * 1024,
            "editor and scripts exceed 8 MiB"
        );
        ensure!(
            !source.contains('\0') && !source.to_ascii_lowercase().contains("</script"),
            "avoid NUL and literal closing script tags in {}",
            path.display()
        );
        bridge.push_str("\n;\n");
        bridge.push_str(source);
        bridge.push('\n');
    }
    Ok((page, bridge))
}

pub fn editor(c: &Compiled) -> Result<String> {
    let (mut page, bridge) = editor_parts(c)?;
    let scripts = format!("<meta charset=\"utf-8\"><script>{bridge}\n</script>");
    let lc = page.to_ascii_lowercase();
    let start = lc
        .find("<head>")
        .map(|i| i + 6)
        .or_else(|| {
            lc.find("<head ")
                .and_then(|off| lc[off..].find('>').map(|end| off + end + 1))
        })
        .unwrap_or_else(|| {
            if lc.trim_start().starts_with("<!doctype") {
                lc.find('>').map_or(0, |i| i + 1)
            } else {
                0
            }
        });
    page.insert_str(start, &scripts);
    Ok(page)
}

fn adapter(c: &Compiled, page: &str, portable: bool) -> Result<String> {
    let mut code = String::from(
        r#"#pragma once
#include <array>
#include "kernel.hpp"
namespace mud {
struct Option { const char* label; float value; };
struct Parameter {
    const char *id, *label, *unit;
    float minimum, maximum, initial, smoothMs;
    const Option* choices;
    int count;
    float step;
    bool logarithmic;
    int version;
    int index(float v) const noexcept {
        for (int i = 1; i < count; ++i)
            if (double(v) < (double(choices[i-1].value) + choices[i].value) * 0.5) return i-1;
        return count-1;
    }
};
"#,
    );
    let (role, _) = crate::project::product(c)?;
    if c.sample {
        code.push_str("#define MUD_HAS_SAMPLE 1\n");
    }
    let bank = crate::project::presets(c)?;
    writeln!(
        code,
        "struct Program {{ const char* name; std::array<float,{}> values; }};\ninline constexpr Program programs[] = {{",
        c.params.len()
    )?;
    for row in std::iter::once(None).chain(bank.iter().map(Some)) {
        let name = row.map_or("Default", |p| p.name.as_str());
        write!(code, "  {{\"{name}\", {{")?;
        for p in &c.params {
            let value = row.map_or(p.default, |preset| preset.set[&p.id]);
            write!(code, "{value:?}f,")?;
        }
        writeln!(code, "}}}},")?;
    }
    code.push_str("};\n");
    if matches!(
        role,
        crate::project::Kind::Instrument | crate::project::Kind::Generator
    ) {
        code.push_str("#define MUD_OUTPUT_ONLY 1\n");
    } else if c.independent_channels {
        code.push_str("#define MUD_SURROUND 1\n");
    }
    for (i, p) in c
        .params
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.choices.is_empty())
    {
        writeln!(code, "inline constexpr Option options{i}[] = {{")?;
        for choice in &p.choices {
            writeln!(code, "  {{\"{}\", {:?}f}},", choice.label, choice.value)?;
        }
        writeln!(code, "}};")?;
    }
    if c.sidechains > 0 {
        writeln!(code, "#define MUD_SIDECHAIN {}", c.sidechains)?;
    }
    if !c.stems.is_empty() {
        writeln!(code, "#define MUD_STEMS {}", c.stems.len())?;
        writeln!(code, "inline constexpr const char* stemNames[] = {{")?;
        for name in &c.stems {
            writeln!(code, "    \"{name}\",")?;
        }
        writeln!(code, "}};")?;
    }
    if c.midi {
        code.push_str("#define MUD_MIDI 1\n");
    }
    writeln!(
        code,
        "inline constexpr std::array<Parameter,{}> parameters = {{{{",
        c.params.len()
    )?;
    for (i, p) in c.params.iter().enumerate() {
        let options = if p.choices.is_empty() {
            "nullptr".to_string()
        } else {
            format!("options{i}")
        };
        writeln!(
            code,
            "  {{\"{}\",\"{}\",\"{}\",{:?}f,{:?}f,{:?}f,{:?}f,{options},{},{:?}f,{},{}}},",
            p.id,
            p.label.as_deref().unwrap_or(&p.id),
            p.unit,
            p.min,
            p.max,
            p.default,
            p.smooth_ms,
            p.choices.len(),
            p.mapping.step,
            p.mapping.logarithmic,
            p.mapping.version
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
    let symbol = if c.scene.is_some() {
        if let Some(program) = c.scene.as_ref().and_then(|s| s["cpp"].as_str()) {
            code.push_str(program);
        }
        writeln!(code, "#define MUD_NATIVE_VIEW 1")?;
        "editorScene"
    } else {
        "editorHTML"
    };
    if portable && page.len() > 14000 {
        // MSVC imposes a small limit on individual C++ string literals.
        writeln!(code, "inline constexpr char {symbol}[] = {{")?;
        for line in page.as_bytes().chunks(100) {
            for byte in line {
                if byte.is_ascii() {
                    write!(code, "{byte},")?;
                } else {
                    write!(code, "char({byte}),")?;
                }
            }
            code.push('\n');
        }
        code.push_str("0};\n}\n");
        return Ok(code);
    }
    writeln!(
        code,
        "inline constexpr const char *{symbol} = R\"{tag}({page}){tag}\";\n}}"
    )?;
    Ok(code)
}

pub fn emit(c: &Compiled, dir: &Path, vendor: &str) -> Result<()> {
    assemble(c, dir, vendor, false)
}

pub fn assemble(c: &Compiled, dir: &Path, vendor: &str, portable: bool) -> Result<()> {
    let html = editor(c)?;
    let native = c.scene.as_ref().map(|scene| {
        let mut scene = scene.clone();
        let object = scene.as_object_mut().unwrap();
        object.remove("js");
        if let Some(program) = object.remove("cpp") {
            object.insert(
                "programHash".into(),
                json!(
                    blake3::hash(program.as_str().unwrap().as_bytes())
                        .to_hex()
                        .to_string()
                ),
            );
        }
        for node in scene["nodes"].as_array_mut().unwrap() {
            if !portable {
                node.as_object_mut().unwrap().remove("spirv");
            }
            if portable && node["type"] == "Shader" {
                node.as_object_mut().unwrap().remove("source");
            }
            node.as_object_mut().unwrap().remove("wgsl");
        }
        scene.to_string()
    });
    let payload = native.as_deref().unwrap_or(&html);
    write_file(&dir.join("plugin.hpp"), adapter(c, payload, portable)?)?;
    let mut model = crate::query::metadata(c, vendor)?;
    model["editor_hash"] = json!(blake3::hash(payload.as_bytes()).to_hex().as_str());
    if let Some(scene) = native {
        model["scene"] = serde_json::from_str(&scene)?;
    }
    write_file(&dir.join("editor.html"), html)?;
    write_file(
        &dir.join("kernel.hpp"),
        crate::project::kernel(c)?.as_bytes(),
    )?;
    write_file(
        &dir.join("metadata.json"),
        serde_json::to_vec_pretty(&model)?,
    )?;
    Ok(())
}

pub fn build(
    c: &Compiled,
    out: &Path,
    vendor: &str,
    universal: bool,
    formats: crate::desktop::Formats,
    config: crate::toolchain::Build,
) -> Result<Value> {
    let now = Instant::now();
    fs::create_dir_all(out)?;
    let out = out.canonicalize()?;
    let gen_dir = tempfile::tempdir()?;
    emit(c, gen_dir.path(), vendor)?;
    crate::package::build(
        gen_dir.path(),
        &c.name,
        &c.code,
        &out,
        universal,
        formats,
        config,
    )?;
    let products = ["vst3", "component", "app"]
        .into_iter()
        .chain(formats.extra().map(|(ext, _)| ext))
        .map(|ext| out.join(format!("{}.{ext}", c.name)))
        .collect::<Vec<_>>();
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

// Use the same demo level in the player and standalone snapshot.
pub(crate) fn demo_loop() -> Result<Audio> {
    Audio::generate("demo", 10., 48000, 1000., 0.5, 1)
}

pub fn web(
    c: &Compiled,
    vendor: &str,
    out: &Path,
    inputs: &[PathBuf],
    bpm: Option<f64>,
    transport: Option<&Path>,
) -> Result<Value> {
    let tmp = tempfile::tempdir()?;
    emit(c, tmp.path(), vendor)?;
    fs::create_dir_all(parent_dir(out))?;
    let path = std::path::absolute(out)?;
    crate::web::build(tmp.path(), &path, inputs, bpm, transport)?;
    Ok(
        json!({"output":path,"bytes":path.metadata()?.len(),"bpm":bpm,
        "loops":inputs.len().max(1), "custom_transport":transport.is_some()}),
    )
}

#[derive(clap::Args)]
pub struct Capture {
    /// Single PNG (default out/editor.png), or a new directory with --sizes
    #[arg(long)]
    out: Option<PathBuf>,
    /// Run scripts, layout and accessibility checks without producing a PNG
    #[arg(long, conflicts_with_all = ["out","scale"])]
    no_image: bool,
    /// Check controls at up to 12 sizes in one session, e.g. 640x400,900x560. Use --out DIR for PNGs.
    #[arg(long, conflicts_with_all = ["width","height"])]
    sizes: Option<String>,
    /// Check visible Canvas 2D labels for possible overflow and overlap
    #[arg(long)]
    canvas: bool,
    /// Output pixels per CSS pixel. Use 1 for a smaller image at the same layout
    #[arg(long, default_value_t = 2, value_parser = clap::value_parser!(u32).range(1..=2))]
    scale: u32,
    #[arg(long, default_value_t = 900)]
    width: u32,
    #[arg(long, default_value_t = 560)]
    height: u32,
}

#[derive(Debug, serde::Serialize)]
pub(crate) struct UiDiagnostic {
    code: String,
    message: String,
    file: PathBuf,
    #[serde(skip_serializing_if = "Option::is_none")]
    line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    column: Option<usize>,
}

impl std::fmt::Display for UiDiagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let cwd = std::env::current_dir().unwrap_or_default();
        write!(
            f,
            "{}",
            self.file.strip_prefix(cwd).unwrap_or(&self.file).display()
        )?;
        if let Some(line) = self.line {
            write!(f, ":{line}")?;
            if let Some(column) = self.column {
                write!(f, ":{column}")?;
            }
        }
        write!(f, " [{}] {}", self.code, self.message)
    }
}
impl std::error::Error for UiDiagnostic {}

// Parse the first structured failure before limiting its message. A long JS
// stack or a later console error must not displace the actual failing line.
fn run_ui(cmd: &mut Command, input: &Path, script: Option<&Path>) -> Result<Value> {
    let script = script
        .map(|p| {
            p.canonicalize()
                .with_context(|| format!("reading test script {}", p.display()))
        })
        .transpose()?;
    if let Some(path) = &script {
        cmd.arg("--script").arg(path);
    }
    let output = cmd.output().context("starting the MUD WebKit runner")?;
    if output.status.success() {
        return serde_json::from_slice(&output.stdout).context("invalid WebKit report");
    }
    let error = output
        .stderr
        .rsplit(|b| *b == b'\n')
        .find_map(|line| {
            let mut report: Value = serde_json::from_slice(line).ok()?;
            report.get_mut("error").map(Value::take)
        })
        .context(
            "WebKit runner exited without a diagnostic. Check the Xcode command line tools.",
        )?;
    let code = error["code"].as_str().unwrap_or("UI_RUNNER");
    let on_disk = error["file"].as_str().map(Path::new);
    let test = script.as_deref().filter(|p| Some(*p) == on_disk);
    let file = test.unwrap_or(input);
    let page = cmd.get_args().next().map(Path::new);
    let located = test.is_some() || (on_disk.is_some() && on_disk == page);
    let coordinate = |key: &str| {
        error[key]
            .as_u64()
            .filter(|n| located && *n > 0)
            .map(|n| n as usize)
    };
    let mut message = error["message"]
        .as_str()
        .unwrap_or("WebKit validation failed")
        .replace("mud-editor://local/editor.html", &file.to_string_lossy());
    if let Some(page) = page.and_then(Path::to_str) {
        message = message.replace(page, &file.to_string_lossy());
    }
    if message == "Script error." && test.is_none() {
        message.push_str(if cmd.get_args().any(|arg|arg=="--player") {
            " WebKit hid the frame location. Run mud snapshot on the .mud source to check its view."
        } else {
            " WebKit hid the source location. Use console.error or console.assert in event handlers."
        });
    }
    if let (Some(width), Some(height), Some(surface)) = (
        error["width"].as_u64(),
        error["height"].as_u64(),
        error["surface"].as_str(),
    ) {
        message = format!("{surface} at {width}×{height}: {message}");
    }
    if message.len() > 512 {
        message.truncate(message.floor_char_boundary(509));
        message.push('…');
    }
    Err(UiDiagnostic {
        code: code.to_owned(),
        message,
        file: file.to_path_buf(),
        line: coordinate("line"),
        column: coordinate("column"),
    }
    .into())
}

pub fn snapshot(
    file: &Path,
    capture: &Capture,
    sets: &[String],
    script: Option<&Path>,
    replay: &Replay,
) -> Result<Value> {
    let out = (!capture.no_image && capture.sizes.is_none()).then_some(
        capture
            .out
            .as_deref()
            .unwrap_or(Path::new("out/editor.png")),
    );
    let mut images = None;
    if let Some(sizes) = &capture.sizes {
        let mut count = 0;
        for size in sizes.split(',') {
            count += 1;
            ensure!(
                count <= 12
                    && size.split_once(['x', '×']).is_some_and(|(w, h)| [w, h]
                        .iter()
                        .all(|x| x.parse::<u32>().is_ok_and(|v| (1..=4096).contains(&v)))),
                "use --sizes 640x400,900x560 (up to 12 viewports, 1..4096 CSS px each)"
            );
        }
        if let Some(path) = capture.out.as_deref() {
            ensure!(
                fs::symlink_metadata(path).is_err(),
                "--sizes --out needs a new directory"
            );
            let parent = parent_dir(path);
            fs::create_dir_all(parent)?;
            images = Some((
                path,
                tempfile::Builder::new()
                    .prefix(".mud-shots-")
                    .tempdir_in(parent)?,
            ));
        }
    }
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
    let mut bridge = None;
    let mut source = file.to_path_buf();
    let dir;
    let page = if player {
        ensure!(
            replay.input.is_none() && replay.bpm.is_none(),
            "HTML players use the embedded loop and tempo. For --input or --bpm use the .mud source."
        );
        if simulate {
            ensure!(
                replay.time.is_none_or(|t| t > 0. && t <= 30.),
                "HTML replay needs --time above 0 and at most 30 seconds"
            );
            replay.display_history()?;
        }
        source = file.canonicalize()?;
        source.clone()
    } else {
        let c = crate::compiler::compile(file)?;
        for setting in sets {
            crate::audio::assignment(&c, setting)?;
        }
        dir = tempfile::tempdir()?;
        let path = dir.path().join("editor.html");
        // Keep the original document's line and column numbers. WebKit
        // installs the same bridge as the packaged editor at document start.
        let (mut view, js) = editor_parts(&c)?;
        let bootstrap = dir.path().join("bridge.js");
        write_file(&bootstrap, js)?;
        bridge = Some(bootstrap);
        if let Some(view_path) = &c.view {
            source = view_path.clone();
        }
        if simulate {
            let (packets, time) = frames(&c, sets, replay)?;
            count = packets.as_array().unwrap().len();
            at = Some(time);
            write!(
                view,
                r#"<script id="mud-snapshot-audio" type="application/json">{packets}</script>"#
            )?;
        }
        write_file(&path, view)?;
        path
    };
    let resources = Resources::stage(sdk::VIEW)?;
    let mut cmd = Command::new(resources.file("ui/runner/run.sh"));
    cmd.env("MUD_TOOLS_DIR", sdk::toolchain_dir()?)
        .arg(&page);
    if let Some(sizes) = &capture.sizes {
        cmd.arg("--sizes").arg(sizes.replace('×', "x"));
    } else {
        cmd.arg("--width")
            .arg(capture.width.to_string())
            .arg("--height")
            .arg(capture.height.to_string());
    }
    if let Some(dest) = out {
        cmd.arg("--out")
            .arg(std::path::absolute(dest)?)
            .arg("--scale")
            .arg(capture.scale.to_string());
    }
    if let Some((_, dir)) = &images {
        cmd.arg("--shots")
            .arg(dir.path())
            .arg("--scale")
            .arg(capture.scale.to_string());
    }
    if capture.canvas {
        cmd.arg("--canvas");
    }
    if let Some(bridge) = bridge {
        cmd.arg("--bridge").arg(bridge);
    } else {
        cmd.arg("--player");
        if simulate {
            cmd.arg("--history")
                .arg(replay.display_history()?.to_string());
            if let Some(t) = replay.time {
                cmd.arg("--time").arg(t.to_string());
            }
        }
    }
    if count > 60 || (player && simulate) || images.is_some() {
        cmd.arg("--timeout").arg("45");
    }
    for s in sets {
        cmd.arg("--set").arg(s);
    }
    let mut v = run_ui(&mut cmd, &source, script)?;
    if let Some((path, dir)) = images {
        ensure!(
            fs::symlink_metadata(path).is_err(),
            "snapshot directory already exists"
        );
        fs::rename(dir.path(), path).context("publishing snapshots")?;
        v["output"] = json!(path);
        v["scale"] = json!(capture.scale);
    }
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
    /// End time in seconds. Uses the embedded loop for HTML or the demo for .mud without --input
    #[arg(long)]
    time: Option<f64>,
    /// Replay up to 6 seconds of analyzer history (default 0.2 s)
    #[arg(long)]
    history: Option<f64>,
}
impl Replay {
    fn display_history(&self) -> Result<f64> {
        let history = self.history.unwrap_or(0.2);
        ensure!(
            history > 0. && history <= 6.,
            "history must be greater than zero and at most 6 seconds"
        );
        Ok(history)
    }
}
fn frames(c: &Compiled, sets: &[String], replay: &Replay) -> Result<(Value, f64)> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let history = replay.display_history()?;
    // State depends on all preceding samples. Read only that prefix plus
    // the lookahead needed for the last latency-compensated display frame.
    let duration = replay.time.unwrap_or(history.max(1.));
    let mut dry = if let Some(file) = &replay.input {
        Audio::read_region(file, 0., Some(duration), |rate, _| (0, c.timing.at(rate)))?.0
    } else {
        demo_loop()?
    };
    let requested = crate::audio::num_frames(duration, dry.rate)?;
    ensure!(
        replay.time.is_none() || requested <= dry.frames(),
        "snapshot time lies past the audio"
    );
    let end = requested.min(dry.frames());
    dry.left.truncate(end + c.timing.at(dry.rate));
    dry.right.truncate(end + c.timing.at(dry.rate));
    let mut wet = dry.clone();
    let engine = crate::Engine::load(c)?;
    let mut k = engine.prepare(wet.rate)?;
    let fps = if dry.rate > 96000 { 60 } else { 30 };
    let updates = (history * fps as f64).ceil() as usize;
    // Round total elapsed samples, rather than accumulating drift at
    // rates that are not multiples of 30 Hz.
    let ago = |i: usize| end.saturating_sub((i * dry.rate as usize + fps / 2) / fps);
    let stops: Vec<_> = (0..updates).rev().map(ago).filter(|n| *n > 0).collect();
    let mut taps = Vec::new();
    k.render_tracking(
        &mut wet,
        Pass {
            params: crate::audio::settings(c, sets)?,
            bpm: replay.bpm,
            timing: Timing::AlignedUntil(end),
            ..Default::default()
        },
        vec![],
        &stops,
        &mut taps,
    )?;
    ensure!(
        k.faults() == 0,
        "processor recovered {} non-finite samples during snapshot",
        k.faults()
    );
    let mut packets = Vec::new();
    const N: usize = 4096;
    for (index, &stop) in stops.iter().enumerate() {
        let prev = index
            .checked_sub(1)
            .map_or_else(|| ago(updates), |i| stops[i]);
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
        packets.push(json!({"observations":taps.get(index),"peak":peak,"scope":scope,"bpm":replay.bpm,"analysis":{"rate":wet.rate,"head":0,"endFrame":stop,"data":STANDARD.encode(&data)}}));
    }
    Ok((Value::Array(packets), end as f64 / wet.rate as f64))
}

#[derive(clap::Args)]
pub struct Validation {
    /// Maximum parallel jobs for the native validator. Defaults to MUD_JOBS, then CMAKE_BUILD_PARALLEL_LEVEL, then 6
    #[arg(short = 'j', long, conflicts_with = "web", value_parser = clap::value_parser!(u32).range(1..))]
    jobs: Option<u32>,
    /// An HTML player to check instead of the native product directory
    #[arg(long, conflicts_with = "out")]
    web: Option<PathBuf>,
    /// Run a trusted player through Play, UI, spectrum and bypass in muted WebKit
    #[arg(long, requires = "web")]
    play: bool,
    /// Test the live web player at a fixed audio checkpoint, returning JSON
    #[arg(long, requires = "play")]
    script: Option<PathBuf>,
    /// Run a trusted web test with a steppable offline audio clock (implies --play)
    #[arg(
        long,
        requires = "web",
        conflicts_with = "script",
        value_name = "FILE.js"
    )]
    timeline: Option<PathBuf>,
    /// Open each packaged editor, automate a control and verify full-rate metering
    #[arg(long, conflicts_with = "web")]
    editor: bool,
    /// Run the macOS host for a specific slice of a universal build
    #[arg(long, conflicts_with="web", value_parser=["x86_64","arm64"])]
    arch: Option<String>,
    /// Save the actual packaged editors as vst3.png and au.png in a new directory
    #[arg(long, requires = "editor", value_name = "DIR")]
    capture: Option<PathBuf>,
    /// Native default 120. For a web export use the same tempo as mud web
    #[arg(long, value_parser=crate::audio::tempo_value)]
    bpm: Option<f64>,

    #[arg(long, default_value = "dist")]
    out: PathBuf,
}

/// Exercise the actual bundles in separate, process-local hosts. Inputs and
/// references are generated in Rust, including the same untrimmed latency a
/// DAW receives. No component installation or audio device is needed.
pub fn validate(
    c: &Compiled,
    settings: &Validation,
    vendor: &str,
    display: &crate::protocol::Display,
) -> Result<Value> {
    let out = &settings.out;
    let web = settings.web.as_deref();
    if web.is_none() && !cfg!(target_os = "macos") {
        ensure!(
            settings.capture.is_none() && settings.bpm.is_none() && settings.arch.is_none(),
            "Portable validation supports --editor. --arch, --capture and --bpm require macOS."
        );
        return crate::portable::validate(
            c,
            out,
            vendor,
            settings.editor,
            display.build_settings(settings.jobs)?,
        );
    }
    let bpm = settings.bpm;
    let play = settings.play || settings.timeline.is_some();
    if let Some(player) = web {
        ensure!(
            player.is_file(),
            "missing {}. Run mud web first",
            player.display()
        );
    } else {
        for ext in ["vst3", "component"] {
            let product = out.join(format!("{}.{ext}", c.name));
            ensure!(
                product.is_dir(),
                "missing {}. Run mud build first",
                product.display()
            );
        }
    }
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    emit(c, dir, vendor)?;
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
    if web.is_none()
        && matches!(
            crate::project::product(c)?.0,
            crate::project::Kind::Instrument | crate::project::Kind::Generator
        )
    {
        signal.left.fill(0.);
        signal.right.fill(0.);
    }
    let dry = dir.join("in.wav");
    let reference = dir.join("reference.wav");
    signal.write(&dry)?;
    let engine = crate::Engine::load_for_slice(c, settings.arch.as_deref())?;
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
    let offline_reference = dir.join("offline.wav");
    if web.is_none() && !c.offline_quality.is_empty() {
        let mut values = crate::audio::settings(c, &[])?;
        crate::audio::apply_offline(c, &mut values, &mut Vec::new());
        let changes = values
            .into_iter()
            .enumerate()
            .map(|(i, value)| (0, crate::audio::Change::Control(i, value)))
            .collect::<Vec<_>>();
        measure(signal.clone(), &offline_reference, &changes)?;
    }
    let sample_check = settings.editor && c.scene.is_some() && c.sample;
    let ports = web.is_none() && (c.sidechains > 0 || c.midi || c.midi_output || sample_check);
    let ports_reference = dir.join("ports.wav");
    if ports {
        let events = crate::audio::performance::phrase(signal.frames());
        let mut routed = signal.clone();
        let side: Vec<Audio> = (0..c.sidechains)
            .map(|bus| {
                let gain = 1. / (bus + 1) as f32;
                Audio {
                    rate: signal.rate,
                    left: signal.right.iter().map(|x| x * gain).collect(),
                    right: signal.left.iter().map(|x| x * gain).collect(),
                }
            })
            .collect();
        let pass = || -> Result<_> {
            Ok(Pass {
                params: crate::audio::settings(c, &[])?,
                bpm: Some(bpm.unwrap_or(120.)),
                events: if c.midi { &events } else { &[] },
                ..Default::default()
            })
        };
        if sample_check {
            let mut voice = engine.prepare(signal.rate)?;
            let file = dir.join("clip.wav");
            Audio::generate("stereo-noise", 0.2, 44100, 1000., 0.45, 382)?.write(&file)?;
            voice.set_sample(Audio::read(&file)?)?;
            let mut audio = signal.clone();
            voice.render_with_side(&mut audio, pass()?, side.clone())?;
            audio.write(&dir.join("sample-ref.wav"))?;
        }
        let mut ports = engine.prepare(signal.rate)?;
        if c.midi_output {
            ports.midi_output = Some(Vec::new());
        }
        ports.render_with_side(&mut routed, pass()?, side)?;
        if let Some(messages) = &ports.midi_output {
            write_file(&dir.join("midi.json"), serde_json::to_vec(messages)?)?;
        }
        routed.write(&ports_reference)?;
    }
    measure(signal, &reference, &[])?;
    drop(k);
    // An independent aligned pass checks Save WAV, including stereo order,
    // the source rate, the tail of the latency drain and a partial last block.
    // Its size and cost never depend on the author's recording.
    let export_input = dir.join("save-in.wav");
    let export_output = dir.join("save-out.wav");
    if play {
        let mut clip = Audio::generate("stereo-noise", 0.25, 44100, 1000., 0.25, 705)?;
        clip.left[0] = 0.625;
        clip.right[0] = -0.5;
        clip.right[12] = -0.;
        *clip.left.last_mut().unwrap() = -0.75;
        *clip.right.last_mut().unwrap() = 0.375;
        clip.write(&export_input)?;
        let mut aligned = engine.prepare(clip.rate)?;
        let mut params = crate::audio::settings(c, &[])?;
        crate::audio::apply_offline(c, &mut params, &mut Vec::new());
        aligned.render(
            &mut clip,
            Pass {
                params,
                block: 127,
                bpm,
                timing: Timing::Aligned,
                ..Default::default()
            },
        )?;
        ensure!(
            aligned.faults() == 0,
            "Save WAV reference recovered non-finite samples"
        );
        clip.write(&export_output)?;
    }
    let mut capture = None;
    if let Some(path) = &settings.capture {
        ensure!(
            settings.editor && c.scene.is_some(),
            "--capture requires a native editor"
        );
        ensure!(!path.exists(), "capture directory already exists");
        let mut preview = demo_loop()?;
        preview.left.truncate(300_000);
        preview.right.truncate(300_000);
        preview.write(&dir.join("capture.wav"))?;
        let parent = parent_dir(path);
        fs::create_dir_all(parent)?;
        capture = Some((tempfile::tempdir_in(parent)?, path));
    }
    let mut report: Value = if let Some(player) = web {
        let resources = Resources::stage(sdk::WEB_VALIDATE)?;
        let mut cmd = Command::new("node");
        cmd.arg(resources.file("web/validate.cjs"))
            .arg("--web")
            .arg(player.canonicalize()?);
        if let Some(v) = bpm {
            cmd.arg("--bpm").arg(v.to_string());
        }
        let output = command_output(
            cmd.arg("--metadata")
                .arg(dir.join("metadata.json"))
                .arg("--input")
                .arg(dry)
                .arg("--reference")
                .arg(reference),
        )?;
        serde_json::from_slice(&output.stdout).context("invalid web validation report")?
    } else {
        crate::package::validate(
            dir,
            out,
            bpm.unwrap_or(120.),
            capture.as_ref().map(|(d, _)| d.path()),
            None,
            settings.arch.as_deref(),
            display.build_settings(settings.jobs)?,
        )?
    };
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
    if let Some((temp, path)) = capture {
        for format in ["vst3", "au"] {
            let name = format!("{format}.png");
            ensure!(
                temp.path().join(&name).metadata()?.len() > 0,
                "missing {name}"
            );
            report[format]["editor"]["capture"] = json!(path.join(name));
        }
        ensure!(!path.exists(), "capture directory already exists");
        fs::rename(temp.path(), path).context("publishing native editor images")?;
    }
    if let Some(player) = web.filter(|_| play) {
        ensure!(cfg!(target_os = "macos"), "--play needs WebKit on macOS");
        let runner = Resources::stage(sdk::VIEW)?;
        let mut cmd = Command::new(runner.file("ui/runner/run.sh"));
        let player = player.canonicalize()?;
        cmd.env("MUD_TOOLS_DIR", sdk::toolchain_dir()?)
            .arg(&player)
            .arg("--play")
            .arg("--export-input")
            .arg(&export_input)
            .arg("--export-reference")
            .arg(&export_output);
        if settings.timeline.is_some() {
            cmd.arg("--timeline");
        }
        let script = settings.timeline.as_deref().or(settings.script.as_deref());
        let result = run_ui(&mut cmd, &player, script)?;
        ensure!(
            ["ok", "continuous", "bypass", "wav_import", "restore"]
                .iter()
                .all(|&k| result[k] == true)
                && result["monitor_peak"] == 0
                && result["export"]["ok"] == true,
            "browser playback check failed"
        );
        report["playback"] = result;
    }
    Ok(report)
}
