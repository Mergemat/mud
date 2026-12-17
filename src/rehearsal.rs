//! Repeatable, offline exercises of a packaged native editor.
use crate::{
    audio::{self, Audio},
    compiler::Compiled,
    product,
    sdk::{self, Resources},
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const RATE: u32 = 48000;

#[derive(clap::Args)]
pub struct Rehearsal {
    /// Directory containing the built VST3
    #[arg(long, default_value = "dist")]
    pub out: PathBuf,
    /// New directory for numbered frames, audio.wav and manifest.json
    #[arg(long, value_name = "DIR")]
    pub capture: PathBuf,
    /// First screenshot time in seconds, including the audio warmup
    #[arg(long, default_value_t = 0.2)]
    pub at: f64,
    /// Capture a sequence this many seconds long (zero takes one screenshot)
    #[arg(long, default_value_t = 0.)]
    pub duration: f64,
    #[arg(long, default_value_t = 30)]
    pub fps: u32,
    /// Output dimensions, e.g. 900x560 (default panel size)
    #[arg(long, value_name = "WxH")]
    pub size: Option<String>,
    /// Initial setting in parameter units, repeatable
    #[arg(long, value_name = "ID=VALUE")]
    pub set: Vec<String>,
    /// Mono or stereo WAV, padded with silence at the end
    #[arg(long, conflicts_with = "signal")]
    pub input: Option<PathBuf>,
    /// Generated signal, e.g. demo (default), sine, noise or silence
    #[arg(long)]
    pub signal: Option<String>,
    #[arg(long, default_value_t = 1000.)]
    pub hz: f64,
    /// Linear generator amplitude
    #[arg(long, default_value_t = 0.4)]
    pub level: f32,
    #[arg(long, default_value_t = 120., value_parser=audio::tempo_value)]
    pub bpm: f64,
    /// Timed JSON actions in absolute audio seconds
    #[arg(long, value_name = "FILE.json")]
    pub script: Option<PathBuf>,
    /// Compare all frames to a previous run
    #[arg(long, value_name = "DIR")]
    pub baseline: Option<PathBuf>,
    /// Maximum allowed difference per color channel
    #[arg(long, default_value_t = 0)]
    pub tolerance: u8,
}

pub fn run(c: &Compiled, o: &Rehearsal, vendor: &str) -> Result<Value> {
    ensure!(
        cfg!(target_os = "macos"),
        "the rehearsal host requires macOS"
    );
    let scene = c.scene.as_ref().context("rehearse needs a native editor")?;
    ensure!(!o.capture.exists(), "--capture requires a new directory");
    ensure!((1..=120).contains(&o.fps), "--fps must be 1..120");
    ensure!(
        (0.0..=120.).contains(&o.at) && (0.0..=120.).contains(&o.duration),
        "--at and --duration must be 0..120 seconds"
    );
    let (width, height) = if let Some(size) = &o.size {
        let (w, h) = size
            .split_once('x')
            .context("--size expects WIDTHxHEIGHT")?;
        (w.parse::<u32>()?, h.parse::<u32>()?)
    } else {
        (
            scene["width"].as_f64().unwrap_or_default() as u32,
            scene["height"].as_f64().unwrap_or_default() as u32,
        )
    };
    ensure!(
        (1..=8192).contains(&width) && (1..=8192).contains(&height) && width * height <= 16_777_216,
        "invalid screenshot size (max 8192 per side, 16 megapixels)"
    );
    let start = audio::nearest_frame(o.at, RATE);
    let duration = if o.duration > 0. {
        audio::num_frames(o.duration, RATE)?
    } else {
        0
    };
    let count = (duration * o.fps as usize).div_ceil(RATE as usize).max(1);
    let end = start + duration;
    let events = timeline(c, o, end)?;
    let settings = audio::settings(c, &o.set)?;
    let mut signal = input(o, end.max(1))?;
    let work = tempfile::tempdir()?;
    product::emit(c, work.path(), vendor)?;
    let input = work.path().join("input.wav");
    signal.write(&input)?;
    let parent = audio::parent_dir(&o.capture);
    fs::create_dir_all(parent)?;
    let staging = tempfile::tempdir_in(parent)?;
    let dir = staging.path().canonicalize()?;
    let request = json!({"width":width,"height":height,"frames":count,"fps":o.fps,
        "start":start,"end":end,"input":input.canonicalize()?,"dir":dir,
        "settings":settings,"events":events});
    let job = work.path().join("rehearsal.json");
    fs::write(&job, serde_json::to_vec(&request)?)?;
    let resources = Resources::stage(sdk::VALIDATE)?;
    let output = product::command_output(
        Command::new("python3")
            .arg("-B")
            .arg(resources.file("host/check.py"))
            .env("MUD_TOOLS_DIR", sdk::toolchain()?)
            .arg("--metadata")
            .arg(work.path().join("metadata.json"))
            .arg("--out")
            .arg(
                o.out
                    .canonicalize()
                    .context("missing product directory, build first")?,
            )
            .arg("--bpm")
            .arg(o.bpm.to_string())
            .arg("--rehearsal")
            .arg(job),
    )?;
    let mut report: Value = serde_json::from_slice(&output.stdout)?;
    ensure!(report["ok"] == true, "native rehearsal did not finish");
    let shaders = scene["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["type"] == "Shader")
        .count();
    if shaders > 0 {
        let expected = shaders * count;
        ensure!(
            report["scene"]["metal_draws"].as_u64() == Some(expected as u64),
            "could not verify all Metal draws, rebuild the plugin with --build"
        );
        report["metal_draws"] = json!(expected);
    }
    let raw = dir.join("output.f32");
    let pcm = fs::read(&raw)?;
    let offset = if duration == 0 { 0 } else { start };
    ensure!(
        pcm.len() == signal.frames() * 8,
        "incomplete output from the native processor"
    );
    let side_bytes = signal.frames() * 4;
    for (data, bytes) in [&mut signal.left, &mut signal.right]
        .into_iter()
        .zip(pcm.chunks_exact(side_bytes))
    {
        data.clear();
        for sample in bytes[offset * 4..].as_chunks::<4>().0 {
            data.push(f32::from_le_bytes(*sample));
        }
    }
    signal.write(&dir.join("audio.wav"))?;
    fs::remove_file(raw)?;
    report["capture"] = json!(o.capture);
    report["name"] = json!(c.name);
    report["at"] = json!(start as f64 / RATE as f64);
    report["duration"] = json!(duration as f64 / RATE as f64);
    report["rate"] = json!(RATE);
    report["fps"] = json!(o.fps);
    report["frames"] = json!(count);
    report["width"] = json!(width);
    report["height"] = json!(height);
    if let Some(base) = &o.baseline {
        let diff = compare(&dir, base, count, o.tolerance)?;
        report["ok"] = json!(diff["changed_pixels"] == 0);
        report["comparison"] = diff;
    }
    report["events"] = json!(events);
    report["initial"] = json!(
        c.params
            .iter()
            .zip(&settings)
            .map(|(p, v)| (&p.id, v))
            .collect::<std::collections::BTreeMap<_, _>>()
    );
    report["audio"] = json!({"bpm":o.bpm, "input":o.input, "signal":o.input.is_none().then_some(o.signal.as_deref().unwrap_or("demo")), "hz":o.hz, "level":o.level});
    fs::write(
        dir.join("manifest.json"),
        serde_json::to_vec_pretty(&report)?,
    )?;
    ensure!(!o.capture.exists(), "capture directory already exists");
    fs::rename(&dir, &o.capture)?;
    ensure!(
        report["ok"] == true,
        "visual regression: {} changed pixels, see {}",
        report["comparison"]["changed_pixels"],
        o.capture.join("manifest.json").display()
    );
    for field in ["events", "trace", "scene", "initial", "audio"] {
        report.as_object_mut().unwrap().remove(field);
    }
    Ok(report)
}

fn input(o: &Rehearsal, frames: usize) -> Result<Audio> {
    let seconds = frames as f64 / f64::from(RATE);
    if let Some(path) = &o.input {
        let (mut audio, region) =
            Audio::read_region(path, 0., Some(seconds.max(0.001)), |rate, _| {
                (0, if rate == RATE { 0 } else { 1024 })
            })?;
        if audio.rate != RATE {
            audio = crate::listening::clip::convert(&audio, region, RATE)?;
        }
        audio.left.resize(frames, 0.);
        audio.right.resize(frames, 0.);
        Ok(audio)
    } else {
        Audio::generate(
            o.signal.as_deref().unwrap_or("demo"),
            seconds,
            RATE,
            o.hz,
            o.level,
            1,
        )
    }
}

fn timeline(c: &Compiled, o: &Rehearsal, end: usize) -> Result<Vec<Value>> {
    let Some(script) = &o.script else {
        return Ok(Vec::new());
    };
    let events: Vec<Value> = serde_json::from_slice(&fs::read(script)?)?;
    let mut output = Vec::new();
    for (n, event) in events.iter().enumerate() {
        add_action(c, event, end, &mut output)
            .with_context(|| format!("action {} in {}", n + 1, script.display()))?;
        ensure!(
            output.len() <= 32_768,
            "too many script events (limit 32768 after interpolation)"
        );
    }
    output.sort_by_key(|e| e["sample"].as_u64().unwrap());
    let mut held = false;
    for e in &output {
        if e["type"] == "down" {
            ensure!(!held, "overlapping pointer gestures");
            held = true;
        } else if e["type"] == "up" {
            ensure!(held, "up without down");
            held = false;
        }
    }
    ensure!(!held, "unclosed pointer gesture");
    Ok(output)
}

fn add_action(c: &Compiled, event: &Value, end: usize, out: &mut Vec<Value>) -> Result<()> {
    let fields = event.as_object().context("expected an object")?;
    let kind = event["type"].as_str().context("missing action type")?;
    let number = |id: &str, fallback: f64| -> Result<f64> {
        let Some(x) = fields.get(id) else {
            return Ok(fallback);
        };
        let n = x
            .as_f64()
            .with_context(|| format!("expected a number for {id}"))?;
        ensure!((-1e6..=1e6).contains(&n), "{id} out of range");
        Ok(n)
    };
    let at = number("at", 0.)?;
    let sample = audio::nearest_frame(at.max(0.), RATE);
    ensure!(
        at >= 0. && sample <= end,
        "action at {at}s outside the audio timeline"
    );
    let mut e = event.clone();
    let allowed = match kind {
        "expect" => "id value tolerance",
        "set" => "id value",
        "down" | "click" => "x y target shift alt right clicks",
        "move" | "up" => "x y target shift alt",
        "drag" => "x y target shift alt right dx dy duration",
        "scroll" => "x y target shift alt dx dy",
        "key" => "key x y target shift alt",
        _ => anyhow::bail!("unknown action {kind}"),
    };
    for field in fields.keys() {
        ensure!(
            field == "at" || field == "type" || allowed.split_whitespace().any(|x| x == field),
            "unexpected {field} in {kind}"
        );
    }
    e["sample"] = json!(sample);
    if matches!(kind, "set" | "expect") {
        let id = e["id"].as_str().context("expected parameter id")?;
        let raw = e["value"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| e["value"].to_string());
        let (index, value) = audio::assignment(c, &format!("{id}={raw}"))?;
        e["value"] = json!(value);
        e["index"] = json!(index);
        if kind == "expect" {
            let tolerance = number("tolerance", 0.0001)?;
            ensure!(tolerance >= 0., "negative tolerance");
            e["tolerance"] = json!(tolerance);
        }
        out.push(e);
        return Ok(());
    }
    for key in ["shift", "alt", "right"] {
        ensure!(
            !fields.contains_key(key) || e[key].is_boolean(),
            "{key} must be a boolean"
        );
    }
    if fields.contains_key("target") {
        ensure!(
            e["target"].as_str().is_some_and(|id| !id.is_empty())
                && !fields.contains_key("x")
                && !fields.contains_key("y"),
            "target must name a control and excludes x and y"
        );
    } else if kind != "key" || fields.contains_key("x") || fields.contains_key("y") {
        ensure!(
            fields.contains_key("x") && fields.contains_key("y"),
            "provide x and y or target"
        );
        number("x", 0.)?;
        number("y", 0.)?;
    }
    if fields.contains_key("clicks") {
        ensure!(
            matches!(e["clicks"].as_u64(), Some(1 | 2)),
            "clicks must be 1 or 2"
        );
    }
    if kind == "key" {
        let name = e["key"].as_str().context("missing key name")?;
        let key = match name.to_ascii_lowercase().as_str() {
            "right" | "left" | "up" | "down" => format!("cursor {name}"),
            "space" => "spacebar".into(),
            "enter" => "return".into(),
            "esc" => "escape".into(),
            _ => name.to_string(),
        };
        ensure!(!key.is_empty(), "empty key");
        e["key"] = json!(key);
    }
    if matches!(kind, "drag" | "scroll") {
        ensure!(
            fields.contains_key("dx") || fields.contains_key("dy"),
            "provide dx or dy"
        );
        let dx = number("dx", 0.)?;
        let dy = number("dy", 0.)?;
        if kind == "drag" {
            let duration = number("duration", 0.2)?;
            let finish = audio::nearest_frame((at + duration).max(0.), RATE);
            ensure!(
                duration >= 0. && finish <= end,
                "drag extends outside the timeline"
            );
            let steps = ((finish - sample) * 60).div_ceil(RATE as usize).max(1);
            e["type"] = json!("down");
            out.push(e.clone());
            for i in 1..=steps {
                let t = i as f64 / steps as f64;
                e["sample"] = json!(sample + ((finish - sample) * i + steps / 2) / steps);
                e["dx"] = json!(dx * t);
                e["dy"] = json!(dy * t);
                e["type"] = json!("move");
                out.push(e.clone());
            }
            e["type"] = json!("up");
        }
    } else if kind == "click" {
        e["type"] = json!("down");
        out.push(e.clone());
        e["type"] = json!("up");
    }
    out.push(e);
    Ok(())
}

fn compare(dir: &Path, baseline: &Path, count: usize, tolerance: u8) -> Result<Value> {
    use resvg::tiny_skia::Pixmap;
    let mut changed = 0_u64;
    let mut peak = 0;
    let mut first = None;
    let mut failed = 0;
    for frame in 0..count {
        let name = format!("{frame:06}.png");
        let mut actual = Pixmap::load_png(dir.join(&name))?;
        let reference = Pixmap::load_png(baseline.join(&name))
            .with_context(|| format!("reading baseline {name}"))?;
        ensure!(
            actual.width() == reference.width() && actual.height() == reference.height(),
            "different dimensions for baseline {name}"
        );
        let before = changed;
        for (a, b) in actual
            .data_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(reference.data().as_chunks::<4>().0)
        {
            let delta = a.iter().zip(b).map(|(x, y)| x.abs_diff(*y)).max().unwrap();
            peak = peak.max(delta);
            if delta > tolerance {
                changed += 1;
                a.copy_from_slice(&[255, 40, 80, 255]);
            } else {
                for v in &mut a[..3] {
                    *v /= 4;
                }
            }
        }
        if before != changed {
            failed += 1;
            if first.is_none() {
                actual.save_png(dir.join("difference.png"))?;
                first = Some(name);
            }
        }
    }
    Ok(
        json!({"first_difference":first,"failed_frames":failed,"changed_pixels":changed,
        "max_delta":peak,"tolerance":tolerance}),
    )
}
