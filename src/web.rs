//! Offline WebAudio player. Compile the exact plugin header with the pinned WASI SDK.
use crate::{
    audio::{Audio, MAX_FRAMES, parent_dir},
    product::command_output,
    sdk::{self, Resources},
    toolchain::{sha, wasi},
};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    process::Command,
};

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#x27;")
}
fn encode(audio: &Audio, out: &mut impl Write, hash: &mut Sha256) -> Result<()> {
    hash.update(audio.rate.to_le_bytes());
    let mut buf = Vec::with_capacity(768 * 1024);
    for (left, right) in audio.left.chunks(98304).zip(audio.right.chunks(98304)) {
        buf.clear();
        for (l, r) in left.iter().zip(right) {
            buf.extend_from_slice(&l.to_le_bytes());
            buf.extend_from_slice(&r.to_le_bytes());
        }
        let block = STANDARD.encode(&buf);
        hash.update(block.as_bytes());
        out.write_all(block.as_bytes())?;
    }
    Ok(())
}
pub fn build(
    dir: &Path,
    out: &Path,
    inputs: &[PathBuf],
    tempo: Option<f64>,
    transport: Option<&Path>,
) -> Result<()> {
    let resources = Resources::stage(sdk::WEB)?;
    let web = resources.file("web");
    let mut receipt: Value = serde_json::from_slice(&fs::read(dir.join("metadata.json"))?)?;
    receipt.as_object_mut().unwrap().retain(|key, _| {
        matches!(
            key.as_str(),
            "name" | "code" | "kernel_hash" | "editor_hash" | "params" | "latency_samples"
        )
    });
    let ids: Vec<_> = receipt["params"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| &p["id"])
        .collect();
    let count = ids.len();
    let ids = serde_json::to_string(&ids)?.replace('<', r"\u003c");
    let mut audio = Some(if let Some(path) = inputs.first() {
        Audio::read(path)?
    } else {
        Audio::generate("demo", 10., 48000, 1000., 0.5, 1)?
    });
    let mut frames = audio.as_ref().unwrap().frames();
    let rate = audio.as_ref().unwrap().rate.to_string();
    let mut names = vec!["Demo loop".to_owned()];
    if inputs.len() > 1 {
        names = inputs
            .iter()
            .map(|p| {
                p.file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
    }
    receipt["loops"] = json!(names);
    receipt["version"] = json!(1);
    let custom = if let Some(path) = transport {
        ensure!(
            path.metadata()?.len() <= 8 * 1024 * 1024,
            "transport HTML exceeds 8 MiB"
        );
        let html = fs::read_to_string(path).context("reading transport HTML")?;
        ensure!(!html.trim().is_empty(), "empty transport HTML");
        let escaped = escape(&html);
        receipt["transport_sha256"] = json!(sha(escaped.as_bytes()));
        format!(r#"<iframe id="transport" title="Playback controls" srcdoc="{escaped}"></iframe>"#)
    } else {
        String::new()
    };
    let wasm = dir.join("kernel.wasm");
    command_output(
        Command::new(wasi()?)
            .args([
                "-std=c++17",
                "-O3",
                "-DNDEBUG",
                "-fno-exceptions",
                "-fno-rtti",
                "-fno-math-errno",
                "-fno-trapping-math",
                "-ffp-contract=on",
                "-mexec-model=reactor",
                "-Wl,--strip-all",
                "-Wl,--stack-first",
                "-Wl,-z,stack-size=262144",
                "-Wl,--max-memory=268435456",
                "-I",
            ])
            .arg(dir)
            .arg(format!("-DMUD_PARAMS={count}"))
            .arg(web.join("kernel.cpp"))
            .arg("-o")
            .arg(&wasm)
            .env("TMPDIR", dir),
    )?;
    let module = fs::read(wasm)?;
    let view = escape(&fs::read_to_string(dir.join("editor.html"))?);
    receipt["wasm_sha256"] = json!(sha(&module));
    receipt["editor_sha256"] = json!(sha(view.as_bytes()));
    let temp = tempfile::NamedTempFile::new_in(parent_dir(out))?;
    let mut page = BufWriter::new(temp.as_file());
    let template = fs::read_to_string(web.join("preview.html"))?;
    let mut hash = Sha256::new();
    for (i, slot) in template.split("@@").enumerate() {
        if i % 2 == 0 {
            page.write_all(slot.as_bytes())?;
            continue;
        }
        match slot {
            "TITLE" => page.write_all(escape(receipt["name"].as_str().unwrap()).as_bytes())?,
            "EDITOR" => page.write_all(view.as_bytes())?,
            "MODULE" => page.write_all(STANDARD.encode(&module).as_bytes())?,
            "IDS" => page.write_all(ids.as_bytes())?,
            "BPM" => write!(page, "{}", tempo.unwrap_or(0.))?,
            "RATE" => page.write_all(rate.as_bytes())?,
            "TRANSPORT" => page.write_all(custom.as_bytes())?,
            "AUDIO" => encode(&audio.take().context("Missing loop")?, &mut page, &mut hash)?,
            "EXTRA" => {
                for (idx, path) in inputs.iter().enumerate().skip(1) {
                    let clip = Audio::read(path)?;
                    frames += clip.frames();
                    ensure!(
                        frames <= MAX_FRAMES,
                        "combined demo audio exceeds {MAX_FRAMES} frames, shorten the loops with mud listen"
                    );
                    write!(
                        page,
                        r#"<script id="loop{idx}" type="application/octet-stream" data-rate="{}">"#,
                        clip.rate
                    )?;
                    encode(&clip, &mut page, &mut hash)?;
                    writeln!(page, "</script>")?;
                }
            }
            "PRODUCT" => {
                receipt["audio_sha256"] = json!(format!("{:x}", hash.clone().finalize()));
                page.write_all(receipt.to_string().replace('<', r"\u003c").as_bytes())?;
            }
            "SOURCE" | "EXPORT" | "ENGINE" | "WORKLET" | "PLAYER" => {
                page.write_all(&fs::read(web.join(format!("{}.js", slot.to_lowercase())))?)?
            }
            _ => bail!("Unknown player template field {slot}"),
        }
    }
    page.flush()?;
    drop(page);
    temp.persist(out)?;
    Ok(())
}
