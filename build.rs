// Keep tagged release output stable for installers. Distinguish source builds
// even when the package version has not yet changed.
use std::{env, path::Path, process::Command};

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .args(args)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn main() {
    let version = env!("CARGO_PKG_VERSION");
    let mut display = format!("{version}+source");
    let mut revision = String::from("unknown");
    if Path::new(".git").exists()
        && let Some(head) = git(&["rev-parse", "--verify", "HEAD"])
        && head.len() >= 12
        && head.bytes().all(|b| b.is_ascii_hexdigit())
    {
        // A branch advance can change HEAD without touching a source file.
        for file in ["HEAD", "index", "packed-refs", "refs"] {
            if let Some(path) = git(&["rev-parse", "--git-path", file])
                && Path::new(&path).exists()
            {
                println!("cargo:rerun-if-changed={path}");
            }
        }
        for file in [
            "Cargo.toml",
            "Cargo.lock",
            "src",
            "host",
            "ui",
            "web",
            "skills/mud",
            "scripts",
            "verification",
            "tests",
        ] {
            println!("cargo:rerun-if-changed={file}");
        }
        let dirty = git(&["status", "--porcelain", "--untracked-files=normal"])
            .is_none_or(|s| !s.is_empty());
        let tag = format!("v{version}");
        let tagged = git(&["tag", "--points-at", "HEAD", "--list", &tag]).as_deref() == Some(&tag);
        display = if tagged && !dirty {
            version.to_owned()
        } else {
            format!(
                "{version}+g{}{}",
                &head[..12],
                if dirty { ".dirty" } else { "" }
            )
        };
        revision = head;
    }
    println!("cargo:rustc-env=MUD_BUILD_VERSION={display}");
    println!("cargo:rustc-env=MUD_REVISION={revision}");
}
