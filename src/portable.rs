//! A portable product is a closed build tree. The destination needs JUCE
//! and a C++ compiler. No Rust compiler or MUD installation on that machine.
use crate::{audio::parent_dir, compiler::Compiled, product, sdk};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

pub fn export(c: &Compiled, out: &Path, vendor: &str) -> Result<Value> {
    ensure!(!out.exists(), "portable output must be a new directory");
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
            "portable builds need .wgsl shaders, see mud guide shader"
        );
        vulkan = true;
    }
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
            "name":c.name,"code":c.code,"vendor":vendor,"kind":crate::project::product(c)?.0,"midi":c.midi,"editor_kind":"native",
            "shader":vulkan
        }))?,
    )?;
    fs::remove_file(generated.join("editor.html"))?;
    let mut args =
        "cmake -S host/portable -B build -DMUD_JUCE=/path/to/JUCE -DCMAKE_BUILD_TYPE=Release"
            .to_owned();
    if vulkan {
        args.push_str(" -DMUD_VULKAN=ON");
    }
    let build =
        "cmake --build build --config Release --target MUDProduct_VST3 MUDProduct_Standalone";
    fs::write(
        dir.join("README.md"),
        format!(
            "# {}\n\nFrom this folder, set the absolute path to your JUCE 8 source checkout and run\n\n```sh\n{args}\n{build}\n```\n\nProducts are under build/MUDProduct_artefacts/Release. For smoke tests add -DMUD_PORTABLE_TESTS=ON and build all targets. Shader rendering uses Vulkan on supported platforms. Check the build log for fallback warnings. Review JUCE and SDK licensing before distribution.\n",
            c.name
        ),
    )?;
    fs::rename(&dir, out)?;
    Ok(json!({"name":c.name,"dir":out,"configure":args,"build":build,"vulkan":vulkan}))
}

pub fn build(c: &Compiled, out: &Path, vendor: &str) -> Result<Value> {
    fs::create_dir_all(out)?;
    let base = out.canonicalize()?;
    let folder = base.join(format!("{}-portable", c.name));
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
    let project = export(c, &stage, vendor)?;
    let src = folder.join("src");
    if src.exists() {
        fs::rename(&src, work.path().join("old"))?;
    }
    fs::rename(stage, &src)?;
    let build = folder.join("build");
    let mut cmd = Command::new("cmake");
    cmd.arg("-S")
        .arg(src.join("host/portable"))
        .arg("-B")
        .arg(&build)
        .arg("-DCMAKE_BUILD_TYPE=Release")
        .arg(if project["vulkan"] == true {
            "-DMUD_VULKAN=ON"
        } else {
            "-DMUD_VULKAN=OFF"
        });
    if let Some(root) = std::env::var_os("MUD_JUCE") {
        cmd.arg(format!(
            "-DMUD_JUCE={}",
            Path::new(&root).canonicalize()?.display()
        ));
    }
    product::command_output(&mut cmd)
        .context("install CMake and JUCE 8 or set MUD_JUCE to its source checkout")?;
    product::command_output(Command::new("cmake").arg("--build").arg(&build).args([
        "--config",
        "Release",
        "--target",
        "MUDProduct_VST3",
        "MUDProduct_Standalone",
    ]))?;
    let root = build.join("MUDProduct_artefacts/Release");
    let files = [
        root.join(format!("VST3/{}.vst3", c.name)),
        root.join("Standalone")
            .join(format!("{}{}", c.name, std::env::consts::EXE_SUFFIX)),
    ];
    ensure!(
        files.iter().all(|p| p.exists()),
        "CMake did not produce both requested products"
    );
    Ok(json!({"name":c.name,"products":files}))
}
