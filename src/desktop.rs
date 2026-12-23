//! Local builds never contact a forge. Only explicit CI dispatch uses GitHub.
use crate::{
    compiler::Compiled,
    portable,
    product::{self, command_output},
    toolchain::checksum,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub const WORKFLOW: &str = ".github/workflows/mud-build.yml";
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Target {
    MacosUniversal,
    LinuxX64,
    LinuxArm64,
    WindowsX64,
}

const TARGETS: [Target; 4] = [
    Target::MacosUniversal,
    Target::LinuxX64,
    Target::LinuxArm64,
    Target::WindowsX64,
];

impl Target {
    pub fn name(self) -> &'static str {
        match self {
            Self::MacosUniversal => "macos-universal",
            Self::LinuxX64 => "linux-x64",
            Self::LinuxArm64 => "linux-arm64",
            Self::WindowsX64 => "windows-x64",
        }
    }

    fn native(self) -> bool {
        match self {
            Self::MacosUniversal => cfg!(target_os = "macos"),
            Self::WindowsX64 => cfg!(all(windows, target_arch = "x86_64")),
            Self::LinuxX64 => cfg!(all(target_os = "linux", target_arch = "x86_64")),
            Self::LinuxArm64 => cfg!(all(target_os = "linux", target_arch = "aarch64")),
        }
    }

    fn toolchain(self) -> Result<Option<PathBuf>> {
        if self.native() {
            return Ok(None);
        }
        ensure!(
            self != Self::MacosUniversal,
            "Building macOS bundles requires a Mac with Apple Command Line Tools"
        );
        let dir = std::env::var_os("MUD_TOOLCHAINS")
            .map(PathBuf::from)
            .unwrap_or(crate::sdk::toolchain()?.join("targets"));
        let file = dir.join(format!("{}.cmake", self.name()));
        ensure!(
            file.is_file(),
            "Missing local toolchain {}. Set MUD_TOOLCHAINS to a directory containing an SDK toolchain file for each foreign target.",
            file.display()
        );
        Ok(Some(std::path::absolute(file)?))
    }
}

#[derive(Default, Clone, Copy, clap::Args)]
pub struct Formats {
    /// Also build CLAP using the pinned clap-juce-extensions SDK
    #[arg(long)]
    pub clap: bool,
    /// Also build AAX on macOS and Windows. Distribution requires Avid signing
    #[arg(long)]
    pub aax: bool,
}

impl Formats {
    pub fn configure(self) -> Result<[String; 2]> {
        let path = if self.clap {
            crate::toolchain::clap_extensions()?
        } else {
            PathBuf::new()
        };
        Ok([
            format!("-DMUD_AAX={}", u8::from(self.aax)),
            format!("-DMUD_CLAP_EXTENSIONS:PATH={}", path.display()),
        ])
    }

    pub fn extra(self) -> impl Iterator<Item = (&'static str, &'static str)> {
        self.clap
            .then_some(("clap", "CLAP"))
            .into_iter()
            .chain(self.aax.then_some(("aaxplugin", "AAX")))
    }
}

#[derive(Default, Clone, Copy, clap::Args)]
pub struct Targets {
    /// Build both Apple Silicon and Intel slices on macOS
    #[arg(long)]
    pub universal: bool,
    /// Local target. Cross builds use MUD_TOOLCHAINS/<target>.cmake
    #[arg(long, value_enum, conflicts_with_all = ["universal", "all"])]
    pub target: Option<Target>,
    /// Build all four desktop targets locally. Requires a Mac with cross toolchains
    #[arg(long, conflicts_with = "universal")]
    pub all: bool,
}

pub fn local(
    c: &Compiled,
    out: &Path,
    vendor: &str,
    targets: Targets,
    formats: Formats,
    config: crate::toolchain::Build,
) -> Result<Value> {
    let Targets {
        universal,
        target,
        all,
    } = targets;
    let supports_aax = |t: Target| matches!(t, Target::MacosUniversal | Target::WindowsX64);
    ensure!(
        !formats.aax || all || target.map_or(cfg!(any(windows, target_os = "macos")), supports_aax),
        "AAX requires a Windows or macOS target"
    );
    if !all && target.is_none() {
        if cfg!(target_os = "macos") {
            return product::build(c, out, vendor, universal, formats, config);
        }
        ensure!(!universal, "--universal requires macOS");
        return portable::build(c, out, vendor, None, formats, config);
    }
    let targets = if all { &TARGETS[..] } else { target.as_slice() };
    if targets.iter().any(|t| *t != Target::MacosUniversal) {
        portable::check(c)?;
    }
    // Resolve the entire request before creating output or starting any compiler.
    let plans = targets
        .iter()
        .map(|&t| Ok((t, t.toolchain()?)))
        .collect::<Result<Vec<_>>>()?;
    let mut products = Vec::new();
    for (t, toolchain) in plans {
        let dir = if all {
            out.join(t.name())
        } else {
            out.to_owned()
        };
        let formats = Formats {
            aax: formats.aax && supports_aax(t),
            ..formats
        };
        let report = if t == Target::MacosUniversal {
            product::build(c, &dir, vendor, true, formats, config)?
        } else {
            portable::build(
                c,
                &dir,
                vendor,
                toolchain.as_deref().map(|file| (t, file)),
                formats,
                config,
            )?
        };
        if !all {
            return Ok(report);
        }
        products.extend(
            report["products"]
                .as_array()
                .context("Missing desktop products")?
                .iter()
                .cloned(),
        );
    }
    Ok(json!({"name":c.name,"products":products}))
}

