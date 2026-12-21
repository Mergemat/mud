//! Create editable MUD sources and project settings.
use crate::compiler;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{fs, io::Write, path::Path};

// macOS compares bundle IDs case-insensitively. Use all 26 × 36³ distinct
// codes without relying on filename, path, working directory or a registry.
// The random choice happens only when writing the initial source.
fn fresh_code() -> Result<String> {
    let mut bits = getrandom::u64()
        .map_err(|e| anyhow::anyhow!("cannot choose a plugin code: {e}. Use --code"))?;
    let mut code = String::with_capacity(4);
    code.push((b'A' + (bits % 26) as u8) as char);
    bits /= 26;
    for _ in 0..3 {
        code.push(b"abcdefghijklmnopqrstuvwxyz0123456789"[(bits % 36) as usize] as char);
        bits /= 36;
    }
    Ok(code)
}

pub fn new_file(
    path: &Path,
    plugin_code: Option<&str>,
    transport: bool,
    library: bool,
) -> Result<Value> {
    let create = |body: &str| -> Result<()> {
        fs::create_dir_all(crate::audio::parent_dir(path))?;
        fs::File::create_new(path)?.write_all(body.as_bytes())?;
        Ok(())
    };
    if library {
        ensure!(
            path.extension().is_some_and(|ext| ext == "mudx"),
            "--library requires a .mudx path"
        );
        create(include_str!("../ui/library.mudx"))?;
        return Ok(json!({"source":path,"kind":"library"}));
    }
    if path.extension().is_some_and(|ext| ext == "mudx") {
        ensure!(
            plugin_code.is_none() && !transport,
            "--code and --transport do not apply to native views"
        );
        create(include_str!("../ui/View.mudx"))?;
        return Ok(json!({"source":path,"kind":"view","target":"native"}));
    }
    if path.extension().is_some_and(|ext| ext == "html") {
        ensure!(plugin_code.is_none(), "--code only applies to .mud files");
        if transport {
            create(include_str!("../web/Transport.html"))?;
            return Ok(json!({"source":path, "kind":"transport"}));
        }
        create(crate::product::DEFAULT_VIEW)?;
        return Ok(json!({"source":path, "kind":"view"}));
    }
    ensure!(!transport, "--transport requires a .html path");
    ensure!(
        path.extension().is_some_and(|ext| ext == "mud"),
        "use a .mud processor or a .mudx or .html view"
    );
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .context("name must be an ASCII identifier")?;
    let (id, source) = processor(name, plugin_code, false)?;
    create(&source)?;
    Ok(json!({"source":path,"name":name,"code":id}))
}

fn processor(name: &str, plugin_code: Option<&str>, view: bool) -> Result<(String, String)> {
    validate_name(name)?;
    let id = match plugin_code {
        Some(code) => code.to_owned(),
        None => fresh_code()?,
    };
    ensure!(
        id.len() == 4
            && id.starts_with(|c: char| c.is_ascii_uppercase())
            && id.bytes().all(|b| b.is_ascii_alphanumeric()),
        "use a four-character alphanumeric code starting with uppercase"
    );
    let editor = if view {
        "    view \"View.mudx\";\n"
    } else {
        ""
    };
    let source = format!(
        "plugin {name} \"{id}\" {{\n{editor}    param amount: Float = 1 in 0..1 smooth 15ms;\n    process {{\n        output = input * amount;\n    }}\n}}\n"
    );
    if !view {
        compiler::compile_str(&source)?;
    }
    Ok((id, source))
}

fn validate_name(name: &str) -> Result<()> {
    ensure!(
        name.as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
        "use an ASCII plugin name starting with a letter or underscore"
    );
    Ok(())
}

pub const DEFAULT_VENDOR: &str = "MUD";
pub const CONFIG: &str = "mud.toml";

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Config {
    #[serde(default = "default_vendor")]
    vendor: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kind: Option<Kind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    presets: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sample: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    samples: Vec<Sample>,
}

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Sample {
    root: u8,
    file: String,
}

fn default_vendor() -> String {
    DEFAULT_VENDOR.into()
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, serde::Deserialize, serde::Serialize, clap::ValueEnum,
)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Effect,
    Instrument,
    Generator,
    Analyzer,
}

