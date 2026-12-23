//! Download native tools into a private cache. Never mutate the caller's PATH.
use crate::{product::command_output, sdk};
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{
    env,
    fs::{self, File},
    path::{Path, PathBuf},
    process::Command,
};

/// Per request so a JSON-RPC build cannot change the next caller's environment.
#[derive(Clone, Copy)]
pub struct Build {
    pub jobs: u32,
    pub progress: bool,
}

impl Build {
    pub fn new(jobs: Option<u32>, progress: bool) -> Result<Self> {
        let mut limit = jobs;
        for name in ["MUD_JOBS", "CMAKE_BUILD_PARALLEL_LEVEL"] {
            if limit.is_none()
                && let Ok(s) = env::var(name)
                && !s.is_empty()
            {
                limit = Some(
                    s.parse::<u32>()
                        .ok()
                        .filter(|n| *n > 0)
                        .with_context(|| format!("{name} must be a positive integer"))?,
                );
            }
        }
        Ok(Self {
            jobs: limit.unwrap_or(6),
            progress,
        })
    }

    pub fn stage(self, message: impl std::fmt::Display) {
        if self.progress {
            eprintln!("mud  {message}");
        }
    }

    pub fn configure(self, cmd: &mut Command) {
        cmd.env("CMAKE_BUILD_PARALLEL_LEVEL", self.jobs.to_string());
    }
}

pub fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub fn checksum(path: &Path) -> Result<String> {
    let mut digest = Sha256::new();
    std::io::copy(&mut File::open(path)?, &mut digest)?;
    Ok(format!("{:x}", digest.finalize()))
}
pub fn lock(path: &Path) -> Result<File> {
    let f = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    f.lock()?;
    Ok(f)
}

struct Archive<'a> {
    name: &'a str,
    url: &'a str,
    digest: &'a str,
    entry: &'a str,
}
impl Archive<'_> {
    fn install(&self, root: &Path, progress: bool) -> Result<PathBuf> {
        let dest = root.join(self.name);
        let tool = dest.join(self.entry);
        if tool.is_file() {
            return Ok(tool);
        }
        if progress {
            eprintln!(
                "mud  Preparing {} in {} (MUD_TOOLS_DIR)",
                self.name,
                root.display()
            );
        }
        fs::create_dir_all(root)?;
        let _lock = lock(&root.join(format!("{}.lock", self.name)))?;
        if tool.is_file() {
            return Ok(tool);
        }
        ensure!(
            !dest.try_exists()?,
            "Incomplete tool installation at {}",
            dest.display()
        );
        let temp = tempfile::tempdir_in(root)?;
        let file = temp.path().join("archive");
        command_output(
            Command::new("curl")
                .args([
                    "-q",
                    "-fsSL",
                    "--proto",
                    "=https",
                    "--retry",
                    "3",
                    "--connect-timeout",
                    "30",
                    "-o",
                ])
                .arg(&file)
                .arg(self.url),
        )
        .with_context(|| format!("downloading {}", self.name))?;
        ensure!(
            checksum(&file)? == self.digest,
            "SHA-256 mismatch for {}",
            self.name
        );
        let stage = temp.path().join("unpacked");
        fs::create_dir(&stage)?;
        let mut tar = Command::new("tar");
        tar.arg("-xf").arg(&file).arg("-C").arg(&stage);
        if !self.url.ends_with(".zip") {
            tar.arg("--strip-components=1");
        }
        command_output(&mut tar)?;
        ensure!(
            stage.join(self.entry).is_file(),
            "missing {} in {}",
            self.entry,
            self.name
        );
        fs::rename(stage, dest)?;
        Ok(tool)
    }
}
const JUCE: Archive = Archive {
    name: "JUCE",
    url: "https://codeload.github.com/juce-framework/JUCE/tar.gz/677fe413279636cbd764e2a4a1b9a266e390c489",
    digest: "74c68b885860506b2289a5a3fded557c53ed21aeeb6bde9d505304618b8c5f53",
    entry: "CMakeLists.txt",
};
const CMAKE: Archive = Archive {
    name: "cmake-3.31.10",
    url: "https://github.com/Kitware/CMake/releases/download/v3.31.10/cmake-3.31.10-macos-universal.tar.gz",
    digest: "be9f3faeeaf7921cc2d77cea711dd5e6f72c63af2810cacd9205b3ce8d1593c9",
    entry: "CMake.app/Contents/bin/cmake",
};
const NINJA: Archive = Archive {
    name: "ninja-1.13.2",
    url: "https://github.com/ninja-build/ninja/releases/download/v1.13.2/ninja-mac.zip",
    digest: "c99048673aa765960a99cf10c6ddb9f1fad506099ff0a0e137ad8960a88f321b",
    entry: "ninja",
};
// Help may inspect installed files, but only doctor should run the system CMake.
pub fn installed(root: &Path) -> bool {
    if !juce_path(root).join(JUCE.entry).is_file() {
        return false;
    }
    !cfg!(target_os = "macos")
        || [CMAKE, NINJA]
            .iter()
            .all(|a| root.join(a.name).join(a.entry).is_file())
}

pub fn ready(root: &Path) -> bool {
    installed(root)
        && (cfg!(target_os = "macos")
            || command_output(Command::new("cmake").arg("--version")).is_ok())
}

