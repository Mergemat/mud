use crate::{
    audio::write_file,
    compiler::{self, Compiled},
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs,
    path::Path,
};

pub fn metadata(c: &Compiled) -> Result<Value> {
    let mut data = serde_json::to_value(c)?;
    data["param_count"] = json!(c.params.len());
    data["symbol_count"] = json!(c.symbols.as_array().unwrap().len());
    data["kernel_hash"] = json!(blake3::hash(c.header.as_bytes()).to_hex().as_str());
    Ok(data)
}
pub fn graph(c: &Compiled) -> Value {
    let entries = c
        .symbols
        .as_array()
        .unwrap()
        .iter()
        .map(|s| (s["name"].as_str().unwrap(), s["deps"].clone()))
        .collect::<BTreeMap<_, _>>();
    json!({"name":c.name,"dependencies":entries})
}
fn symbol<'a>(c: &'a Compiled, name: &str) -> Result<&'a Value> {
    c.symbols
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == name)
        .with_context(|| format!("unknown symbol {name}. Use symbols for available definitions"))
}
pub fn affected(c: &Compiled, name: &str, only_direct: bool) -> Result<Value> {
    let defs = c.symbols.as_array().unwrap();
    if !matches!(name, "channel" | "samplerate" | "bpm" | "beat" | "hasTempo")
        && !(if c.fft_size != 0 {
            matches!(
                name,
                "bin"
                    | "frequency"
                    | "resolution"
                    | "hop"
                    | "magnitude"
                    | "real"
                    | "imag"
                    | "otherMagnitude"
                    | "otherReal"
                    | "otherImag"
                    | "binMag"
                    | "binReal"
                    | "binImag"
                    | "otherBinMag"
                    | "otherBinReal"
                    | "otherBinImag"
            )
        } else {
            matches!(name, "input" | "other")
        })
    {
        symbol(c, name)?;
    }
    let mut reverse = BTreeMap::<&str, Vec<&str>>::new();
    for item in defs {
        for dep in item["deps"].as_array().unwrap() {
            reverse
                .entry(dep.as_str().unwrap())
                .or_default()
                .push(item["name"].as_str().unwrap());
        }
    }
    let mut queue = VecDeque::from([name]);
    let mut seen = BTreeSet::new();
    while let Some(next) = queue.pop_front() {
        for &v in reverse.get(next).into_iter().flatten() {
            if v != name && seen.insert(v) && !only_direct {
                queue.push_back(v);
            }
        }
    }
    Ok(json!({"symbol":name,"direct":only_direct,"dependents":seen}))
}

pub fn definition(c: &Compiled, name: &str) -> Result<Value> {
    definition_from(c, name, None, None)
}

pub fn definition_from(
    c: &Compiled,
    name: &str,
    root: Option<&Path>,
    overlay: Option<&str>,
) -> Result<Value> {
    let mut info = symbol(c, name)?.clone();
    let file = info["file"].as_str().context("missing file")?;
    let on_disk;
    let src = if let Some(text) = overlay.filter(|_| {
        file == "<memory>"
            || root
                .and_then(|r| r.canonicalize().or_else(|_| std::path::absolute(r)).ok())
                .as_deref()
                == Some(Path::new(file))
    }) {
        text
    } else {
        on_disk = fs::read_to_string(file)?;
        &on_disk
    };
    let line = info["line"].as_u64().unwrap() as usize;
    if let (Some(a), Some(b)) = (info["expr_start"].as_u64(), info["expr_end"].as_u64()) {
        info["expression"] = json!(src.get(a as usize..b as usize));
    }
    info["source"] = json!(src.lines().nth(line - 1).unwrap_or("").trim());
    Ok(info)
}

/// Replace a single expression by source span. Re-check the root with a virtual
/// overlay first. A rejected edit never reaches the file system.
pub fn edit(
    path: &Path,
    name: &str,
    expr: &str,
    apply: bool,
    expect: Option<&str>,
) -> Result<Value> {
    ensure!(
        !expr.contains([';', '{', '}', '\n', '\r']) && !expr.contains("//") && expr.len() <= 4096,
        "provide one expression with no semicolon or comment"
    );
    let c = compiler::compile(path)?;
    let sym = symbol(&c, name)?;
    let kind = sym["kind"].as_str().unwrap_or("");
    ensure!(
        matches!(kind, "let" | "observe" | "output"),
        "edit supports let, observe and output definitions"
    );
    let file = Path::new(sym["file"].as_str().context("missing file")?).canonicalize()?;
    let old = fs::read_to_string(&file)?;
    let begin = sym["expr_start"]
        .as_u64()
        .context("missing start of expression")? as usize;
    let end = sym["expr_end"]
        .as_u64()
        .context("missing end of expression")? as usize;
    let rhs = old.get(begin..end).context("outdated source location")?;
    ensure!(
        !rhs.contains("//"),
        "an edit would remove an embedded comment"
    );
    if let Some(expected) = expect {
        ensure!(
            expected == rhs.trim(),
            "edit precondition failed: expression has changed"
        );
    }
    let prior = rhs.trim();
    let mut new = old.clone();
    new.replace_range(begin..end, expr);
    let checked = compiler::compile_overlays(
        path,
        &std::collections::HashMap::from([(file.clone(), new.clone())]),
    )?;
    let affected = affected(&checked, name, false)?;
    if apply {
        ensure!(
            old == fs::read_to_string(&file)?,
            "source changed. Retry with a fresh inspection"
        );
        write_file(&file, new)?;
    }
    Ok(
        json!({"applied":apply,"file":file,"symbol":name,"before":prior,"after":expr,"affected":affected["dependents"]}),
    )
}