pub fn product(c: &compiler::Compiled) -> Result<(Kind, Option<std::path::PathBuf>)> {
    if !c.sample
        && let Some(nodes) = c.scene.as_ref().and_then(|s| s["nodes"].as_array())
    {
        ensure!(
            !nodes.iter().any(|n| n["status"] == "sample"
                || matches!(n["action"].as_str(), Some("sampleOpen" | "sampleClear"))),
            "sample controls require sampleAt or sampleDuration in the processor"
        );
    }
    let Some(path) = c.entry.as_deref().map(|p| p.with_file_name(CONFIG)) else {
        return Ok((Kind::Effect, None));
    };
    if !exists(&path, false)? {
        return Ok((Kind::Effect, None));
    }
    let cfg = read_config(&path)?;
    ensure!(
        cfg.sample.is_none() || c.sample,
        "bundled sample requires sampleAt or sampleDuration"
    );
    ensure!(
        cfg.samples.is_empty() || c.sample_bank,
        "samples requires sampleVoice, sampleRoot or a keyed sampleAt/sampleDuration"
    );
    let role = cfg.kind.unwrap_or_default();
    ensure!(
        !matches!(role, Kind::Instrument | Kind::Generator) || !c.sidechain,
        "output-only plugins cannot have sidechain inputs"
    );
    ensure!(
        role != Kind::Generator || !c.midi,
        "use kind = \"instrument\" for a MIDI-driven generator"
    );
    let bank = cfg
        .presets
        .map(|name| -> Result<_> {
            ensure!(
                Path::new(&name).file_name().and_then(|s| s.to_str()) == Some(name.as_str())
                    && name.ends_with(".json"),
                "presets must name a JSON file beside mud.toml"
            );
            Ok(path.with_file_name(name))
        })
        .transpose()?;
    Ok((role, bank))
}

// The display name travels through JUCE, CMake, the AU "vendor: name"
// separator and fixed-size VST3 fields. It is never used to derive IDs.
fn validate_vendor(name: &str) -> Result<()> {
    ensure!(
        !name.is_empty()
            && name.len() <= 63
            && name.trim() == name
            && name.chars().any(|c| c.is_ascii_alphanumeric())
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || " ._+-&'()".contains(c)),
        "invalid vendor in mud.toml. Use 1–63 ASCII characters with letters or digits. Also allowed are internal spaces and ._+-&'()"
    );
    Ok(())
}

fn read_config(path: &Path) -> Result<Config> {
    let bytes = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let config: Config =
        toml::from_slice(&bytes).with_context(|| format!("invalid {}", path.display()))?;
    validate_vendor(&config.vendor)?;
    if let Some(value) = &config.version {
        // JUCE encodes major << 16 | minor << 8 | patch for the host.
        let version = semver::Version::parse(value)
            .context("expected version = \"major.minor.patch\" in mud.toml")?;
        ensure!(
            version.pre.is_empty()
                && version.build.is_empty()
                && version.major <= 65535
                && version.minor <= 255
                && version.patch <= 255,
            "use a numeric plugin version in mud.toml (maximum 65535.255.255)"
        );
    }
    Ok(config)
}

pub fn version(c: &compiler::Compiled) -> Result<String> {
    if let Some(path) = c.entry.as_deref().map(|p| p.with_file_name(CONFIG))
        && exists(&path, false)?
        && let Some(version) = read_config(&path)?.version
    {
        return Ok(version);
    }
    Ok("0.1.0".into())
}

pub fn vendor(entry: &Path) -> Result<String> {
    let path = entry.with_file_name(CONFIG);
    if exists(&path, false)? {
        Ok(read_config(&path)?.vendor)
    } else {
        Ok(DEFAULT_VENDOR.into())
    }
}

fn exists(path: &Path, directory: bool) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            ensure!(
                if directory {
                    meta.is_dir()
                } else {
                    meta.is_file()
                },
                "expected a regular {} at {}",
                if directory { "directory" } else { "file" },
                path.display()
            );
            Ok(true)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e).with_context(|| format!("checking {}", path.display())),
    }
}

fn default_name(dir: &Path) -> String {
    let mut name = String::new();
    let mut upper = true;
    for c in dir
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .chars()
    {
        if !c.is_ascii_alphanumeric() {
            upper = true;
            continue;
        }
        if name.is_empty() && c.is_ascii_digit() {
            name.push_str("Effect");
        }
        name.push(if upper { c.to_ascii_uppercase() } else { c });
        upper = false;
    }
    if name.is_empty() {
        "Effect".into()
    } else {
        name
    }
}

