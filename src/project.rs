//! Create editable MUD sources and project-local authoring instructions.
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
            create(include_str!("../examples/Transport.html"))?;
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
pub const LEGACY_CONFIG: &str = "mud.json";

fn config_name(dir: &Path) -> Result<&'static str> {
    if !exists(&dir.join(CONFIG), false)? && exists(&dir.join(LEGACY_CONFIG), false)? {
        Ok(LEGACY_CONFIG)
    } else {
        Ok(CONFIG)
    }
}

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Config {
    vendor: String,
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
    let config: Config = if path.ends_with(LEGACY_CONFIG) {
        serde_json::from_slice(&bytes).with_context(|| format!("invalid {}", path.display()))?
    } else {
        toml::from_slice(&bytes).with_context(|| format!("invalid {}", path.display()))?
    };
    validate_vendor(&config.vendor)?;
    Ok(config)
}

pub fn vendor(entry: &Path) -> Result<String> {
    let path = entry.with_file_name(config_name(crate::audio::parent_dir(entry))?);
    if exists(&path, false)? {
        Ok(read_config(&path)?.vendor)
    } else {
        Ok(DEFAULT_VENDOR.into())
    }
}

const SKILL_PATH: &str = ".agents/skills/mud/SKILL.md";
const SKILL: &str = include_str!("../guide/SKILL.md");

/// Check each generated path before writing anything. A linked skill directory
/// could otherwise turn a local initialization into a change to a shared skill.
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

    let manifest = config_name(dir)?;
    let config_path = dir.join(manifest);
    let config = if exists(&config_path, false)? {
        let existing = read_config(&config_path)?;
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
        }
    };
    let manifest_text = toml::to_string(&config)?;
    let agents = format!(
        "# {plugin}\n\nEdit `{file}`. Keep the plugin code and parameter IDs stable for session recall.\n\n\
         For DSP, editor, measurement or packaging work, follow the [MUD skill]({SKILL_PATH}). \
         Use `mud guide TERM` for one topic and `mud describe COMMAND FIELD` for result paths.\n\n\
         After a sound change, run `mud test {file}` and `mud audition {file}`. Listen to the resulting `clip.wav`.\n"
    );
    let mut kept = vec![];
    let mut create = vec![];
    if let Some(body) = body.as_deref() {
        create.push((file.as_str(), body));
        create.push(("View.mudx", include_str!("../ui/View.mudx")));
    } else {
        kept.push(file.as_str());
        if exists(&dir.join("View.mudx"), false)? {
            kept.push("View.mudx");
        }
    }
    for parent in [".agents", ".agents/skills", ".agents/skills/mud"] {
        exists(&dir.join(parent), true)?;
    }
    for (rel, body) in [
        (manifest, manifest_text.as_str()),
        ("AGENTS.md", agents.as_str()),
        (SKILL_PATH, SKILL),
        (".gitignore", "/out/\n/dist/\n"),
    ] {
        if exists(&dir.join(rel), false)? {
            kept.push(rel);
        } else {
            create.push((rel, body));
        }
    }
    for (rel, body) in &create {
        let path = dir.join(rel);
        let parent = crate::audio::parent_dir(&path);
        fs::create_dir_all(parent)?;
        let mut temp = tempfile::Builder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            temp.permissions(fs::Permissions::from_mode(0o666));
        }
        let mut tmp = temp.tempfile_in(parent)?;
        tmp.write_all(body.as_bytes())?;
        tmp.persist_noclobber(&path)
            .with_context(|| format!("creating {}", path.display()))?;
    }
    let next = if dir == Path::new(".") {
        format!("mud audition {file}")
    } else {
        format!("cd {} && mud audition {file}", shell_path(dir))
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
