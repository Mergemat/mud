//! A portable product is a closed build tree. The destination needs JUCE
//! and a C++ compiler. No Rust compiler or MUD installation on that machine.
use crate::{audio::parent_dir, compiler::Compiled, product, sdk};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

pub fn check(c: &Compiled) -> Result<bool> {
    let scene = c
        .scene
        .as_ref()
        .context("portable targets require a native editor")?;
    let shaders = scene["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["type"] == "Shader");
    let mut vulkan = false;
    for shader in shaders {
        ensure!(
            shader["spirv"].is_string(),
            "portable builds need .wgsl shaders, see mud search --docs shader"
        );
        vulkan = true;
    }
    Ok(vulkan)
}

pub fn export(c: &Compiled, out: &Path, vendor: &str) -> Result<Value> {
    ensure!(!out.exists(), "portable output must be a new directory");
    let vulkan = check(c)?;
    fs::create_dir_all(parent_dir(out))?;
    let stage = tempfile::tempdir_in(parent_dir(out))?;
    let dir = stage.path().join("export");
    sdk::Resources::write(&dir, sdk::PORTABLE)?;
    let generated = dir.join("generated");
    product::assemble(c, &generated, vendor, true)?;
    // CMake consumes identity and bus information. Keep filesystem paths and
    // compiler internals out of artifacts intended for another machine.
    fs::write(
        generated.join("metadata.json"),
        serde_json::to_vec_pretty(&json!({
            "name":c.name,"code":c.code,"vendor":vendor,"plugin_version":crate::project::version(c)?,"kind":crate::project::product(c)?.0,"midi":c.midi,"midi_output":c.midi_output,"editor_kind":"native",
            "shader":vulkan
        }))?,
    )?;
    fs::remove_file(generated.join("editor.html"))?;
    let args =
        "cmake -S host/portable -B build -DMUD_JUCE=/path/to/JUCE -DCMAKE_BUILD_TYPE=Release"
            .to_owned();
    let build =
        "cmake --build build --config Release --target MUDProduct_VST3 MUDProduct_Standalone";
    fs::write(
        dir.join("README.md"),
        format!(
            "# {}\n\nFrom this folder, set the absolute path to your JUCE 8 source checkout and run\n\n```sh\n{args}\n{build}\n```\n\nProducts are under build/MUDProduct_artefacts/Release. For smoke tests add -DMUD_PORTABLE_TESTS=ON and build all targets. WGSL editors require a Vulkan SDK at build time and a Vulkan driver at runtime. Review JUCE and SDK licensing before distribution.\n",
            c.name
        ),
    )?;
    fs::rename(&dir, out)?;
    Ok(json!({"name":c.name,"dir":out,"configure":args,"build":build,"vulkan":vulkan}))
}

pub fn build(
    c: &Compiled,
    out: &Path,
    vendor: &str,
    cross: Option<(crate::desktop::Target, &Path)>,
    formats: crate::desktop::Formats,
    config: crate::toolchain::Build,
) -> Result<Value> {
    check(c)?;
    config.stage(format_args!(
        "Building {} with up to {} jobs in {}",
        c.name,
        config.jobs,
        out.display()
    ));
    fs::create_dir_all(out)?;
    let base = std::path::absolute(out)?;
    let folder = base.join(match cross {
        None => format!("{}-portable", c.name),
        Some((target, _)) => format!("{}-{}", c.name, target.name()),
    });
    if !folder.exists() {
        fs::create_dir(&folder)?;
        fs::write(folder.join(".mud-build-v1"), &c.code)?;
    }
    ensure!(
        !folder.is_symlink()
            && fs::read_to_string(folder.join(".mud-build-v1"))
                .ok()
                .as_deref()
                == Some(&c.code),
        "choose a fresh --out location"
    );
    let lock = fs::File::options()
        .read(true)
        .open(folder.join(".mud-build-v1"))?;
    lock.lock()?;
    let work = tempfile::tempdir_in(&folder)?;
    let stage = work.path().join("new");
    export(c, &stage, vendor)?;
    let src = folder.join("src");
    if src.exists() {
        fs::rename(&src, work.path().join("old"))?;
    }
    fs::rename(stage, &src)?;
    let build = match cross {
        Some((_, file)) => {
            let mut key = blake3::Hasher::new();
            key.update(file.as_os_str().as_encoded_bytes())
                .update(&fs::read(file)?);
            folder.join(format!("build-{}", &key.finalize().to_hex()[..12]))
        }
        None => folder.join("build"),
    };
    let tools = if cfg!(target_os = "macos") {
        Some(crate::toolchain::Tools::setup(config.progress)?)
    } else {
        None
    };
    let cmake = || match &tools {
        Some(t) => t.command(),
        None => Ok(Command::new("cmake")),
    };
    let mut cmd = cmake()?;
    config.configure(&mut cmd);
    if let Some((target, file)) = cross {
        cmd.args(["-G", "Ninja"])
            .arg("--toolchain")
            .arg(file)
            .arg(format!("-DMUD_TARGET={}", target.name()));
    }
    cmd.args(formats.configure()?)
        .arg("-S")
        .arg(src.join("host/portable"))
        .arg("-B")
        .arg(&build)
        .arg("-DCMAKE_BUILD_TYPE=Release")
        .arg("-DMUD_PORTABLE_TESTS=ON")
        .arg(format!(
            "-DMUD_JUCE={}",
            crate::toolchain::juce(config.progress)?.display()
        ));
    config.stage(format_args!("Configuring {}", c.name));
    product::command_output(&mut cmd)
        .context("install CMake and JUCE 8 or set MUD_JUCE_DIR to its source checkout")?;
    let mut compile = cmake()?;
    config.configure(&mut compile);
    compile.arg("--build").arg(&build).args([
        "--config",
        "Release",
        "--target",
        "MUDProduct_VST3",
        "MUDProduct_Standalone",
    ]);
    for (_, kind) in formats.extra() {
        compile.arg(format!("MUDProduct_{kind}"));
    }
    config.stage(format_args!("Compiling {}", c.name));
    product::command_output(&mut compile)?;
    let windows = cross.map_or(cfg!(windows), |(target, _)| {
        target == crate::desktop::Target::WindowsX64
    });
    let primary = products(c, &build, windows);
    let mut files = primary.to_vec();
    for (ext, kind) in formats.extra() {
        files.push(build.join(format!(
            "MUDProduct_artefacts/Release/{kind}/{}.{ext}",
            c.name
        )));
    }
    ensure!(
        files.iter().all(|p| p.exists()),
        "CMake did not produce all requested products"
    );
    let record = fingerprint(&src, &primary)?;
    crate::audio::write_file(&folder.join("build.json"), serde_json::to_vec(&record)?)?;
    Ok(json!({"name":c.name,"products":files}))
}

fn fingerprint(src: &Path, files: &[std::path::PathBuf; 2]) -> Result<Value> {
    use crate::toolchain::checksum;
    Ok(json!({
        "sources":crate::toolchain::tree(src)?,
        "vst3": crate::toolchain::tree(&files[0])?,
        "standalone":checksum(&files[1])?
    }))
}

pub fn validate(
    c: &Compiled,
    out: &Path,
    vendor: &str,
    editor: bool,
    config: crate::toolchain::Build,
) -> Result<Value> {
    let folder = std::path::absolute(out)?.join(format!("{}-portable", c.name));
    let guard = fs::File::open(folder.join(".mud-build-v1")).context("Run mud build first")?;
    guard.lock()?;
    let build = folder.join("build");
    let files = products(c, &build, cfg!(windows));
    let expected: Value = serde_json::from_slice(
        &fs::read(folder.join("build.json")).context("Run mud build first")?,
    )?;
    let tmp = tempfile::tempdir()?;
    let src = tmp.path().join("export");
    export(c, &src, vendor)?;
    ensure!(
        fingerprint(&src, &files)? == expected
            && crate::toolchain::tree(&folder.join("src"))? == expected["sources"],
        "Products or source changed. Run mud build again."
    );
    config.stage(format_args!(
        "Preparing validation host with up to {} jobs",
        config.jobs
    ));
    let mut cmd = Command::new("cmake");
    config.configure(&mut cmd);
    product::command_output(
        cmd.arg("--build")
            .arg(&build)
            .args(["--config", "Release", "--target", "MUDSmoke"]),
    )?;
    ensure!(
        fingerprint(&folder.join("src"), &files)? == expected,
        "Build changed during validation"
    );
    let host = build
        .join("validation")
        .join(format!("MUDSmoke{}", std::env::consts::EXE_SUFFIX));
    config.stage(format_args!("Validating {} VST3", c.name));
    let result = crate::package::request(
        Command::new(host)
            .arg(&files[0])
            .arg(&c.name)
            .arg(if editor { "--editor" } else { "--audio" }),
        &[],
        60,
    )?;
    ensure!(
        result.status.success(),
        "VST3 validation failed {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let mut report: Value =
        serde_json::from_slice(&result.stdout).context("invalid VST3 host report")?;
    ensure!(
        report["frames"] == 24064 && (!editor || report["editor_opens"] == 2),
        "Incomplete VST3 validation"
    );
    report["name"] = json!(c.name);
    report["format"] = json!("vst3");
    report["rate"] = json!(48000);
    report["latency_samples"] = json!(c.latency_samples);
    report["parameters"] = json!(c.params.len());
    report["reference"] = json!(true);
    Ok(report)
}

fn products(c: &Compiled, build: &Path, windows: bool) -> [std::path::PathBuf; 2] {
    let root = build.join("MUDProduct_artefacts/Release");
    [
        root.join(format!("VST3/{}.vst3", c.name)),
        root.join("Standalone")
            .join(format!("{}{}", c.name, if windows { ".exe" } else { "" })),
    ]
}