pub fn init(
    dir: &Path,
    name: Option<&str>,
    code: Option<&str>,
    vendor: Option<&str>,
    kind: Option<Kind>,
    ci: bool,
    example: Option<&str>,
) -> Result<Value> {
    ensure!(!dir.as_os_str().is_empty(), "provide a project directory");
    ensure!(dir.to_str().is_some(), "use a UTF-8 directory name");
    let present = exists(dir, true)?;
    let mut entries = vec![];
    if present {
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path.extension().is_some_and(|s| s == "mud") {
                entries.push(path);
            }
        }
    }
    let stem = match name {
        Some(name) => name.to_owned(),
        None if entries.len() == 1 => entries[0]
            .file_stem()
            .and_then(|s| s.to_str())
            .context("use an ASCII processor file name")?
            .to_owned(),
        None if entries.is_empty() => {
            if present {
                default_name(&dir.canonicalize()?)
            } else {
                default_name(dir)
            }
        }
        None => {
            anyhow::bail!("multiple .mud files. Select the entry with --name NAME (without .mud)")
        }
    };
    validate_name(&stem)?;
    let fresh = entries.is_empty();
    let file = if fresh || (entries.len() == 1 && entries[0].ends_with("Sound.mud")) {
        "Sound.mud".to_owned()
    } else {
        format!("{stem}.mud")
    };
    let source = if dir == Path::new(".") {
        std::path::PathBuf::from(&file)
    } else {
        dir.join(&file)
    };
    let (plugin, id, body) = if exists(&source, false)? {
        let c = compiler::compile(&source)?;
        ensure!(
            code.is_none_or(|id| id == c.code),
            "{} already uses code {}",
            file,
            c.code
        );
        if file == "Sound.mud"
            && let Some(requested) = name
        {
            ensure!(
                requested == "Sound" || requested == c.name,
                "existing plugin is named {}",
                c.name
            );
        }
        (c.name, c.code, None)
    } else {
        ensure!(
            entries.is_empty(),
            "select an existing .mud file with --name or add a processor with mud new"
        );
        ensure!(
            !exists(&dir.join("View.mudx"), false)?,
            "View.mudx already exists. Use mud new Sound.mud to attach your existing view explicitly."
        );
        let (id, source) = processor(&stem, code, true)?;
        (stem, id, Some(source))
    };

    let config_path = dir.join(CONFIG);
    let config = if exists(&config_path, false)? {
        let existing = read_config(&config_path)?;
        ensure!(
            kind.is_none_or(|k| k == existing.kind.unwrap_or_default()),
            "edit kind in mud.toml to change the plugin role"
        );
        ensure!(
            vendor.is_none_or(|v| v == existing.vendor),
            "{} already exists. Edit its vendor field to change the creator.",
            config_path.display()
        );
        existing
    } else {
        let vendor = vendor.unwrap_or(DEFAULT_VENDOR);
        validate_vendor(vendor)?;
        Config {
            vendor: vendor.to_owned(),
            version: None,
            kind,
            presets: None,
            sample: None,
            samples: Vec::new(),
        }
    };
    let role = config.kind.unwrap_or_default();
    let body = if let Some(example) = example {
        ensure!(
            body.is_some(),
            "--example needs a new project. Existing sources are unchanged."
        );
        ensure!(role == Kind::Effect, "Examples require an effect project");
        Some(crate::examples::source(example, &plugin, &id, true)?)
    } else if let Some(body) = body {
        let dsp = match role {
            Kind::Instrument => Some(include_str!("../ui/Instrument.inc")),
            Kind::Generator => {
                Some("    process { output = sin(tau * phasor(220Hz)) * 0.1 * amount; }")
            }
            _ => None,
        };
        Some(if let Some(dsp) = dsp {
            format!(
                "plugin {plugin} \"{id}\" {{\n    view \"View.mudx\";\n    param amount: Float = 0.7 in 0..1 smooth 15ms;\n{}\n}}\n",
                dsp.trim_end()
            )
        } else {
            body
        })
    } else {
        None
    };
    let manifest_text = toml::to_string(&config)?;
    let mut kept = vec![];
    let mut create = vec![];
    if let Some(body) = body.as_deref() {
        create.push((file.as_str(), body));
        create.push((
            "View.mudx",
            if role == Kind::Instrument {
                include_str!("../ui/Instrument.mudx")
            } else {
                include_str!("../ui/View.mudx")
            },
        ));
    } else {
        kept.push(file.as_str());
        if exists(&dir.join("View.mudx"), false)? {
            kept.push("View.mudx");
        }
    }
    for (rel, body) in [
        (CONFIG, manifest_text.as_str()),
        (".gitignore", "/out/\n/dist/\n"),
    ] {
        if exists(&dir.join(rel), false)? {
            kept.push(rel);
        } else {
            create.push((rel, body));
        }
    }
    let workflow;
    if ci {
        let path = crate::desktop::WORKFLOW;
        for parent in [".github", ".github/workflows"] {
            exists(&dir.join(parent), true)?;
        }
        if exists(&dir.join(path), false)? {
            kept.push(path);
        } else {
            workflow = crate::desktop::workflow();
            create.push((path, &workflow));
        }
    }
    for (rel, body) in &create {
        let path = dir.join(rel);
        let parent = crate::audio::parent_dir(&path);
        fs::create_dir_all(parent)?;
        let temp = tempfile::Builder::new();
        #[cfg(unix)]
        let temp = {
            let mut temp = temp;
            use std::os::unix::fs::PermissionsExt;
            temp.permissions(fs::Permissions::from_mode(0o666));
            temp
        };
        let mut tmp = temp.tempfile_in(parent)?;
        tmp.write_all(body.as_bytes())?;
        tmp.persist_noclobber(&path)
            .with_context(|| format!("creating {}", path.display()))?;
    }
    let demo = if role == Kind::Instrument {
        format!("mud render {file} --signal silence --at 0:@note60=100 --at 1:@note60=0")
    } else {
        format!("mud audition {file}")
    };
    let next = if dir == Path::new(".") {
        demo
    } else {
        format!("cd {} && {demo}", shell_path(dir))
    };
    let created: Vec<_> = create.iter().map(|(path, _)| *path).collect();
    Ok(
        json!({"directory":dir,"source":source,"name":plugin,"code":id,
        "vendor":config.vendor,"created":created,"kept":kept,"next":next}),
    )
}