pub fn workflow() -> String {
    let version = env!("CARGO_PKG_VERSION");
    format!(
        r#"name: MUD desktop
on:
  workflow_dispatch:
    inputs:
      source:
        type: string
        required: true
      commit:
        type: string
        required: true
permissions:
  contents: read
jobs:
  build:
    uses: Mergemat/mud/.github/workflows/desktop.yml@v{version}
    with:
      source: ${{{{ inputs.source }}}}
      commit: ${{{{ inputs.commit }}}}
      mud_ref: v{version}
"#
    )
}

fn read(cmd: &mut Command) -> Result<String> {
    let bytes = command_output(cmd)?.stdout;
    Ok(String::from_utf8(bytes)?
        .trim_end_matches(['\r', '\n'])
        .to_owned())
}

fn collect(dir: &Path, name: &str) -> Result<Vec<PathBuf>> {
    TARGETS
        .iter()
        .map(|target| {
            let target = target.name();
            let suffix = if target.starts_with("linux") {
                "tar.gz"
            } else {
                "zip"
            };
            let dir = dir.join(target);
            let file = dir.join(format!("{name}-{target}.{suffix}"));
            let digest = fs::read_to_string(dir.join(format!("{target}.sha256")))?;
            ensure!(
                file.is_file() && !file.is_symlink() && checksum(&file)? == digest.trim(),
                "Invalid {target} archive or digest"
            );
            Ok(file)
        })
        .collect()
}

pub fn dispatch(file: &Path, out: &Path, name: &str) -> Result<Value> {
    let path = file.canonicalize()?;
    let git = || {
        let mut cmd = Command::new("git");
        cmd.current_dir(path.parent().unwrap())
            .arg("--literal-pathspecs");
        cmd
    };
    let root = PathBuf::from(read(git().args(["rev-parse", "--show-toplevel"]))?);
    ensure!(
        root.join(WORKFLOW).is_file(),
        "Run mud init --ci in the repository root and commit {WORKFLOW} to the default branch first."
    );
    let entry = read(
        git()
            .args(["ls-files", "--error-unmatch", "--full-name", "-z", "--"])
            .arg(path.file_name().unwrap()),
    )?;
    let source = entry
        .strip_suffix('\0')
        .context("Expected one tracked source file")?;
    ensure!(
        !source.contains(['\0', '\r', '\n']) && !source.starts_with('-'),
        "Invalid CI source path"
    );
    ensure!(
        read(git().args(["status", "--porcelain", "--untracked-files=normal"]))?.is_empty(),
        "Commit your plugin changes and push before using mud ci build. CI builds a Git commit."
    );
    let branch = read(git().args(["symbolic-ref", "--short", "HEAD"]))
        .context("mud ci build needs a pushed branch")?;
    let commit = read(git().args(["rev-parse", "HEAD"]))?;
    let gh = || {
        let mut cmd = Command::new("gh");
        cmd.current_dir(&root);
        cmd
    };
    let encoded =
        percent_encoding::utf8_percent_encode(&branch, percent_encoding::NON_ALPHANUMERIC);
    let remote = read(gh().args([
        "api",
        &format!("repos/{{owner}}/{{repo}}/branches/{encoded}"),
        "--jq",
        ".commit.sha",
    ]))?;
    ensure!(
        remote == commit,
        "Push the current commit on {branch} before using mud ci build"
    );
    fs::create_dir_all(out)?;
    let stage = tempfile::tempdir_in(out)?;
    let run: Value = serde_json::from_str(&read(gh().args([
        "api",
        "--method",
        "POST",
        "-H",
        "X-GitHub-Api-Version: 2026-03-10",
        "repos/{owner}/{repo}/actions/workflows/mud-build.yml/dispatches",
        "-f",
        &format!("ref={branch}"),
        "-f",
        &format!("inputs[source]={source}"),
        "-f",
        &format!("inputs[commit]={commit}"),
    ]))?)
    .context("GitHub did not return a dispatch receipt. Check Actions before retrying.")?;
    let id = run["workflow_run_id"]
        .as_u64()
        .context("Missing GitHub run ID. Check Actions before retrying.")?
        .to_string();
    let url = run["html_url"].as_str().context("Missing GitHub run URL")?;
    eprintln!("Building {commit} at {url}");
    let status = gh()
        .args(["run", "watch", &id, "--exit-status", "--compact"])
        .stdout(Stdio::from(std::io::stderr()))
        .status()?;
    ensure!(status.success(), "Check the desktop build at {url}");
    let directory = std::path::absolute(stage.path())?;
    for target in TARGETS {
        let target = target.name();
        command_output(
            gh().args([
                "run",
                "download",
                &id,
                "--name",
                &format!("mud-products-{target}"),
                "--dir",
            ])
            .arg(directory.join(target)),
        )
        .with_context(|| format!("Download products from {url}"))?;
    }
    let products = collect(stage.path(), name)
        .with_context(|| format!("Incomplete desktop build at {url}"))?;
    let dest = out.join(format!("{name}-{id}"));
    ensure!(
        !dest.exists(),
        "Output already exists at {}",
        dest.display()
    );
    fs::rename(stage.path(), &dest)?;
    let paths = products
        .iter()
        .map(|p| dest.join(p.strip_prefix(stage.path()).unwrap()))
        .collect::<Vec<_>>();
    Ok(json!({"name":name,"commit":commit,"run":url,"products":paths}))
}
