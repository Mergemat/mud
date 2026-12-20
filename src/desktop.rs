//! A desktop build runs on native runners in the plugin owner's repository.
//! Only the ref, commit and repo-relative entry path cross the dispatch boundary.
use crate::{product::command_output, toolchain::checksum};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub const WORKFLOW: &str = ".github/workflows/mud-build.yml";
const TARGETS: [&str; 4] = ["macos-universal", "linux-x64", "linux-arm64", "windows-x64"];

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

pub fn build(file: &Path, out: &Path, name: &str) -> Result<Value> {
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
        "Commit your plugin changes and push before using --all. CI builds a Git commit."
    );
    let branch = read(git().args(["symbolic-ref", "--short", "HEAD"]))
        .context("--all needs a pushed branch")?;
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
        "Push the current commit on {branch} before using --all"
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