// macOS compares bundle IDs case-insensitively. Use all 26 × 36³ distinct
// codes without relying on filename, path, working directory or a registry.
// The random choice happens only when writing the initial source.
fn fresh_code() -> Result<String> {
    let mut bits = getrandom::u64()
        .map_err(|e| anyhow::anyhow!("cannot choose a plugin code: {e}. Use --code"))?;
    let mut code = String::with_capacity(4);
    code.push((b'A' + (bits % 26) as u8) as char);
    bits /= 26;
    for _ in 0..3 {
        code.push(b"abcdefghijklmnopqrstuvwxyz0123456789"[(bits % 36) as usize] as char);
        bits /= 36;
    }
    Ok(code)
}

pub fn init(path: &Path, plugin_code: Option<&str>, transport: bool) -> Result<Value> {
    use std::io::Write;
    let create = |body: &str| -> Result<()> {
        fs::create_dir_all(crate::audio::parent_dir(path))?;
        fs::File::create_new(path)?.write_all(body.as_bytes())?;
        Ok(())
    };
    if path.extension().is_some_and(|ext| ext == "html") {
        ensure!(plugin_code.is_none(), "--code only applies to .wave files");
        if transport {
            create(include_str!("../examples/Transport.html"))?;
            return Ok(json!({"source":path, "kind":"transport"}));
        }
        create(crate::product::DEFAULT_VIEW)?;
        return Ok(json!({"source":path, "kind":"view"}));
    }
    ensure!(!transport, "--transport requires a .html path");
    ensure!(
        path.extension().is_some_and(|ext| ext == "wave"),
        "use a .wave processor or a .html view"
    );
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .context("name must be an ASCII identifier")?;
    ensure!(
        name.as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
        "use an ASCII plugin name starting with a letter or underscore"
    );
    let id = match plugin_code {
        Some(code) => code.to_owned(),
        None => fresh_code()?,
    };
    ensure!(
        id.len() == 4
            && id.starts_with(|c: char| c.is_ascii_uppercase())
            && id.bytes().all(|b| b.is_ascii_alphanumeric()),
        "use a four-character alphanumeric code starting with uppercase"
    );
    let source = format!(
        "plugin {name} \"{id}\" {{\n    param amount: Float = 1 in 0..1 smooth 15ms;\n    process {{\n        output = input * amount;\n    }}\n}}\n"
    );
    compiler::compile_str(&source)?;
    create(&source)?;
    Ok(json!({"source":path,"name":name,"code":id}))
}

