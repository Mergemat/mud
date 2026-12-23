//! Explicit stable-channel updates. Normal commands never poll the network.
use crate::{install, product::command_output, toolchain::checksum};
use anyhow::{Context, Result, ensure};
use semver::Version;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

const ORIGIN: &str = "https://mud.omarov.sh";
const TARGET: &str = "aarch64-apple-darwin";

#[derive(Deserialize)]
struct Release {
    version: String,
    target: String,
    sha256: String,
    binary_sha256: String,
}

impl Release {
    fn status(&self, current: &Version, digest: &str) -> Result<&'static str> {
        let latest = Version::parse(&self.version)?;
        ensure!(
            self.target == TARGET && latest.pre.is_empty() && latest.build.is_empty(),
            "Unsupported MUD release"
        );
        for hash in [&self.sha256, &self.binary_sha256] {
            ensure!(
                hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
                "Invalid release digest"
            );
        }
        Ok(if current > &latest {
            "ahead"
        } else if current < &latest {
            "available"
        } else if digest != self.binary_sha256 {
            "different_build"
        } else {
            "current"
        })
    }
}

fn fetch(name: &str, dest: &Path, max_bytes: u64) -> Result<()> {
    command_output(
        Command::new("/usr/bin/curl")
            .args([
                "-q",
                "-fsS",
                "--proto",
                "=https",
                "--connect-timeout",
                "8",
                "--max-time",
                "90",
                "--max-filesize",
                &max_bytes.to_string(),
                "-o",
            ])
            .arg(dest)
            .arg(format!("{ORIGIN}/{name}")),
    )
    .with_context(|| format!("Could not download {name} from {ORIGIN}"))?;
    ensure!(
        fs::metadata(dest)?.len() <= max_bytes,
        "Unexpected download size for {name}"
    );
    Ok(())
}

fn apply(release: &Release, archive: &Path, prefix: &Path) -> Result<String> {
    ensure!(
        checksum(archive)? == release.sha256,
        "MUD archive SHA-256 mismatch. Retry after the release finishes publishing."
    );
    let unpack = tempfile::tempdir()?;
    command_output(
        Command::new("/usr/bin/ditto")
            .args(["-x", "-k"])
            .arg(archive)
            .arg(unpack.path()),
    )?;
    let candidate = unpack.path().join("MUD/bin/mud");
    ensure!(
        !candidate.is_symlink()
            && candidate.is_file()
            && checksum(&candidate)? == release.binary_sha256,
        "Unexpected MUD executable"
    );
    let reported = command_output(Command::new(&candidate).arg("--version"))?;
    ensure!(
        String::from_utf8(reported.stdout)?.trim() == format!("mud {}", release.version),
        "Release version mismatch"
    );
    // Let the new binary publish its own bundled skill, check receipts
    // under the installer lock and roll back if the self-check fails.
    let mut installer = Command::new(candidate);
    installer.arg("self-install").env_remove("MUD_ROOT");
    if !install::is_user_prefix(prefix) {
        installer.arg("--prefix").arg(prefix);
    }
    let output = command_output(&mut installer)?;
    Ok(String::from_utf8_lossy(&output.stdout)
        .trim_end()
        .to_owned())
}

pub fn run(check: bool) -> Result<Value> {
    ensure!(
        cfg!(all(target_os = "macos", target_arch = "aarch64")),
        "mud update supports Apple Silicon macOS. On other systems download the matching CLI archive and run self-install."
    );
    let work = tempfile::tempdir()?;
    let manifest = work.path().join("release.json");
    fetch("release.json", &manifest, 16384)?;
    let release: Release =
        serde_json::from_slice(&fs::read(manifest)?).context("Invalid MUD release manifest")?;
    let current = env!("CARGO_PKG_VERSION");
    let mut exe = std::env::current_exe()?.canonicalize()?;
    let hash = checksum(&exe)?;
    let status = release.status(&Version::parse(current)?, &hash)?;
    // Never replace a development snapshot with an older installer carrying
    // the same package version. A newer published version still upgrades it.
    let status = if status == "different_build" && env!("MUD_BUILD_VERSION") != current {
        "development"
    } else {
        status
    };
    let available = matches!(status, "available" | "different_build");
    let updated = available && !check;
    let latest = &release.version;
    let message = if updated {
        let prefix = install::managed_prefix(&exe)?;
        let path = work.path().join("MUD-CLI.zip");
        fetch("MUD-CLI.zip", &path, 64 * 1024 * 1024)?;
        let installed = apply(&release, &path, &prefix)?;
        exe = prefix.join("bin/mud").canonicalize()?;
        installed
    } else {
        match status {
            "development" => format!(
                "MUD {} is a local build. The latest release is {latest}.",
                env!("MUD_BUILD_VERSION")
            ),
            "ahead" => format!("MUD {current} is newer than the published {latest}."),
            "available" => format!("MUD {current} → {latest}. Run mud update."),
            "different_build" => format!(
                "MUD {current} differs from the published build. Run mud update to install it."
            ),
            _ => format!("MUD {current} is up to date."),
        }
    };
    Ok(json!({
        "message": message,
        "status": if updated { "updated" } else { status },
        "current": if updated { latest.as_str() } else { current },
        "latest": latest,
        "available": available && !updated,
        "updated": updated,
        "executable": exe,
        "binary_sha256": if updated { &release.binary_sha256 } else { &hash },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Release {
        Release {
            version: "0.10.0".into(),
            target: TARGET.into(),
            sha256: "a".repeat(64),
            binary_sha256: "b".repeat(64),
        }
    }
    #[test]
    fn checks_numeric_versions_and_rebuilt_binaries() {
        let r = fixture();
        let check = |v: &str, h: &str| r.status(&Version::parse(v).unwrap(), h).unwrap();
        assert_eq!(check("0.9.9", "other"), "available");
        assert_eq!(check("0.10.0", &r.binary_sha256), "current");
        assert_eq!(check("0.10.0", "other"), "different_build");
        assert_eq!(check("1.0.0", "other"), "ahead");
    }
    #[test]
    fn rejects_invalid_release_and_wrong_platform() {
        for r in [
            Release {
                version: "1.1.0-beta.1".into(),
                ..fixture()
            },
            Release {
                target: "other".into(),
                ..fixture()
            },
            Release {
                sha256: String::new(),
                ..fixture()
            },
        ] {
            assert!(r.status(&Version::new(0, 1, 0), "other").is_err());
        }
    }
    #[test]
    fn mismatched_archive_never_installs() {
        let tmp = tempfile::tempdir().unwrap();
        let archive = tmp.path().join("bad.zip");
        fs::write(&archive, b"bad").unwrap();
        assert!(
            apply(&fixture(), &archive, tmp.path())
                .unwrap_err()
                .to_string()
                .contains("SHA-256")
        );
        assert!(!tmp.path().join("bin").exists());
    }
}
