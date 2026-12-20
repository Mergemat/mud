//! Publish the running executable and its embedded manual as one reversible update.
use crate::{
    find,
    toolchain::{checksum, sha},
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn executable(prefix: &Path) -> PathBuf {
    prefix
        .join("bin")
        .join(format!("mud{}", std::env::consts::EXE_SUFFIX))
}
const MARK: &str = ".mud-install-v1";

pub fn managed_prefix(exe: &Path) -> Result<&Path> {
    let prefix = exe
        .parent()
        .and_then(Path::parent)
        .context("Missing installation prefix")?;
    ensure!(
        exe == executable(prefix),
        "Run the installed bin/mud to update. Rebuild source checkouts with Cargo."
    );
    let receipt = prefix.join("share/doc/mud").join(MARK);
    ensure!(
        receipt.is_file() && !receipt.is_symlink(),
        "No MUD install receipt. Update this copy using its original installer."
    );
    let files: BTreeMap<String, String> = serde_json::from_slice(&fs::read(receipt)?)?;
    ensure!(
        files.get("mud") == Some(&checksum(exe)?),
        "The installed executable differs from its receipt. Use a fresh prefix to preserve local changes."
    );
    Ok(prefix)
}

pub fn install(prefix: &Path) -> Result<Value> {
    let prefix = std::path::absolute(prefix)?;
    publish(&prefix, &std::env::current_exe()?)?;
    let exe = executable(&prefix);
    Ok(
        json!({"message":format!("Installed {}",exe.display()),"executable":exe,"manual":prefix.join("share/doc/mud")}),
    )
}
fn publish(prefix: &Path, binary: &Path) -> Result<()> {
    let docs = prefix.join("share/doc/mud");
    let exe = executable(prefix);
    for dir in [
        prefix,
        exe.parent().unwrap(),
        &prefix.join("share"),
        docs.parent().unwrap(),
        &docs,
    ] {
        ensure!(
            !dir.is_symlink() && (!dir.try_exists()? || dir.is_dir()),
            "Expected an ordinary directory at {}",
            dir.display()
        );
    }
    fs::create_dir_all(prefix)?;
    #[cfg(windows)]
    let _guard = crate::toolchain::lock(&prefix.join(".mud-install.lock"))?;
    #[cfg(unix)]
    let _guard = {
        let dir = fs::File::open(prefix)?;
        dir.lock()?;
        dir
    };
    let mut previous = BTreeMap::<String, String>::new();
    if docs.is_dir() {
        let mark = docs.join(MARK);
        ensure!(
            !mark.is_symlink() && mark.is_file(),
            "Unrecognized guide at {}",
            docs.display()
        );
        previous = serde_json::from_slice(&fs::read(mark)?).context("Invalid MUD receipt")?;
        ensure!(previous.contains_key("mud"), "Invalid MUD receipt");
        for entry in fs::read_dir(&docs)? {
            let path = entry?.path();
            let name = path
                .file_name()
                .unwrap()
                .to_str()
                .context("Invalid guide name")?;
            if name == MARK {
                continue;
            }
            ensure!(
                name != "mud"
                    && path.is_file()
                    && !path.is_symlink()
                    && previous.get(name) == Some(&checksum(&path)?),
                "Unrecognized or locally changed guide file {}",
                path.display()
            );
        }
    }
    ensure!(
        !exe.is_symlink()
            && (!exe.try_exists()?
                || (exe.is_file() && previous.get("mud") == Some(&checksum(&exe)?))),
        "Another executable already exists at {}. Choose a fresh --prefix.",
        exe.display()
    );
    let work = tempfile::Builder::new()
        .prefix(".install-mud-")
        .tempdir_in(prefix)?;
    let temp = work.path();
    let staged = temp.join("guide");
    fs::create_dir(&staged)?;
    fs::copy(binary, temp.join("mud"))?;
    let mut files = BTreeMap::from([("mud", checksum(&temp.join("mud"))?)]);
    for (name, body) in find::REFERENCES.iter().copied().chain([
        ("README.md", include_str!("../guide/README.md")),
        ("index.md", include_str!("../guide/index.md")),
        ("SKILL.md", include_str!("../guide/SKILL.md")),
        ("LICENSE", include_str!("../LICENSE")),
    ]) {
        fs::write(staged.join(name), body)?;
        files.insert(name, sha(body.as_bytes()));
    }
    fs::write(staged.join(MARK), serde_json::to_vec(&files)?)?;
    let mut rollback: Vec<(PathBuf, PathBuf)> = vec![];
    let result = (|| -> Result<()> {
        for (name, dest) in [("guide", &docs), ("mud", &exe)] {
            fs::create_dir_all(dest.parent().unwrap())?;
            if dest.try_exists()? {
                let old = temp.join(format!("old-{name}"));
                fs::rename(dest, &old)?;
                rollback.push((old, dest.clone()));
            }
            let staged = temp.join(name);
            fs::rename(&staged, dest)?;
            rollback.push((dest.clone(), staged));
        }
        let out = Command::new(&exe)
            .args(["doctor", "--json"])
            .current_dir(prefix)
            .env_remove("MUD_ROOT")
            .output()?;
        let info: Value = serde_json::from_slice(&out.stdout)?;
        ensure!(
            out.status.success() && info["ok"] == true && info["lsp"] == true,
            "Installed CLI failed its self-check"
        );
        Ok(())
    })();
    if result.is_err() {
        for (from, to) in rollback.into_iter().rev() {
            if let Err(error) = fs::rename(from, to) {
                anyhow::bail!(
                    "Rollback failed ({error}). Previous files kept in {}",
                    work.keep().display()
                )
            }
        }
    }
    result
}

#[cfg(all(unix, test))]
mod tests {
    use super::*;
    #[test]
    fn only_update_an_unchanged_managed_binary() {
        let dir = tempfile::tempdir().unwrap();
        let prefix = dir.path().join("custom install");
        let exe = prefix.join("bin/mud");
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::write(&exe, b"first").unwrap();
        assert!(managed_prefix(&exe).is_err());
        let docs = prefix.join("share/doc/mud");
        fs::create_dir_all(&docs).unwrap();
        fs::write(
            docs.join(MARK),
            json!({"mud":checksum(&exe).unwrap()}).to_string(),
        )
        .unwrap();
        assert_eq!(managed_prefix(&exe).unwrap(), prefix);
        fs::write(&exe, b"local edits").unwrap();
        assert!(managed_prefix(&exe).is_err());
        assert_eq!(fs::read(&exe).unwrap(), b"local edits");
    }

    #[test]
    fn failed_self_check_rolls_back_new_and_existing_installs() {
        let dir = tempfile::tempdir().unwrap();
        let prefix = dir.path().join("prefix");
        let fail = Path::new("/usr/bin/false");
        assert!(publish(&prefix, fail).is_err());
        assert!(!prefix.join("bin/mud").exists() && !prefix.join("share/doc/mud").exists());
        let good = dir.path().join("good");
        use std::os::unix::fs::PermissionsExt;
        fs::write(&good, "#!/bin/sh\necho '{\"ok\":true,\"lsp\":true}'\n").unwrap();
        fs::set_permissions(&good, fs::Permissions::from_mode(0o755)).unwrap();
        publish(&prefix, &good).unwrap();
        assert!(publish(&prefix, fail).is_err());
        assert_eq!(
            fs::read(prefix.join("bin/mud")).unwrap(),
            fs::read(good).unwrap()
        );
        assert!(prefix.join("share/doc/mud/README.md").exists());
    }
}