pub fn skill(topic: Option<&str>) -> Result<Value> {
    let data = match topic.unwrap_or("start") {
        "start" => {
            json!({"language":"Wave 0.1 • typed stereo effects","flow":["new Name.wave","check Name.wave","inspect Name.wave","audition Name.wave","test Name.wave","build Name.wave","validate Name.wave"],"topics":["syntax","dsp","spectral","ui","audio","host","agent"],"hint":"Use wave guide TERM for one reference (e.g. buffer or Wave.onSpectrum), guide topics for the index, describe COMMAND for flags. Use --json for machines. --fields a,b selects keys, --save FILE writes full results to disk, --full expands them. Tune tone gain with probe, parameter ranges with sweep and tails with decay. Build creates local AU, VST3 and standalone."})
        }
        "syntax" => {
            json!({"sample":include_str!("../examples/Filter.wave"),"types":"Float Hz ms dB Bool. 1s == 1000ms. // comments. No implicit unit coercion.","body":"param id \"Name\": T = default in min..max smooth 10ms; optional name, stable id. state id = 0; buffer id = 2s; fn f(x: Float) -> Float { return x; } process { let s = f(input); observe tap = s; output = s; }","files":"include \"relative.wave\"; view \"View.html\"; tail 3s; inside the plugin. Uppercase-first 4-character code."})
        }
        "dsp" => {
            json!({"scope":"input other channel samplerate pi tau. State and buffers per channel. channel is 0 or 1. phasor(Hz) cycles 0..1. beat is a quarter note in ms, bpm is a Float, hasTempo a Bool. Fallback 120 BPM. Host or --bpm 90 overrides. Dotted eighth = beat * 0.75. For nonlinear DSP add oversample 2; or oversample 4; above process. samplerate scales, --align removes latency.","math":"abs min max clamp lerp select sqrt exp exp2 log log2 log10 pow cos sin tan atan atan2 tanh floor ceil round fract gain(dB). Hz / Hz -> Float. Hz * ms -> cycles. Use 1Hz and 1ms as units.","memory":"state last = 0; buffer line = 1s; In process: let tap = read(line, 100ms); write(line, input + tap * 0.3); One write per frame. Functions are pure."})
        }
        "spectral" => {
            json!({"example":"plugin LowPass \"Wlow\" { param cutoff: Hz = 5000Hz in 100Hz..20000Hz; spectral 2048 { mask = select(frequency < cutoff, 1, 0); } }","transform":"Choose spectral N or process. N is a power of two 128..8192. Hann, hop N/4. Latency N samples. Optional spectral 8192 spread splits peak work, latency 8448. See inspect. Use render --align or audition. state is per bin per channel.","inputs":"bin (Float), frequency and resolution (Hz), hop (ms), magnitude, real, imag, otherMagnitude, otherReal, otherImag. binMag(bin + 3), binReal, binImag, otherBinMag and counterparts use absolute fractional indices. Clamp at edges. Helpers may read immutable bins, e.g. fn linked(k: Float) -> Float {return max(binMag(k),otherBinMag(k));}","output":"Set mask to a linear multiplier or write realOut and imagOut. atan2(imag, real) gives phase. Real-only at DC and Nyquist. No delay buffers, phasor or sample taps in spectral."})
        }
        "ui" => {
            json!({"default":"plain HTML range inputs, no CSS","custom":"wave new View.html creates an editable source. Add view \"View.html\"; inline HTML/CSS/JS, Canvas, WebGL. window.Wave has params, values, tempo {bpm,beatMs,hasTempo}, drag(element,id) for unstyled dials (wave guide gestures, wave guide controls), begin(id), set(id, actualValue), end(id), subscribe(({values,peak,scope})=>{}). Use Wave.onSpectrum(({rate,binHz,input,output,delta})=>{}) for aligned stereo dBFS arrays, 2049 bins DC to Nyquist. Wave.onAudio(({rate,input,output})=>{}) gives the latest 4096 samples per channel as [left,right]. Use endFrame and gapFrames for scrolling. Both return an unsubscribe function. scope is decimated for drawing only. See wave guide api or write types with wave ui FILE --out Wave.d.ts.","test":["ui FILE --out out/preview.html","snapshot FILE --time 2.75 --history 2 --scale 1 --out out/ui.png","web FILE --out out/audition.html","validate FILE --web out/audition.html --play"]})
        }
        "audio" => {
            json!({"commands":["audition FILE","probe FILE --hz 440,3200,12000 --db -18","sweep FILE --vary id=0,0.5,1","generate demo --seconds 8 --out out/dry.wav","render FILE --align --input out/dry.wav --out out/wet.wav --set id=0.5 --at 1:id=0.8","render FILE --tap wet --out out/tap.wav","analyze WAV --at 0.3,1.2","spectrum WAV --hz 1000,16000 --plot fft.png","spectrogram WAV --at 0.5 --hz 8000,12000 --plot time.png","focus WAV --low 3000 --high 6000 --offset 1 --seconds 2","harmonics WAV --freq 1000","decay WAV --plot echoes.png","response FILE --hz 1000","compare A.wav B.wav --bands 3000..5000,11000..18000","test FILE --out worst.wav","listen WAV --preview --seconds 2 --out clip.wav","bench FILE --automate"],"units":"CLI uses actual numeric values without suffixes. Seconds for --at. Stereo float32 WAV."})
        }
        "host" => {
            json!({"build":"wave build FILE [--out dist] creates Name.vst3, Name.component and Name.app. wave validate FILE --editor tests both formats, audio, controls and spectra in private hosts. No registration or speakers.","audio":"Mono or stereo float32. State per channel, reads causal. The host supplies actual parameter values at block boundaries. The kernel smooths at sample rate. Stable IDs support preset recall. Latency in frames is 0 for process, 64/72 for 2×/4×, FFT size for spectral plus optional spread latency. Hosts send tempo per block. --bpm N simulates a host for render, web and validation.","editor":"WebKit 900×560 by default, resizable 640×400 to 2400×1600. Self-contained assets. Use snapshot FILE --time 2.2. Test playback with validate FILE --web Name.html --play. The web player uses the same view and DSP, has its own transport and starts monitoring at -12 dB."})
        }
        "agent" => {
            json!({"small_queries":["symbols FILE","inspect FILE SYMBOL","affected FILE SYMBOL","references FILE SYMBOL","edit FILE SYMBOL --expr EXPR [--apply]","graph FILE"],"protocol":"serve • JSON-RPC lines over stdio. mcp • MCP tools. lsp • editor protocol.","details":"--fields metrics.peak,frames selects paths. Use --save FILE for full data without flooding context."})
        }
        term => crate::guide::lookup(term)?,
    };
    Ok(data)
}
