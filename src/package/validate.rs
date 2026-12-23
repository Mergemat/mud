use super::*;
use crate::sdk;

fn probe(
    t: &Tools,
    editor: bool,
    arch: &str,
    config: crate::toolchain::Build,
) -> Result<(PathBuf, bool)> {
    let mut key = blake3::Hasher::new();
    key.update(cache::signature(t)?.as_bytes())
        .update(&[editor as u8])
        .update(arch.as_bytes());
    for (_, bytes) in sdk::VALIDATE {
        key.update(bytes);
    }
    let cache = t.root.join("mud-validator");
    fs::create_dir_all(&cache)?;
    let dest = cache.join(format!("probe-{}", &key.finalize().to_hex()[..24]));
    let _guard = lock(&dest.with_extension("lock"))?;
    if dest.is_file() {
        return Ok((dest, false));
    }
    let resources = Resources::stage(sdk::VALIDATE)?;
    let temp = tempfile::tempdir_in(&cache)?;
    let build = temp.path().join("probe");
    config.stage(format_args!(
        "Building {arch} validation host with up to {} jobs",
        config.jobs
    ));
    let log = Log::new(dest.with_extension("log"), config)?;
    log.configure(
        t,
        &resources.file("host/validate"),
        &build,
        &[
            format!("-DJUCE_DIR={}", t.juce.display()),
            format!("-DCMAKE_OSX_ARCHITECTURES={arch}"),
            format!("-DMUD_PROBE_EDITOR={}", u8::from(editor)),
        ],
    )?;
    log.run(t.command()?.arg("--build").arg(&build))?;
    fs::rename(build.join("mud-probe"), &dest)?;
    Ok((dest, true))
}
fn product(
    bundle: &Path,
    job: &mut Value,
    identity: &Value,
    editor: bool,
    arch: &str,
) -> Result<()> {
    let name = job["name"].as_str().unwrap().to_owned();
    let code = job["code"].as_str().unwrap().to_owned();
    let exe = bundle.join("Contents/MacOS").join(&name);
    ensure!(
        !bundle.is_symlink() && exe.is_file() && !exe.is_symlink(),
        "Missing packaged {}",
        bundle.display()
    );
    command_output(
        Command::new("/usr/bin/codesign")
            .args(["--verify", "--strict"])
            .arg(bundle),
    )
    .context("Plugin failed signature verification")?;
    let saved: Value =
        serde_json::from_slice(&fs::read(bundle.join(RECEIPT)).context("Missing build receipt")?)?;
    for (field, label) in [
        ("version", "receipt"),
        ("plugin_version", "plugin version"),
        ("vendor", "vendor"),
        ("kernel_hash", "DSP"),
        ("editor_hash", "editor"),
        ("kernel_sha256", "DSP"),
        ("plugin_sha256", "parameters or editor"),
    ] {
        ensure!(
            identity[field] != Value::Null && saved[field] == identity[field],
            "Stale {label} in {}. Rebuild the effect.",
            bundle.display()
        );
    }
    let info = verify_vendor(
        bundle,
        &name,
        job["vendor"].as_str().unwrap(),
        &code,
        identity["plugin_version"]
            .as_str()
            .context("Missing plugin version")?,
    )?;
    job["binary"] = json!(exe);
    let exports = if bundle.extension().unwrap() == "component" {
        let (category, kind) = match job["kind"].as_str() {
            Some("instrument") => ("Synths", "aumu"),
            Some("generator") => ("Generators", "augn"),
            _ if job["midi"] == true => ("Effects", "aumf"),
            _ => ("Effects", "aufx"),
        };
        let component = &info["AudioComponents"][0];
        let factory = format!("MudA{code}AUFactory");
        ensure!(
            component["type"] == kind
                && component["subtype"] == code
                && component["manufacturer"] == "MudA"
                && component["factoryFunction"] == factory,
            "Wrong AU identity or factory"
        );
        job["target"] = json!(format!("AudioUnit:{category}/{kind},{code},MudA"));
        job["version"] = component["version"].clone();
        job["factory"] = json!(factory);
        vec![format!("_{factory}")]
    } else {
        job["target"] = json!(bundle);
        vec![
            "_GetPluginFactory".into(),
            "_bundleEntry".into(),
            "_bundleExit".into(),
        ]
    };
    if editor {
        let result = command_output(
            Command::new("/usr/bin/nm")
                .args(["-arch", arch, "-gUj"])
                .arg(&exe),
        )?;
        let mut actual = std::str::from_utf8(&result.stdout)?
            .lines()
            .collect::<Vec<_>>();
        actual.sort();
        ensure!(
            actual == exports,
            "Unexpected plugin exports. Rebuild the effect."
        );
    }
    Ok(())
}
pub fn validate(
    dir: &Path,
    out: &Path,
    bpm: f64,
    capture: Option<&Path>,
    rehearsal: Option<Value>,
    arch: Option<&str>,
    config: crate::toolchain::Build,
) -> Result<Value> {
    let started = Instant::now();
    let dir = dir.canonicalize()?;
    let out = out
        .canonicalize()
        .context("Missing product directory, build first")?;
    let meta: Value = serde_json::from_slice(&fs::read(dir.join("metadata.json"))?)?;
    let name = meta["name"].as_str().context("Missing name")?;
    let identity = receipt(&dir, &meta)?;
    let mut job = json!({"bpm":bpm});
    for k in [
        "name",
        "code",
        "vendor",
        "params",
        "midi",
        "midi_output",
        "kind",
        "presets",
        "sidechains",
        "stems",
        "latency_samples",
        "editor_kind",
        "scene",
    ] {
        job[k] = meta[k].clone();
    }
    let offline = rehearsal.is_some();
    if let Some(req) = rehearsal {
        job["rehearsal"] = req;
    }
    for (field, file) in [
        ("input", "in.wav"),
        ("reference", "reference.wav"),
        ("editor_reference", "editor.wav"),
        ("ports_reference", "ports.wav"),
        ("sample_reference", "sample-ref.wav"),
        ("sample_file", "clip.wav"),
        ("offline_reference", "offline.wav"),
        ("capture_input", "capture.wav"),
    ] {
        let path = dir.join(file);
        if path.is_file() {
            job[field] = json!(path);
        }
    }
    if job.get("ports_reference").is_some() && job["midi_output"] == true {
        job["expected_midi"] = serde_json::from_slice(&fs::read(dir.join("midi.json"))?)?;
    }
    if job.get("ports_reference").is_some() && job["midi"] == true {
        let phrase = crate::audio::performance::phrase(24000)
            .into_iter()
            .map(|(at, event)| {
                let crate::audio::Change::Midi(key, value) = event else {
                    unreachable!()
                };
                json!([at, key, (value * 127.).round() as u8])
            })
            .collect();
        job["notes"] = Value::Array(phrase);
    }
    let editor = offline || job.get("editor_reference").is_some();
    let t = Tools::setup(config.progress)?;
    let arch = arch.unwrap_or(if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x86_64"
    });
    let (exe, built) = probe(&t, editor, arch, config)?;
    let _lock = export_lock(&t, &out, name)?;
    let run_format = |format: &str, ext: &str| -> Result<Value> {
        config.stage(format_args!("Validating {name} {format} on {arch}"));
        let mut spec = job.clone();
        product(
            &out.join(format!("{name}.{ext}")),
            &mut spec,
            &identity,
            editor,
            arch,
        )?;
        if let Some(path) = capture {
            spec["capture"] = json!(path.canonicalize()?.join(format!("{format}.png")));
        }
        let start = Instant::now();
        let mut bytes = serde_json::to_vec(&spec)?;
        bytes.push(b'\n');
        let timeout = 45 + spec["rehearsal"]["frames"].as_u64().unwrap_or(0);
        let result = request(
            Command::new(&exe).env("MUD_PRIVATE_REHEARSAL", if offline { "1" } else { "0" }),
            &bytes,
            timeout,
        )?;
        ensure!(
            result.status.success(),
            "{format} host failed ({}): {}",
            result.status,
            String::from_utf8_lossy(&result.stderr)
                .lines()
                .next_back()
                .unwrap_or_default()
                .chars()
                .take(500)
                .collect::<String>()
        );
        let mut data: Value =
            serde_json::from_slice(&result.stdout).context("invalid host response")?;
        ensure!(data["ok"] == true, "{format} host failed");
        data["receipt"] = json!(true);
        data["elapsed_ms"] = json!(start.elapsed().as_secs_f64() * 1000.);
        Ok(data)
    };
    if offline {
        return run_format("vst3", "vst3");
    }
    let mut report = json!({"architecture":arch,"name":name,"code":meta["code"],"bpm":bpm,"latency_samples":meta["latency_samples"],"rate":48000,"block":128,"frames":24000,"parameters":meta["params"].as_array().unwrap().len(),"reference":true,"compiled_probe":built,"ok":true});
    for (format, ext) in [("vst3", "vst3"), ("au", "component")] {
        report[format] = run_format(format, ext)?;
    }
    report["seconds"] = json!(started.elapsed().as_secs_f64());
    Ok(report)
}
