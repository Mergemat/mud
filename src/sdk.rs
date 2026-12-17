//! The installed command is a single executable. Only external compilers need
//! paths to helper resources. Scope those paths to the lifetime of a command.
use anyhow::{Context, Result, ensure};
use std::env;
use std::fs::{self, File, FileTimes};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

macro_rules! files {
    ($($path:literal),+ $(,)?) => { &[$(($path,include_bytes!(concat!("../",$path)).as_slice())),+] }
}
type Files = &'static [(&'static str, &'static [u8])];
pub const SETUP: Files = files!("scripts/bootstrap.py");
pub const MCP: Files = files!(
    "agents/mcp.py",
    "agents/mud_tools.py",
    "agents/mud_cli.py",
    "agents/wav_clip.py"
);
pub const LSP: Files = files!(
    "editors/lsp.py",
    "editors/mud_index.py",
    "editors/mud_language.py"
);
pub const VIEW: Files = files!(
    "ui/runner/run.sh",
    "ui/runner/page.js",
    "ui/runner/layout.js",
    "ui/runner/canvas.js",
    "ui/runner/replay.js",
    "ui/runner/play.js",
    "ui/runner/main.swift"
);
pub const WEB: Files = files!(
    "web/build.py",
    "web/build.sh",
    "web/sdk.py",
    "web/kernel.cpp",
    "web/player.js",
    "web/export.js",
    "web/source.js",
    "web/preview.html",
    "web/engine.js",
    "web/worklet.js"
);
pub const WEB_VALIDATE: Files = files!("web/validate.cjs", "web/engine.js");
pub const VALIDATE: Files = files!(
    "host/check.py",
    "host/NativeRehearsal.hpp",
    "host/validate/Rehearsal.hpp",
    "host/build.py",
    "host/validate/CMakeLists.txt",
    "host/validate/Probe.h",
    "host/validate/Editor.mm",
    "host/validate/Probe.cpp"
);
pub const PORTABLE: Files = files!(
    "host/portable/CMakeLists.txt",
    "host/MUDHost.cpp",
    "host/NativeEditor.hpp",
    "host/NativeActions.hpp",
    "host/NativeAnalysis.hpp",
    "host/NativeCanvas.hpp",
    "host/CanvasSignal.inc",
    "host/NativeAssets.hpp",
    "host/NativeRehearsal.hpp",
    "host/AnalysisHistory.hpp",
    "host/Observations.hpp",
    "host/Scope.hpp",
    "host/VulkanShader.hpp",
    "host/ShaderData.hpp",
    "host/CallbackProbe.cpp",
    "verification/analysis/check.cpp",
    "verification/portable/Smoke.cpp",
);
const HOST: Files = files!(
    "host/ShaderData.hpp",
    "host/CMakeLists.txt",
    "host/MUDHost.cpp",
    "host/Scope.hpp",
    "host/NativeEditor.hpp",
    "host/NativeRehearsal.hpp",
    "host/NativeCanvas.hpp",
    "host/CanvasSignal.inc",
    "host/NativeAssets.hpp",
    "host/NativeActions.hpp",
    "host/NativeShader.hpp",
    "host/CheckShader.mm",
    "host/NativeAnalysis.hpp",
    "host/AnalysisHistory.hpp",
    "host/Observations.hpp",
    "host/build.py",
    "host/share.py",
    "host/BridgeQA.mm",
    "host/CallbackProbe.cpp",
    "scripts/build-plugin.sh"
);

pub fn toolchain() -> Result<PathBuf> {
    if let Some(d) = env::var_os("MUD_TOOLS_DIR") {
        return Ok(d.into());
    }
    if let Some(root) = env::var_os("MUD_ROOT") {
        return Ok(PathBuf::from(root).join(".tools"));
    }
    let home = PathBuf::from(env::var_os("HOME").context("Set HOME or MUD_TOOLS_DIR")?);
    Ok(home.join(if cfg!(target_os = "macos") {
        "Library/Caches/mud-lang/sdk"
    } else {
        ".cache/mud-lang/sdk"
    }))
}

pub struct Resources {
    base: PathBuf,
    // Dropping the staged source directory must precede releasing the lock.
    _staging: Option<tempfile::TempDir>,
    _lock: Option<File>,
}
impl Resources {
    pub fn file(&self, path: &str) -> PathBuf {
        self.base.join(path)
    }
    fn dev() -> Option<Self> {
        env::var_os("MUD_ROOT").map(|root| Self {
            base: root.into(),
            _staging: None,
            _lock: None,
        })
    }
    pub(crate) fn write(base: &Path, files: Files) -> Result<()> {
        use std::io::Write;
        for (name, bytes) in files {
            let path = base.join(name);
            fs::create_dir_all(path.parent().unwrap())?;
            let mut f = File::create_new(&path)?;
            f.write_all(bytes)?;
            #[cfg(unix)]
            if name.ends_with(".sh") {
                use std::os::unix::fs::PermissionsExt;
                f.set_permissions(fs::Permissions::from_mode(0o700))?;
            }
            f.set_times(FileTimes::new().set_modified(
                SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000),
            ))?;
        }
        Ok(())
    }
    pub fn stage(files: Files) -> Result<Self> {
        if let Some(dev) = Self::dev() {
            return Ok(dev);
        }
        let temp = tempfile::tempdir()?;
        Self::write(temp.path(), files)?;
        if files
            .iter()
            .any(|(n, _)| n.starts_with("web/") || n.starts_with("ui/"))
        {
            Self::cache_link(temp.path())?;
        }
        Ok(Self {
            base: temp.path().to_owned(),
            _staging: Some(temp),
            _lock: None,
        })
    }
    fn cache_link(base: &Path) -> Result<()> {
        let tools = toolchain()?;
        fs::create_dir_all(&tools)?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(tools.canonicalize()?, base.join(".tools"))?;
        #[cfg(not(unix))]
        anyhow::bail!("Native packaging requires Unix");
        Ok(())
    }
    pub fn native(name: &str, code: &str) -> Result<Self> {
        if let Some(dev) = Self::dev() {
            return Ok(dev);
        }
        // Ninja and CMake require the same absolute source paths on each build.
        // Hash the complete adapter for cache invalidation. A separate directory
        // per identity permits simultaneous builds of unrelated products.
        let mut hash = blake3::Hasher::new();
        for (file, bytes) in HOST {
            hash.update(file.as_bytes()).update(bytes);
        }
        hash.update(name.as_bytes()).update(code.as_bytes());
        let root = toolchain()?
            .join("build-src")
            .join(&hash.finalize().to_hex().as_str()[..20]);
        fs::create_dir_all(&root)?;
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(root.join("lock"))?;
        lock.lock()?;
        let old = root.join("adapter");
        if old.exists() {
            ensure!(
                !old.is_symlink() && old.join(".mud-staged-v1").is_file(),
                "unrecognized contents at {}",
                old.display()
            );
            fs::remove_dir_all(&old)?;
        }
        let temp = tempfile::Builder::new()
            .prefix("adapter")
            .rand_bytes(0)
            .tempdir_in(&root)?;
        File::create_new(temp.path().join(".mud-staged-v1"))?;
        Self::write(temp.path(), HOST)?;
        Ok(Self {
            base: temp.path().to_owned(),
            _staging: Some(temp),
            _lock: Some(lock),
        })
    }
}