// Keep the next command pasteable from the directory where init was run.
fn shell_path(dir: &Path) -> String {
    let path = dir.to_string_lossy();
    let prefix = if path.starts_with('-') { "./" } else { "" };
    if path
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || b"._-/".contains(&c))
    {
        format!("{prefix}{path}")
    } else {
        format!("'{prefix}{}'", path.replace('\'', "'\\''"))
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preset {
    pub name: String,
    pub set: std::collections::BTreeMap<String, f32>,
}

pub fn presets(c: &compiler::Compiled) -> Result<Vec<Preset>> {
    let Some(path) = product(c)?.1 else {
        return Ok(vec![]);
    };
    ensure!(
        fs::metadata(&path)?.len() <= 1024 * 1024,
        "preset bank must be 1 MiB or smaller"
    );
    let mut bank: Vec<Preset> =
        serde_json::from_slice(&fs::read(&path)?).with_context(|| path.display().to_string())?;
    ensure!(
        (1..=256).contains(&bank.len()),
        "expected 1..256 factory presets"
    );
    let mut names = std::collections::HashSet::from(["default".to_owned()]);
    for p in &mut bank {
        ensure!(
            !p.name.trim().is_empty()
                && p.name.len() <= 64
                && p.name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || " -_()".contains(c))
                && names.insert(p.name.to_lowercase()),
            "invalid or duplicate preset name {}",
            p.name
        );
        ensure!(!p.set.is_empty(), "{} has no settings", p.name);
        let values = crate::audio::settings(
            c,
            &p.set
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>(),
        )
        .with_context(|| format!("preset {}", p.name))?;
        p.set = c
            .params
            .iter()
            .zip(values)
            .map(|(param, value)| (param.id.clone(), value))
            .collect();
    }
    Ok(bank)
}

pub fn factory(c: &compiler::Compiled) -> Result<Option<(String, crate::audio::Audio)>> {
    if !c.sample {
        return Ok(None);
    }
    let Some(path) = c.entry.as_deref().map(|p| p.with_file_name(CONFIG)) else {
        return Ok(None);
    };
    if !exists(&path, false)? {
        return Ok(None);
    }
    let Some(name) = read_config(&path)?.sample else {
        return Ok(None);
    };
    let file = sample_path(&path, &name)?;
    let audio = crate::audio::Audio::read_bundled(&file, 524288)?;
    Ok(Some((name, audio)))
}

