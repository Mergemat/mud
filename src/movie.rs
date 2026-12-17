//! Encode isolated rehearsal frames without capturing the user's desktop.
use crate::{audio, product, rehearsal::Rehearsal};
use anyhow::{Context, Result};
use std::{fs, path::Path, process::Command};

pub fn encode(o: &Rehearsal, path: &Path) -> Result<()> {
    let parent = audio::parent_dir(path);
    fs::create_dir_all(parent)?;
    let temp = tempfile::tempdir_in(parent)?;
    let script = temp.path().join("Movie.swift");
    let dest = temp.path().join("render.mov");
    fs::write(&script, include_bytes!("../host/Movie.swift"))?;
    product::command_output(
        Command::new("xcrun")
            .args(["swift", "-suppress-warnings"])
            .arg(script)
            .arg(o.capture.canonicalize()?)
            .arg(&dest),
    )
    .context("encoding movie, raw frames retained")?;
    fs::hard_link(dest, path).context("publishing movie without overwriting an existing file")?;
    Ok(())
}
