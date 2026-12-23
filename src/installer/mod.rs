//! Build in a private workspace. Signing and packaging never touch installed plugins.
mod deb;
mod mac;
mod windows;

use crate::{compiler, desktop, product::command_output, project, protocol::Display, toolchain};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(clap::Args)]
pub struct Options {
    file: PathBuf,
    /// Destination directory for the versioned installer
    #[arg(long, default_value = "dist")]
    out: PathBuf,
    /// Include the CLAP plugin
    #[arg(long)]
    clap: bool,
    /// Sign binaries and installer. Set MUD_DEVELOPER_ID on Mac, MUD_CERT_SHA1 and MUD_TIMESTAMP_URL on Windows
    #[arg(long)]
    sign: bool,
    /// Sign, submit the Mac package to Apple and staple the ticket using MUD_NOTARY_PROFILE
    #[arg(long)]
    notarize: bool,
}

struct Product<'a> {
    name: &'a str,
    code: &'a str,
    version: &'a str,
    vendor: &'a str,
}

fn setting(key: &str) -> Result<String> {
    env::var(key)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .with_context(|| {
            format!("Set {key} for distribution signing. See mud search --docs signing")
        })
}

fn run_tool(cmd: &mut Command) -> Result<()> {
    command_output(cmd).map(|_| ())
}

pub fn run(options: &Options, display: &Display) -> Result<Value> {
    display.protect_input(&options.file)?;
    let sign = options.sign || options.notarize;
    ensure!(
        !options.notarize || cfg!(target_os = "macos"),
        "--notarize requires macOS"
    );
    let (ext, platform) = match (env::consts::OS, env::consts::ARCH) {
        ("macos", _) => ("pkg", "macos-universal"),
        ("windows", "x86_64") => ("exe", "windows-x64"),
        ("linux", arch @ ("x86_64" | "aarch64")) => {
            ensure!(
                !sign,
                "Sign Linux repository metadata separately. --sign supports macOS and Windows"
            );
            (
                "deb",
                if arch == "aarch64" {
                    "linux-arm64"
                } else {
                    "linux-x64"
                },
            )
        }
        _ => bail!("Native installers require macOS, Windows x64 or Linux x64/ARM64"),
    };
    let mac_sign = (sign && ext == "pkg")
        .then(|| mac::Identity::load(options.notarize))
        .transpose()?;
    let win_sign = (sign && ext == "exe")
        .then(windows::Identity::load)
        .transpose()?;
    let c = compiler::compile(&options.file)?;
    let vendor = project::vendor(&options.file)?;
    let version = project::version(&c)?;
    let p = Product {
        name: &c.name,
        code: &c.code,
        version: &version,
        vendor: &vendor,
    };
    fs::create_dir_all(&options.out)?;
    let dir = std::path::absolute(&options.out)?;
    let dest = dir.join(format!("{}-{version}-{platform}.{ext}", c.name));
    ensure!(
        !dest.try_exists()? && !dest.is_symlink(),
        "Installer already exists at {}. Choose another --out or bump the version",
        dest.display()
    );
    let work = tempfile::Builder::new()
        .prefix(".mud-package-")
        .tempdir_in(&dir)?;
    let root = work.path();
    let report = desktop::local(
        &c,
        &root.join("build"),
        &vendor,
        desktop::Targets {
            universal: ext == "pkg",
            ..Default::default()
        },
        desktop::Formats {
            clap: options.clap,
            aax: false,
        },
        display.build_settings(None)?,
    )?;
    let files: Vec<PathBuf> = serde_json::from_value(report["products"].clone())?;
    let output = root.join(format!("installer.{ext}"));
    match ext {
        "pkg" => mac::create(&p, &files, root, &output, mac_sign.as_ref())?,
        "exe" => windows::create(&p, &files, root, &output, win_sign.as_ref())?,
        _ => deb::create(&p, &files, root, &output)?,
    }
    let sha = toolchain::checksum(&output)?;
    // Same filesystem, atomic publication with no replacement of an existing file.
    fs::hard_link(&output, &dest).with_context(|| format!("Publishing {}", dest.display()))?;
    let status = if options.notarize {
        "signed and notarized"
    } else if sign {
        "signed"
    } else {
        "unsigned installer"
    };
    Ok(
        json!({"name":c.name,"version":version,"platform":platform,"output":dest,
         "status":status,"signed":sign,"notarized":options.notarize,"sha256":sha}),
    )
}

fn copy(src: &Path, dest: &Path) -> Result<()> {
    let kind = fs::symlink_metadata(src)?.file_type();
    if kind.is_dir() {
        fs::create_dir_all(dest)?;
        for item in fs::read_dir(src)? {
            let item = item?;
            copy(&item.path(), &dest.join(item.file_name()))?;
        }
    } else {
        ensure!(
            kind.is_file(),
            "Unexpected installer payload {}",
            src.display()
        );
        fs::create_dir_all(dest.parent().unwrap())?;
        fs::copy(src, dest)?;
    }
    Ok(())
}
