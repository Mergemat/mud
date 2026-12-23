//! Publish the running executable and its bundled skill as one reversible update.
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

const DOCS: &str = "share/doc/mud";
const SKILL: &str = "skills/mud";
const DATA: &str = "share/mud";

fn user_prefix() -> Option<PathBuf> {
    std::env::home_dir().map(|home| home.join(".local"))
}

pub(super) fn is_user_prefix(prefix: &Path) -> bool {
    user_prefix().is_some_and(|default| {
        prefix == default
            || (prefix.ends_with(".local")
                && default
                    .parent()
                    .and_then(|home| home.canonicalize().ok())
                    .as_deref()
                    == prefix.parent())
    })
}

// Each release is immutable. Long-lived SDK downloads and compiled kernels
// belong beside versions/, so switching the active release never moves them.
fn version_root(prefix: &Path) -> Option<&Path> {
    let versions = prefix.parent()?;
    let root = versions.parent()?;
    (versions.ends_with("versions") && root.ends_with(DATA)).then_some(root)
}

pub fn data_root() -> Result<PathBuf> {
    let exe = std::env::current_exe()?.canonicalize()?;
    if let Some(prefix) = exe.parent().and_then(Path::parent)
        && exe == executable(prefix)
    {
        if let Some(root) = version_root(prefix) {
            return Ok(root.to_owned());
        }
        if prefix.join(DOCS).join(MARK).is_file() {
            return Ok(prefix.join(DATA));
        }
    }
    Ok(user_prefix()
        .context("No home directory. Set MUD_CACHE and MUD_TOOLS_DIR.")?
        .join(DATA))
}

pub fn managed_prefix(launcher: &Path) -> Result<PathBuf> {
    // macOS can return the launcher symlink from current_exe(). Resolve both
    // that link and "current" before validating the active release receipt.
    let exe = launcher.canonicalize()?;
    let prefix = exe
        .parent()
        .and_then(Path::parent)
        .context("Missing installation prefix")?;
    ensure!(
        exe == executable(prefix),
        "Run the installed bin/mud to update. Rebuild source checkouts with Cargo."
    );
    if let Some(root) = version_root(prefix) {
        ensure!(
            root.join("current").canonicalize()? == prefix.canonicalize()?,
            "Run the current MUD release to update."
        );
        verify_release(prefix)?;
        return Ok(root.parent().unwrap().parent().unwrap().to_owned());
    }
    ensure!(
        prefix.join(DOCS).join(MARK).is_file(),
        "No MUD install receipt. Update this copy using its original installer."
    );
    verify_files(prefix)?;
    Ok(prefix.to_owned())
}

fn skill_hint(dir: &Path) -> String {
    format!(
        "Bundled MUD skill at {}\n\
         Copy or symlink this directory to ~/.agents/skills/mud, ~/.config/opencode/skills/mud or ~/.claude/skills/mud, then run mud guide.",
        dir.display()
    )
}

pub fn install(prefix: Option<&Path>) -> Result<Value> {
    let default = user_prefix();
    let prefix = std::path::absolute(
        prefix
            .or(default.as_deref())
            .context("No home directory. Supply --prefix PATH.")?,
    )?;
    let binary = std::env::current_exe()?;
    // Older update clients explicitly pass ~/.local.
    if is_user_prefix(&prefix) {
        return install_user(&prefix, &binary);
    }
    publish(&prefix, &binary)?;
    let exe = executable(&prefix);
    let dir = prefix.join(SKILL);
    let message = format!("Installed {}\n{}", exe.display(), skill_hint(&dir));
    Ok(json!({"message":message,"executable":exe,"skill":dir.join("SKILL.md")}))
}

fn ordinary(dir: &Path) -> Result<()> {
    ensure!(
        !dir.is_symlink() && (!dir.try_exists()? || dir.is_dir()),
        "Expected an ordinary directory at {}",
        dir.display()
    );
    #[cfg(windows)]
    if let Ok(meta) = dir.symlink_metadata() {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        ensure!(
            meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
            "Refusing redirected directory at {}",
            dir.display()
        );
    }
    Ok(())
}

fn lock(prefix: &Path) -> Result<fs::File> {
    #[cfg(windows)]
    {
        crate::toolchain::lock(&prefix.join(".mud-install.lock"))
    }
    #[cfg(unix)]
    {
        let dir = fs::File::open(prefix)?;
        dir.lock()?;
        Ok(dir)
    }
}

