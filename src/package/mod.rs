//! macOS build, signing and validation. Only complete signed sets leave staging.
mod cache;
mod validate;
use crate::{
    product::command_output,
    sdk::Resources,
    toolchain::{Tools, checksum, lock, sha},
};
use anyhow::{Context, Result, bail, ensure};
pub use cache::launch;
use regex::Regex;
use serde_json::{Value, json};
use std::{
    env,
    fs::{self, File},
    path::{Path, PathBuf},
    process::{Command, Output},
    thread,
    time::{Duration, Instant},
};
pub use validate::validate;

struct Log {
    file: File,
    path: PathBuf,
    config: crate::toolchain::Build,
}
impl Log {
    fn new(path: PathBuf, config: crate::toolchain::Build) -> Result<Self> {
        config.stage(format_args!("Build log  {}", path.display()));
        Ok(Self {
            file: File::create(&path)?,
            path,
            config,
        })
    }
    fn run(&self, cmd: &mut Command) -> Result<()> {
        self.config.configure(cmd);
        let status = cmd
            .stdout(self.file.try_clone()?)
            .stderr(self.file.try_clone()?)
            .status()?;
        if !status.success() {
            let bytes = fs::read(&self.path)?;
            bail!(
                "{}\nNative build failed. See {}",
                String::from_utf8_lossy(&bytes[bytes.len().saturating_sub(1600)..]),
                self.path.display()
            );
        }
        Ok(())
    }
    fn configure(&self, t: &Tools, src: &Path, build: &Path, options: &[String]) -> Result<()> {
        self.run(
            t.command()?
                .arg("-S")
                .arg(src)
                .arg("-B")
                .arg(build)
                .args([
                    "-G",
                    "Ninja",
                    "-DCMAKE_BUILD_TYPE=Release",
                    "-DCMAKE_OSX_DEPLOYMENT_TARGET=12.0",
                ])
                .arg(format!("-DCMAKE_MAKE_PROGRAM={}", t.ninja.display()))
                .args(options),
        )
    }
}
fn receipt(dir: &Path, meta: &Value) -> Result<Value> {
    let mut r = json!({"version":1,"compiler":env!("MUD_BUILD_VERSION"),"plugin_version":meta["plugin_version"],"vendor":meta["vendor"],"kernel_hash":meta["kernel_hash"],"editor_hash":meta["editor_hash"]});
    for name in ["kernel", "plugin"] {
        let path = dir.join(format!("{name}.hpp"));
        if path.is_file() {
            r[format!("{name}_sha256")] = json!(checksum(&path)?);
        }
    }
    Ok(r)
}
const RECEIPT: &str = "Contents/Resources/MUD.json";
fn export_lock(t: &Tools, out: &Path, name: &str) -> Result<File> {
    let key = sha(out
        .canonicalize()?
        .join(name)
        .to_string_lossy()
        .to_lowercase()
        .as_bytes());
    fs::create_dir_all(t.root.join("native"))?;
    lock(&t.root.join(format!("native/export-{key}.lock")))
}
fn plist(bundle: &Path) -> Result<Value> {
    let output = command_output(
        Command::new("/usr/bin/plutil")
            .args(["-convert", "json", "-o", "-"])
            .arg(bundle.join("Contents/Info.plist")),
    )?;
    Ok(serde_json::from_slice(&output.stdout)?)
}
fn verify_vendor(
    bundle: &Path,
    name: &str,
    vendor: &str,
    code: &str,
    version: &str,
) -> Result<Value> {
    let info = plist(bundle)?;
    ensure!(
        info["CFBundleIdentifier"] == format!("audio.mud.fx.{code}")
            && info["CFBundleExecutable"] == name
            && info["CFBundleShortVersionString"] == version,
        "Wrong product identity in {}",
        bundle.display()
    );
    match bundle.extension().and_then(|x| x.to_str()) {
        Some("component") => ensure!(
            info["AudioComponents"]
                .as_array()
                .is_some_and(|a| a.len() == 1)
                && info["AudioComponents"][0]["name"] == format!("{vendor}: {name}"),
            "Unexpected AU vendor or name"
        ),
        Some("vst3") => {
            let module = fs::read_to_string(bundle.join("Contents/Resources/moduleinfo.json"))?;
            for (field, expected) in [("Vendor", vendor), ("CID", code), ("Version", version)] {
                let pattern = Regex::new(&format!(r#""{field}"\s*:\s*"([^"]*)""#))?;
                let mut values = pattern.captures_iter(&module).peekable();
                let suffix = format!("MudA{code}")
                    .bytes()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>();
                ensure!(
                    values.peek().is_some()
                        && values.all(|v| if field == "CID" {
                            v[1].len() == 32
                                && v[1].bytes().all(|b| b.is_ascii_hexdigit())
                                && v[1].to_lowercase().ends_with(&suffix)
                        } else {
                            &v[1] == expected
                        }),
                    "Unexpected VST3 {field}"
                );
            }
        }
        _ => {}
    }
    Ok(info)
}
fn sign_and_publish(
    build: &Path,
    gen_dir: &Path,
    meta: &Value,
    out: &Path,
    log: &Log,
    universal: bool,
    formats: crate::desktop::Formats,
) -> Result<()> {
    let name = meta["name"].as_str().context("Missing product name")?;
    let code = meta["code"].as_str().context("Missing product code")?;
    let vendor = meta["vendor"].as_str().context("Missing vendor")?;
    let identity = receipt(&build.join("generated"), meta)?;
    ensure!(
        receipt(gen_dir, meta)? == identity,
        "Generated headers changed during build"
    );
    let stage = tempfile::Builder::new()
        .prefix(".mud-build-")
        .tempdir_in(out)?;
    let mut names = vec![];
    for (ext, kind) in [("component", "AU"), ("vst3", "VST3"), ("app", "Standalone")]
        .into_iter()
        .chain(formats.extra())
    {
        let filename = format!("{name}.{ext}");
        let dest = out.join(&filename);
        ensure!(
            !dest.is_symlink()
                && (!dest.try_exists()?
                    || plist(&dest).is_ok_and(
                        |data| data["CFBundleIdentifier"] == format!("audio.mud.fx.{code}")
                    )),
            "Refusing to replace unrelated path {}",
            dest.display()
        );
        let source = build
            .join("MUDProduct_artefacts/Release")
            .join(kind)
            .join(&filename);
        let bundle = stage.path().join(&filename);
        log.run(Command::new("ditto").arg(source).arg(&bundle))?;
        verify_vendor(
            &bundle,
            name,
            vendor,
            code,
            meta["plugin_version"]
                .as_str()
                .context("Missing plugin version")?,
        )?;
        if universal {
            let output = command_output(
                Command::new("lipo")
                    .arg("-archs")
                    .arg(bundle.join("Contents/MacOS").join(name)),
            )?;
            let slices = std::str::from_utf8(&output.stdout)?;
            ensure!(
                ["arm64", "x86_64"]
                    .iter()
                    .all(|arch| slices.split_whitespace().any(|s| s == *arch)),
                "Expected a universal Mac binary for {filename}, got {slices}"
            );
        }
        let record = bundle.join(RECEIPT);
        fs::create_dir_all(record.parent().unwrap())?;
        fs::write(record, serde_json::to_vec(&identity)?)?;
        log.run(
            Command::new("codesign")
                .args(["--force", "--sign", "-", "--timestamp=none"])
                .arg(&bundle),
        )?;
        log.run(
            Command::new("codesign")
                .args(["--verify", "--strict"])
                .arg(&bundle),
        )?;
        names.push(filename);
    }
    let mut undo = vec![];
    let result = (|| -> Result<()> {
        for name in names {
            let dest = out.join(&name);
            if dest.try_exists()? {
                let old = stage.path().join(format!("previous-{name}"));
                fs::rename(&dest, &old)?;
                undo.push((old, dest.clone()));
            }
            let source = stage.path().join(name);
            fs::rename(&source, &dest)?;
            undo.push((dest, source));
        }
        Ok(())
    })();
    if result.is_err() {
        for (from, to) in undo.into_iter().rev() {
            if fs::rename(from, to).is_err() {
                bail!(
                    "Could not restore prior products. Backups at {}",
                    stage.keep().display()
                )
            }
        }
    }
    result
}
// Use temporary files for the probe streams so a large scene or report cannot
// block either process on an unread pipe. Kill a hung validator on timeout.
pub(crate) fn request(cmd: &mut Command, bytes: &[u8], timeout: u64) -> Result<Output> {
    let input = tempfile::NamedTempFile::new()?;
    fs::write(input.path(), bytes)?;
    let out = tempfile::NamedTempFile::new()?;
    let err = tempfile::NamedTempFile::new()?;
    let mut child = cmd
        .stdin(input.reopen()?)
        .stdout(out.reopen()?)
        .stderr(err.reopen()?)
        .spawn()?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Output {
                status,
                stdout: fs::read(out.path())?,
                stderr: fs::read(err.path())?,
            });
        }
        if start.elapsed() > Duration::from_secs(timeout) {
            let _ = child.kill();
            let _ = child.wait();
            bail!("{} timed out", cmd.get_program().to_string_lossy());
        }
        thread::sleep(Duration::from_millis(5));
    }
}
fn shaders(src: &Path, build: &Path, log: &Log, meta: &Value) -> Result<bool> {
    let mut seen = std::collections::HashSet::new();
    for node in meta["scene"]["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|n| n["type"] == "Shader")
    {
        let source = node["source"].as_str().context("Missing Metal shader")?;
        if !seen.insert(source) {
            continue;
        }
        let checker = build.join(format!(
            "shader-check-{}",
            &sha(&[
                fs::read(src.join("CheckShader.mm"))?,
                fs::read(src.join("NativeShader.hpp"))?
            ]
            .concat())[..16]
        ));
        if !checker.is_file() {
            log.run(
                Command::new("clang++")
                    .args([
                        "-std=c++17",
                        "-fno-objc-arc",
                        "-O2",
                        "-framework",
                        "Foundation",
                        "-framework",
                        "Metal",
                    ])
                    .arg(src.join("CheckShader.mm"))
                    .arg("-o")
                    .arg(&checker),
            )?;
        }
        let result = request(&mut Command::new(checker), source.as_bytes(), 30)?;
        ensure!(
            result.status.success(),
            "Metal shader {}: {}",
            seen.len(),
            String::from_utf8_lossy(&result.stderr)
                .chars()
                .take(620)
                .collect::<String>()
        );
    }
    Ok(!seen.is_empty())
}
pub fn build(
    gen_dir: &Path,
    name: &str,
    code: &str,
    out: &Path,
    universal: bool,
    formats: crate::desktop::Formats,
    config: crate::toolchain::Build,
) -> Result<()> {
    config.stage(format_args!(
        "Building {name} with up to {} jobs in {}",
        config.jobs,
        out.display()
    ));
    let t = Tools::setup(config.progress)?;
    let resources = Resources::native(name, code)?;
    let host = resources.file("host").canonicalize()?;
    let meta: Value = serde_json::from_slice(&fs::read(gen_dir.join("metadata.json"))?)?;
    let vendor = meta["vendor"].as_str().context("Missing vendor")?;
    let base = t
        .root
        .join("native")
        .join(&sha(host.parent().unwrap().as_os_str().as_encoded_bytes())[..16])
        .join(format!("{name}-{code}"));
    fs::create_dir_all(&base)?;
    let _guard = lock(&base.join("build.lock"))?;
    let log = Log::new(base.join("build.log"), config)?;
    let shader = shaders(&host, &base, &log, &meta)?;
    let (juce_config, objects) = cache::prepare(&t, &log)?;
    let mut options = vec![
        format!("-DJUCE_DIR={}", juce_config.display()),
        format!("-DMUD_SHARED={}", objects.display()),
        format!("-DMUD_CLI={}", env::current_exe()?.display()),
        format!(
            "-DMUD_NATIVE_VIEW={}",
            u8::from(meta["editor_kind"] == "native")
        ),
        format!("-DMUD_SHADER={}", u8::from(shader)),
        format!("-DMUD_MIDI_OUT={}", u8::from(meta["midi_output"] == true)),
        format!("-DMUD_MIDI={}", u8::from(meta["midi"] == true)),
        format!("-DMUD_KIND={}", meta["kind"].as_str().unwrap_or("effect")),
        format!("-DMUD_NAME={name}"),
        format!("-DMUD_CODE={code}"),
        format!("-DMUD_VENDOR:STRING={vendor}"),
        format!(
            "-DMUD_PLUGIN_VERSION:STRING={}",
            meta["plugin_version"]
                .as_str()
                .context("Missing plugin version")?
        ),
    ];
    options.extend(formats.configure()?);
    if universal {
        options.push("-DCMAKE_OSX_ARCHITECTURES=arm64;x86_64".into());
    }
    let stamp = sha(format!("{options:?}{}", checksum(&host.join("CMakeLists.txt"))?).as_bytes());
    let build = base.join(&stamp[..20]);
    let generated = build.join("generated");
    fs::create_dir_all(&generated)?;
    for header in ["kernel.hpp", "plugin.hpp"] {
        let bytes = fs::read(gen_dir.join(header))?;
        let dest = generated.join(header);
        if fs::read(&dest).as_ref().ok() != Some(&bytes) {
            crate::audio::write_file(&dest, bytes)?;
        }
    }
    if !build.join("build.ninja").is_file() {
        config.stage(format_args!("Configuring {name}"));
        log.configure(&t, &host, &build, &options)?;
    }
    config.stage(format_args!("Compiling {name}"));
    log.run(
        t.command()?
            .arg("--build")
            .arg(&build)
            .args(["--target", "MUDProduct_All"]),
    )?;
    config.stage(format_args!("Signing and publishing {name}"));
    let _publish = export_lock(&t, out, name)?;
    sign_and_publish(&build, gen_dir, &meta, out, &log, universal, formats)
}
