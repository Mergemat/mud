//! Reuse only unmodified JUCE modules. Hash expanded source and regenerate
//! the actual dependency file even on hits. Never reuse wrapper objects.
use super::*;
use std::io::Read;
use std::process::Stdio;

fn tree(path: &Path) -> Result<String> {
    fn walk(path: &Path, hash: &mut blake3::Hasher) -> Result<()> {
        let mut entries = fs::read_dir(path)?.collect::<std::io::Result<Vec<_>>>()?;
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            if entry.file_name() == ".git" {
                continue;
            }
            hash.update(entry.file_name().as_encoded_bytes())
                .update(&[0]);
            let p = entry.path();
            if p.is_dir() {
                ensure!(!p.is_symlink(), "Linked JUCE directory {}", p.display());
                hash.update(b"D");
                walk(&p, hash)?;
                hash.update(&[0]);
            } else {
                hash.update(b"F")
                    .update(blake3::hash(&fs::read(p)?).as_bytes());
            }
        }
        Ok(())
    }
    let mut h = blake3::Hasher::new();
    walk(path, &mut h)?;
    Ok(h.finalize().to_hex().to_string())
}
fn tool(path: &Path) -> Result<String> {
    let p = path.canonicalize()?;
    let m = p.metadata()?;
    Ok(format!("{} {} {:?}", p.display(), m.len(), m.modified()?))
}
pub(super) fn signature(t: &Tools) -> Result<String> {
    let mut h = blake3::Hasher::new();
    for name in "CC CXX OBJC OBJCXX CFLAGS CXXFLAGS OBJCFLAGS OBJCXXFLAGS CPPFLAGS LDFLAGS SDKROOT DEVELOPER_DIR CPATH C_INCLUDE_PATH CPLUS_INCLUDE_PATH OBJC_INCLUDE_PATH MACOSX_DEPLOYMENT_TARGET CMAKE_TOOLCHAIN_FILE CMAKE_OSX_ARCHITECTURES ARCHFLAGS".split_whitespace(){
        h.update(format!("{name}={:?}\n",env::var_os(name)).as_bytes());
    }
    let clang = command_output(Command::new("xcrun").args(["--sdk", "macosx", "--find", "clang"]))?;
    let sdk = command_output(Command::new("xcrun").args([
        "--sdk",
        "macosx",
        "--show-sdk-build-version",
    ]))?;
    for p in [
        &t.cmake,
        &t.ninja,
        Path::new(std::str::from_utf8(&clang.stdout)?.trim()),
    ] {
        h.update(tool(p)?.as_bytes());
    }
    h.update(&sdk.stdout)
        .update(env::consts::ARCH.as_bytes())
        .update(tree(&t.juce)?.as_bytes());
    Ok(h.finalize().to_hex().to_string())
}
pub(super) fn prepare(t: &Tools, log: &Log) -> Result<(PathBuf, PathBuf)> {
    let root = t.root.join("native/shared-v2");
    fs::create_dir_all(&root)?;
    let key = signature(t)?;
    let _guard = lock(&root.join(format!("{key}.lock")))?;
    let dest = root.join(&key);
    let sdk = dest.join("sdk");
    if !dest.exists() {
        let tmp = tempfile::tempdir_in(&root)?;
        let build = tmp.path().join("helper");
        let stage = tmp.path().join("publish");
        let prefix = stage.join("sdk");
        log.configure(
            t,
            &t.juce,
            &build,
            &[format!("-DCMAKE_INSTALL_PREFIX={}", prefix.display())],
        )?;
        log.run(
            t.command()?
                .arg("--build")
                .arg(&build)
                .args(["--target", "juce_lv2_helper"]),
        )?;
        log.run(
            t.command()?
                .arg("--install")
                .arg(&build)
                .arg("--prefix")
                .arg(&prefix),
        )?;
        ensure!(signature(t)? == key, "JUCE changed during configuration");
        fs::write(stage.join("digest"), tree(&prefix)?)?;
        fs::rename(stage, &dest)?;
    } else {
        ensure!(
            fs::read_to_string(dest.join("digest"))? == tree(&sdk)?,
            "Damaged JUCE SDK at {}",
            dest.display()
        );
    }
    for entry in fs::read_dir(sdk.join("lib/cmake"))? {
        let dir = entry?.path();
        if dir.join("JUCEConfig.cmake").is_file() {
            return Ok((dir, root.join("objects")));
        }
    }
    bail!("Missing JUCEConfig.cmake in {}", sdk.display())
}
fn eligible(modules: &Path, args: &[String]) -> bool {
    let n = args.len();
    if n < 10 {
        return false;
    }
    let Some(dir) = Path::new(&args[n - 1]).parent() else {
        return false;
    };
    let name = dir.file_name().unwrap_or_default().to_string_lossy();
    if dir.parent() != Some(modules)
        || !name.starts_with("juce_")
        || name == "juce_audio_plugin_client"
        || [
            "juce_gui_basics.mm",
            "juce_audio_devices.mm",
            "juce_core_CompilationTime.cpp",
        ]
        .iter()
        .any(|s| args[n - 1].ends_with(s))
    {
        return false;
    }
    let end = &args[n - 9..];
    if end[0] != "-MD"
        || end[1] != "-MT"
        || end[3] != "-MF"
        || end[5] != "-o"
        || end[7] != "-c"
        || !end[6].ends_with(".o")
        || end[2] != end[6]
        || end[4] != format!("{}.d", end[6])
    {
        return false;
    }
    let mut flags = args[1..n - 9].iter();
    while let Some(f) = flags.next() {
        match f.as_str() {
            "-arch" | "-isysroot" | "-x" => {
                if flags.next().is_none() {
                    return false;
                }
            }
            "-O3"
            | "-fPIC"
            | "-fvisibility=hidden"
            | "-fvisibility-inlines-hidden"
            | "-std=gnu++17"
            | "-mmacosx-version-min=12.0" => {}
            _ if f.starts_with("-D") || f.starts_with("-I") => {}
            _ => return false,
        }
    }
    args.iter().filter(|s| *s == "-arch").count() <= 1
}
fn normalized(arg: &str) -> &str {
    if let Some((name, _)) = arg.split_once('=')
        && let Some(id) = name.strip_prefix("-DJucePlugin_")
        && matches!(
            id,
            "AAXIdentifier"
                | "ARADocumentArchiveID"
                | "ARAFactoryID"
                | "AUExportPrefix"
                | "AUExportPrefixQuoted"
                | "CFBundleIdentifier"
                | "Desc"
                | "Manufacturer"
                | "Name"
                | "PluginCode"
        )
    {
        return name;
    }
    if arg.starts_with("-I") {
        if arg.ends_with("/JuceLibraryCode") {
            return "-IJuceLibraryCode";
        }
        if arg.ends_with("/generated") {
            return "-Igenerated";
        }
    }
    arg
}
pub fn launch() -> Result<()> {
    let args: Vec<String> = env::args().skip(2).collect();
    let [root, modules, compiler, flags @ ..] = args.as_slice() else {
        bail!("Missing compiler")
    };
    let compile = || -> Result<()> {
        ensure!(
            Command::new(compiler).args(flags).status()?.success(),
            "Compiler failed"
        );
        Ok(())
    };
    if !eligible(Path::new(modules), &args[2..]) {
        return compile();
    }
    let root = Path::new(root);
    let n = flags.len();
    let mut h = blake3::Hasher::new();
    h.update(tool(Path::new(compiler))?.as_bytes());
    for f in flags {
        h.update(normalized(f).as_bytes()).update(&[0]);
    }
    let mut child = Command::new(compiler)
        .args(&flags[..n - 3])
        .args(["-", "-E", &flags[n - 1]])
        .stdout(Stdio::piped())
        .spawn()?;
    let mut bytes = vec![0; 262144];
    let mut pipe = child.stdout.take().unwrap();
    loop {
        let count = pipe.read(&mut bytes)?;
        if count == 0 {
            break;
        }
        h.update(&bytes[..count]);
    }
    ensure!(child.wait()?.success(), "Preprocessing failed");
    let key = h.finalize().to_hex().to_string();
    fs::create_dir_all(root)?;
    let _guard = lock(&root.join(format!("{key}.lock")))?;
    let dir = root.join(&key);
    let obj = dir.join("unit.o");
    let out = Path::new(&flags[n - 3]);
    if obj.is_file()
        && fs::read_to_string(dir.join("digest")).ok().as_deref() == Some(&checksum(&obj)?)
    {
        let temp = tempfile::NamedTempFile::new_in(out.parent().unwrap())?;
        fs::copy(obj, temp.path())?;
        temp.persist(out)?;
        println!("MUD reused {}", flags[n - 1]);
    } else {
        compile()?;
        let temp = tempfile::tempdir_in(root)?;
        fs::copy(out, temp.path().join("unit.o"))?;
        fs::write(temp.path().join("digest"), checksum(out)?)?;
        if dir.exists() {
            fs::remove_dir_all(&dir)?;
        }
        fs::rename(temp.path(), dir)?;
    }
    Ok(())
}