// Compare fixed directories with the receipt. Never follow a path supplied
// by the receipt, and refuse to replace even an empty unmanaged directory.
fn verify_files(prefix: &Path) -> Result<()> {
    let exe = executable(prefix);
    let skill = prefix.join(SKILL);
    let docs = prefix.join(DOCS);
    for dir in [
        &prefix.join("share"),
        docs.parent().unwrap(),
        &docs,
        skill.parent().unwrap(),
        &skill,
    ] {
        ordinary(dir)?;
    }
    let mut previous = BTreeMap::<String, String>::new();
    if docs.is_dir() {
        let mark = docs.join(MARK);
        ensure!(
            !mark.is_symlink() && mark.is_file(),
            "Unrecognized MUD directory at {}",
            docs.display()
        );
        previous = serde_json::from_slice(&fs::read(mark)?).context("Invalid MUD receipt")?;
        ensure!(previous.contains_key("mud"), "Invalid MUD receipt");
        verify_directory(&docs, "", &mut previous)?;
    }
    if skill != docs && skill.exists() {
        ensure!(
            previous.contains_key("skills/mud/SKILL.md"),
            "Unrecognized skill directory at {}",
            skill.display()
        );
        verify_directory(&skill, "skills/mud/", &mut previous)?;
    }
    let binary = previous.remove("mud");
    ensure!(
        previous.is_empty(),
        "Missing managed MUD file in {}",
        prefix.display()
    );
    ensure!(
        !exe.is_symlink()
            && (!exe.try_exists()? || (exe.is_file() && binary == Some(checksum(&exe)?))),
        "Another executable already exists at {}. Choose a fresh --prefix.",
        exe.display()
    );
    Ok(())
}

fn verify_directory(
    dir: &Path,
    base: &str,
    remaining: &mut BTreeMap<String, String>,
) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let name = path
            .file_name()
            .unwrap()
            .to_str()
            .context("Invalid skill filename")?;
        if base.is_empty() && name == MARK {
            continue;
        }
        if base == "skills/mud/" && name == "references" {
            ordinary(&path)?;
            verify_directory(&path, "skills/mud/references/", remaining)?;
            continue;
        }
        let key = format!("{base}{name}");
        ensure!(
            key != "mud"
                && !path.is_symlink()
                && path.is_file()
                && remaining.remove(&key) == Some(checksum(&path)?),
            "Unrecognized or locally changed skill file {}",
            path.display()
        );
    }
    Ok(())
}

fn stage(binary: &Path, prefix: &Path) -> Result<()> {
    let exe = executable(prefix);
    let docs = prefix.join(DOCS);
    let skill = prefix.join(SKILL);
    fs::create_dir_all(exe.parent().unwrap())?;
    fs::create_dir_all(&docs)?;
    fs::create_dir_all(skill.join("references"))?;
    fs::copy(binary, &exe)?;
    let license = include_str!("../LICENSE");
    fs::write(docs.join("LICENSE"), license)?;
    let mut files = BTreeMap::from([
        ("mud".to_owned(), checksum(&exe)?),
        ("LICENSE".to_owned(), sha(license.as_bytes())),
    ]);
    for (name, body) in find::REFERENCES
        .iter()
        .copied()
        .chain([("SKILL.md", include_str!("../skills/mud/SKILL.md"))])
    {
        fs::write(skill.join(name), body)?;
        files.insert(format!("{SKILL}/{name}"), sha(body.as_bytes()));
    }
    fs::write(docs.join(MARK), serde_json::to_vec(&files)?)?;
    Ok(())
}

fn self_check(prefix: &Path) -> Result<()> {
    let out = Command::new(executable(prefix))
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
}

fn verify_release(dir: &Path) -> Result<()> {
    let docs = dir.join(SKILL);
    for path in [dir, &dir.join("bin"), &dir.join("skills"), &docs] {
        ordinary(path)?;
    }
    let exe = executable(dir);
    ensure!(
        exe.is_file() && docs.join("SKILL.md").is_file(),
        "Incomplete MUD version at {}",
        dir.display()
    );
    verify_files(dir)
}

