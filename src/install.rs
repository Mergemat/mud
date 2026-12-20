//! Publish the running executable and its embedded manual as one reversible update.
use crate::{
    guide,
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

const MARK: &str = ".mud-install-v1";

pub fn install(prefix: &Path) -> Result<Value> {
    let prefix = std::path::absolute(prefix)?;
    publish(&prefix, &std::env::current_exe()?)?;
    let exe = prefix.join("bin/mud");
    Ok(
        json!({"message":format!("Installed {}",exe.display()),"executable":exe,"manual":prefix.join("share/doc/mud")}),
    )
}
fn publish(prefix: &Path, binary: &Path) -> Result<()> {
    let docs = prefix.join("share/doc/mud");
    let exe = prefix.join("bin/mud");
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
    for (name, body) in guide::pages().chain([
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