pub fn next_step(ready: bool) -> &'static str {
    if ready {
        "mud build Sound.mud"
    } else {
        "mud setup"
    }
}

fn juce_path(root: &Path) -> PathBuf {
    env::var_os("MUD_JUCE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join(JUCE.name))
}

pub fn juce(progress: bool) -> Result<PathBuf> {
    let root = std::path::absolute(sdk::toolchain()?)?;
    let path = juce_path(&root);
    if path == root.join(JUCE.name) {
        JUCE.install(&root, progress)?;
    }
    ensure!(
        path.join(JUCE.entry).is_file(),
        "Missing JUCE at {}",
        path.display()
    );
    std::path::absolute(path).map_err(Into::into)
}

pub struct Tools {
    pub root: PathBuf,
    pub juce: PathBuf,
    pub cmake: PathBuf,
    pub ninja: PathBuf,
}
impl Tools {
    pub fn setup(progress: bool) -> Result<Self> {
        ensure!(cfg!(target_os = "macos"), "Native builds require macOS");
        let root = std::path::absolute(sdk::toolchain()?)?;
        let juce = juce(progress)?;
        let cmake = CMAKE.install(&root, progress)?;
        let ninja = NINJA.install(&root, progress)?;
        Ok(Self {
            root,
            juce: juce.canonicalize()?,
            cmake,
            ninja,
        })
    }
    pub fn command(&self) -> Result<Command> {
        let mut cmd = Command::new(&self.cmake);
        let paths = env::var_os("PATH").unwrap_or_default();
        let bins = [
            self.cmake.parent().unwrap().to_owned(),
            self.ninja.parent().unwrap().to_owned(),
        ];
        cmd.env(
            "PATH",
            env::join_paths(bins.into_iter().chain(env::split_paths(&paths)))?,
        );
        Ok(cmd)
    }
}
pub fn wasi() -> Result<PathBuf> {
    let (host, digest) = match (env::consts::ARCH, env::consts::OS) {
        ("aarch64", "macos") => (
            "arm64-macos",
            "055c3dc2766772c38e71a05d353e35c322c7b2c6458a36a26a836f9808a550f8",
        ),
        ("x86_64", "macos") => (
            "x86_64-macos",
            "163dfd47f989b1a682744c1ae1f0e09a83ff5c4bbac9dcd8546909ab54cda5a1",
        ),
        ("aarch64", "linux") => (
            "arm64-linux",
            "4cf4c553c4640e63e780442146f87d83fdff5737f988c06a6e3b2f0228e37665",
        ),
        ("x86_64", "linux") => (
            "x86_64-linux",
            "b7d4d944c88503e4f21d84af07ac293e3440b1b6210bfd7fe78e0afd92c23bc2",
        ),
        _ => bail!("No pinned WASI SDK for this platform"),
    };
    let name = format!("wasi-sdk-27.0-{host}");
    let url = format!(
        "https://github.com/WebAssembly/wasi-sdk/releases/download/wasi-sdk-27/{name}.tar.gz"
    );
    Archive {
        name: &name,
        url: &url,
        digest,
        entry: "bin/clang++",
    }
    .install(&sdk::toolchain()?.join("web"), false)
}

pub(crate) fn tree(path: &Path) -> Result<String> {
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
                ensure!(!p.is_symlink(), "Linked directory {}", p.display());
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

// A recursive checkout pinned at cacbc07. Use the same verified archive
// installer as JUCE, staging all three parts before exposing them to CMake.
pub fn clap_extensions() -> Result<PathBuf> {
    let root = std::path::absolute(sdk::toolchain()?)?;
    fs::create_dir_all(&root)?;
    let dest = root.join("clap-juce-cacbc07");
    let _lock = lock(&root.join("clap-juce-cacbc07.lock"))?;
    if !dest.try_exists()? {
        let stage = tempfile::tempdir_in(&root)?;
        let top = Archive {
            name: "extensions",
            url: "https://codeload.github.com/free-audio/clap-juce-extensions/tar.gz/cacbc07d54a86f35c2c4430ab37cdb57b6b746da",
            digest: "ab7242138944255c96a0899b12b435cf930f9c9727cb82acf4d56db3eb9812d1",
            entry: "CMakeLists.txt",
        }.install(stage.path(), false)?;
        let tree = top.parent().unwrap();
        for lib in [
            Archive {
                name: "clap",
                url: "https://codeload.github.com/free-audio/clap/tar.gz/195b42a004144fab0b3cf95e9c067187d15365b7",
                digest: "30f68830ee462dbe86acf0cdb57743cfb9539c6f1fa0d3e2275aa1b06b179cca",
                entry: "CMakeLists.txt",
            },
            Archive {
                name: "clap-helpers",
                url: "https://codeload.github.com/free-audio/clap-helpers/tar.gz/a380c978f429103e08afc1d17e9efbf3e3c96ee2",
                digest: "e902dd65e6b3996c656ece9dfb09e57d7cc28b118ba482cbdf61a1dbdf27abbf",
                entry: "CMakeLists.txt",
            },
        ] {
            lib.install(stage.path(), false)?;
            let path = tree.join("clap-libs").join(lib.name);
            if path.exists() {
                fs::remove_dir(&path)?;
            }
            fs::rename(stage.path().join(lib.name), path)?;
        }
        fs::rename(tree, &dest)?;
    }
    Ok(dest)
}