fn prepare_version(versions: &Path, binary: &Path) -> Result<PathBuf> {
    // A rebuilt release or development build may have the same display version.
    let build = env!("MUD_BUILD_VERSION");
    let digest = checksum(binary)?;
    let mut dest = versions.join(build);
    ordinary(&dest)?;
    if build.contains('+') || dest.exists() && checksum(&executable(&dest))? != digest {
        dest = versions.join(format!("{build}-{}", &digest[..12]));
    }
    ordinary(&dest)?;
    if dest.exists() {
        verify_release(&dest)?;
        ensure!(
            checksum(&executable(&dest))? == digest,
            "Conflicting MUD release"
        );
        self_check(&dest)?;
    } else {
        let work = tempfile::tempdir_in(versions)?;
        let dir = work.path();
        stage(binary, dir)?;
        self_check(dir)?;
        fs::rename(dir, &dest)?;
    }
    Ok(dest)
}

fn active_version(root: &Path) -> Result<Option<PathBuf>> {
    let current = root.join("current");
    if !current.is_symlink() && !current.try_exists()? {
        return Ok(None);
    }
    #[cfg(unix)]
    ensure!(current.is_symlink(), "Expected a MUD current link");
    #[cfg(windows)]
    ensure!(
        junction::exists(&current)?,
        "Expected a MUD current junction"
    );
    let active = current.canonicalize()?;
    ensure!(
        active.parent() == Some(root.join("versions").canonicalize()?.as_path()),
        "Unrecognized MUD current target"
    );
    verify_release(&active)?;
    Ok(Some(active))
}

#[cfg(unix)]
fn activate(root: &Path, version: &Path, launcher: &Path) -> Result<()> {
    use std::os::unix::fs::symlink;
    let work = tempfile::tempdir_in(root)?;
    let link = work.path().join("current");
    symlink(version.strip_prefix(root)?, &link)?;
    let current = root.join("current");
    let target = executable(&current);
    let new_launcher = work.path().join("mud");
    if !launcher.is_symlink() {
        symlink(&target, &new_launcher)?;
    }
    // On updates, only the current link changes. Readers always see a
    // complete binary and its matching skill through the stable launcher.
    fs::rename(link, current)?;
    if new_launcher.is_symlink() {
        fs::rename(new_launcher, launcher)?;
    }
    Ok(())
}

#[cfg(windows)]
fn activate(root: &Path, version: &Path, launcher: &Path) -> Result<()> {
    // NTFS junctions and hard links need no developer mode or admin rights.
    let work = tempfile::tempdir_in(root)?;
    let current = root.join("current");
    let previous = work.path().join("previous");
    let next = work.path().join("next");
    let new_launcher = work.path().join("mud.exe");
    fs::hard_link(executable(version), &new_launcher)?;
    junction::create(version, &next)?;
    if current.exists() {
        fs::rename(&current, &previous)?;
    }
    if let Err(err) = fs::rename(&next, &current).and_then(|_| fs::rename(new_launcher, launcher)) {
        if current.exists() {
            fs::rename(&current, &next)?;
        }
        if previous.exists() {
            fs::rename(&previous, current).with_context(|| {
                format!(
                    "Could not restore the previous junction in {}",
                    work.keep().display()
                )
            })?;
        }
        return Err(err.into());
    }
    // The temporary directory owns the old junction, if there was one.
    Ok(())
}

fn install_user(prefix: &Path, binary: &Path) -> Result<Value> {
    let root = prefix.join(DATA);
    let versions = root.join("versions");
    let launcher = executable(prefix);
    let current = root.join("current");
    for path in [
        prefix,
        &prefix.join("share"),
        &root,
        &versions,
        launcher.parent().unwrap(),
    ] {
        ordinary(path)?;
    }
    fs::create_dir_all(&root)?;
    let _guard = lock(&root)?;
    let active = active_version(&root)?;
    #[cfg(unix)]
    let linked = launcher.is_symlink() && fs::read_link(&launcher)? == executable(&current);
    #[cfg(windows)]
    let linked = active.is_some()
        && !launcher.is_symlink()
        && launcher.is_file()
        && checksum(&launcher)? == checksum(&executable(&current))?;
    ensure!(
        linked || !launcher.try_exists()?,
        "Another launcher exists at {}",
        launcher.display()
    );
    fs::create_dir_all(&versions)?;
    fs::create_dir_all(launcher.parent().unwrap())?;
    let version = prepare_version(&versions, binary)?;
    if !linked || active.as_deref() != Some(version.canonicalize()?.as_path()) {
        activate(&root, &version, &launcher)?;
    }
    let dir = current.join(SKILL);
    let message = format!(
        "Installed MUD {} in {}\nCommand {}\n{}",
        env!("MUD_BUILD_VERSION"),
        version.display(),
        launcher.display(),
        skill_hint(&dir)
    );
    Ok(
        json!({"message":message,"executable":launcher,"skill":dir.join("SKILL.md"),"root":root,"version_dir":version}),
    )
}