fn sample_path(path: &Path, name: &str) -> Result<std::path::PathBuf> {
    ensure!(
        Path::new(name).file_name().and_then(|s| s.to_str()) == Some(name)
            && name.ends_with(".wav"),
        "sample must name a WAV beside mud.toml"
    );
    let file = path.with_file_name(name);
    ensure!(exists(&file, false)?, "missing sample {}", file.display());
    Ok(file)
}

pub fn sample_paths(c: &compiler::Compiled) -> Result<Vec<(u8, std::path::PathBuf)>> {
    if !c.sample_bank {
        return Ok(vec![]);
    }
    let path = c
        .entry
        .as_deref()
        .context("sample bank requires mud.toml")?
        .with_file_name(CONFIG);
    let mut samples = read_config(&path)?.samples;
    ensure!(
        !samples.is_empty() && samples.len() <= 128,
        "set samples in mud.toml with 1 to 128 WAV files and distinct root keys"
    );
    samples.sort_by_key(|s| s.root);
    ensure!(
        samples.iter().all(|s| s.root < 128) && samples.windows(2).all(|s| s[0].root != s[1].root),
        "sample root keys must be unique MIDI notes from 0 to 127"
    );
    samples
        .into_iter()
        .map(|s| Ok((s.root, sample_path(&path, &s.file)?)))
        .collect()
}

pub fn sample_bank(c: &compiler::Compiled) -> Result<Vec<(u8, crate::audio::Audio)>> {
    let mut total = 0;
    sample_paths(c)?
        .into_iter()
        .map(|(key, path)| {
            let limit = 524288.min(2097152 - total);
            let audio = crate::audio::Audio::read_bundled(&path, limit)?;
            total += audio.frames();
            Ok((key, audio))
        })
        .collect()
}

fn emit_pcm(data: &mut String, name: &str, audio: &crate::audio::Audio) -> Result<()> {
    use std::fmt::Write;
    for (key, ch) in [("Left", &audio.left), ("Right", &audio.right)] {
        if key == "Right" && audio.left == audio.right {
            writeln!(
                data,
                "inline constexpr const float* {name}Right={name}Left;"
            )?;
            continue;
        }
        writeln!(data, "inline constexpr float {name}{key}[]={{")?;
        for block in ch.chunks(32) {
            for sample in block {
                write!(data, "{sample:e}f,")?;
            }
            data.push('\n');
        }
        data.push_str("};\n");
    }
    Ok(())
}

// One immutable PCM bank shared by native, CLI and WASM kernels. Resolve
// nearest roots at compile time, choosing the lower root at a midpoint.
pub fn kernel(c: &compiler::Compiled) -> Result<std::borrow::Cow<'_, str>> {
    use std::fmt::Write;
    let clip = factory(c)?;
    let bank = sample_bank(c)?;
    if clip.is_none() && bank.is_empty() {
        return Ok((&c.header).into());
    }
    let mut data = String::from("#pragma once\nnamespace mud {\n");
    if let Some((_, audio)) = clip {
        writeln!(
            data,
            "#define MUD_FACTORY_SAMPLE 1\ninline constexpr int factoryRate={},factoryFrames={};",
            audio.rate,
            audio.frames()
        )?;
        emit_pcm(&mut data, "factory", &audio)?;
    }
    if !bank.is_empty() {
        data.push_str("#define MUD_FACTORY_BANK 1\nstruct SampleZone { const float* data[2]; int frames,rate,root; float duration() const noexcept { return float(frames * 1000. / rate); } };\n");
        for (root, audio) in &bank {
            emit_pcm(&mut data, &format!("zone{root}"), audio)?;
        }
        data.push_str("inline constexpr SampleZone zones[] = {\n");
        for (root, audio) in &bank {
            writeln!(
                data,
                "{{{{zone{root}Left,zone{root}Right}},{},{},{root}}},",
                audio.frames(),
                audio.rate
            )?;
        }
        data.push_str("};\ninline constexpr unsigned char zoneForKey[128] = {");
        for k in 0u8..128 {
            let (index, _) = bank
                .iter()
                .enumerate()
                .min_by_key(|(_, (root, _))| k.abs_diff(*root))
                .unwrap();
            write!(data, "{index},")?;
        }
        data.push_str("};\n");
    }
    data.push_str("}\n");
    data.push_str(&c.header);
    Ok(data.into())
}