fn restore(backup: Vec<(PathBuf, PathBuf)>) -> Result<()> {
    for (from, to) in backup.into_iter().rev() {
        fs::rename(&from, to).with_context(|| {
            format!(
                "Could not restore the previous installation from {}",
                from.display()
            )
        })?;
    }
    Ok(())
}

fn publish(prefix: &Path, binary: &Path) -> Result<()> {
    let exe = executable(prefix);
    ordinary(prefix)?;
    ordinary(exe.parent().unwrap())?;
    fs::create_dir_all(prefix)?;
    let _guard = lock(prefix)?;
    verify_files(prefix)?;
    let work = tempfile::Builder::new()
        .prefix(".install-mud-")
        .tempdir_in(prefix)?;
    let temp = work.path();
    let staged = temp.join("kit");
    stage(binary, &staged)?;
    let mut rollback: Vec<(PathBuf, PathBuf)> = vec![];
    let result = (|| -> Result<()> {
        for (name, dest) in [
            ("skill", prefix.join(SKILL)),
            ("docs", prefix.join(DOCS)),
            ("mud", exe),
        ] {
            fs::create_dir_all(dest.parent().unwrap())?;
            if dest.try_exists()? {
                let old = temp.join(format!("old-{name}"));
                fs::rename(&dest, &old)?;
                rollback.push((old, dest.clone()));
            }
            let source = staged.join(dest.strip_prefix(prefix)?);
            fs::rename(&source, &dest)?;
            rollback.push((dest, source));
        }
        self_check(prefix)
    })();
    if result.is_err()
        && let Err(error) = restore(rollback)
    {
        anyhow::bail!(
            "Rollback failed ({error}). Previous files kept in {}",
            work.keep().display()
        )
    }
    result
}

#[cfg(all(unix, test))]
mod tests {
    use super::*;
    #[test]
    fn checked_versions_switch_together_and_bad_builds_leave_the_active_one_alone() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir().unwrap();
        let prefix = home.path().join(".local");
        let root = prefix.join(DATA);
        let launcher = executable(&prefix);
        let good = home.path().join("candidate");
        let write_candidate = |label: &str| {
            fs::write(
                &good,
                format!("#!/bin/sh\n# {label}\necho '{{\"ok\":true,\"lsp\":true}}'\n"),
            )
            .unwrap();
            fs::set_permissions(&good, fs::Permissions::from_mode(0o755)).unwrap();
        };
        write_candidate("one");
        install_user(&prefix, &good).unwrap();
        let first = launcher.canonicalize().unwrap();
        assert_eq!(
            managed_prefix(&first).unwrap(),
            prefix.canonicalize().unwrap()
        );
        assert_eq!(
            managed_prefix(&launcher).unwrap(),
            prefix.canonicalize().unwrap()
        );
        assert!(!home.path().join(".agents").exists());
        assert!(install_user(&prefix, Path::new("/usr/bin/false")).is_err());
        assert_eq!(first, launcher.canonicalize().unwrap());
        write_candidate("two");
        install_user(&prefix, &good).unwrap();
        let second = launcher.canonicalize().unwrap();
        assert_ne!(first, second);
        assert_eq!(
            managed_prefix(&launcher).unwrap(),
            prefix.canonicalize().unwrap()
        );
        assert!(first.exists() && managed_prefix(&first).is_err());
        assert_eq!(
            managed_prefix(&second).unwrap(),
            prefix.canonicalize().unwrap()
        );
        assert_eq!(fs::read(&launcher).unwrap(), fs::read(&good).unwrap());
        let path = root.join("current/skills/mud/SKILL.md");
        fs::write(&path, "personal copy").unwrap();
        assert!(install_user(&prefix, &good).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "personal copy");
    }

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
        assert_eq!(
            managed_prefix(&exe).unwrap(),
            prefix.canonicalize().unwrap()
        );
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
        assert!(prefix.join("skills/mud/SKILL.md").exists());
    }
}
