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

pub fn metadata(c: &Compiled, vendor: &str) -> Result<Value> {
    let mut data = serde_json::to_value(c)?;
    let bank = crate::project::presets(c)?;
    if !bank.is_empty() {
        data["presets"] = json!(bank);
    }
    data["kind"] = json!(crate::project::product(c)?.0);
    data["vendor"] = json!(vendor);
    data["editor_kind"] = json!(if c.scene.is_some() { "native" } else { "html" });
    data["param_count"] = json!(c.params.len());
    data["symbol_count"] = json!(c.symbols.as_array().unwrap().len());
    data["kernel_hash"] = json!(
        blake3::hash(crate::project::kernel(c)?.as_bytes())
            .to_hex()
            .as_str()
    );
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
        && !(matches!(name, "input" | "other")
            && (c.fft_size == 0
                || c.spectral_stages
                    .first()
                    .is_some_and(|s| s.name != "spectral")))
        && !(c.fft_size != 0
            && matches!(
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
            ))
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

pub fn skill(topic: Option<&str>) -> Result<Value> {
    let data = match topic.unwrap_or("start") {
        "start" => {
            json!({"language":concat!("MUD ",env!("CARGO_PKG_VERSION")," • typed stereo effects"),"flow":["init","check Sound.mud","test Sound.mud","audition Sound.mud"],"topics":["syntax","dsp","spectral","ui","audio","host","agent"],"hint":"mud guide first for a tutorial, meter for a knob and peak meter, skill for agent setup, topics for chapters. mud describe COMMAND FIELD finds result paths."})
        }
        "syntax" => {
            json!({"sample":crate::guide::sample_program()?,"types":"Float Hz ms dB Bool. 1s == 1000ms. // comments. No implicit unit coercion.","body":"param id \"Name\": T = default in min..max smooth 10ms; optional name, stable id. state id = 0; buffer id = 2s; fn f(x: Float) -> Float { return x; } process { let s = f(input); observe tap = s; output = s; }","files":"include \"relative.mud\"; view \"View.mudx\"; tail 3s; inside the plugin. Uppercase-first 4-character code."})
        }
        "dsp" => {
            json!({"scope":"input other channel samplerate pi tau. State and buffers per channel. channel is 0 or 1. phasor(Hz) cycles 0..1. beat is a quarter note in ms, bpm is a Float, hasTempo a Bool. Fallback 120 BPM. Host or --bpm 90 overrides. Dotted eighth = beat * 0.75. For nonlinear DSP add oversample 4; or use a Choice (mud guide quality). samplerate scales, --align removes latency.","math":"abs min max clamp lerp select sqrt exp exp2 log log2 log10 pow cos sin tan atan atan2 tanh floor ceil round fract gain(dB). Hz / Hz -> Float. Hz * ms -> cycles. Use 1Hz and 1ms as units.","memory":"state last = 0; buffer line = 1s; In process: let tap = read(line, 100ms); write(line, input + tap * 0.3); One write per frame. Helpers may keep private state per call."})
        }
        "spectral" => {
            json!({"example":"plugin LowPass \"Wlow\" { param cutoff: Hz = 5000Hz in 100Hz..20000Hz; spectral 2048 { mask = select(frequency < cutoff, 1, 0); } }","transform":"Use spectral N alone or spectral NAME N in process chains. N is a power of two 128..8192, overlap 4/8/16. State per bin and channel. Optional spread reduces burst cost. See mud guide spectral-quality for rate, FFT and bounce menus. Use render --align.","inputs":"bin (Float), frequency and resolution (Hz), hop (ms), magnitude, real, imag, otherMagnitude, otherReal, otherImag. binMag(bin + 3), binReal, binImag, otherBinMag and counterparts use absolute fractional indices. Clamp at edges. Helpers may read immutable bins, e.g. fn linked(k: Float) -> Float {return max(binMag(k),otherBinMag(k));}","output":"Set mask to a linear multiplier or write realOut and imagOut. atan2(imag, real) gives phase. Real-only at DC and Nyquist. No delay buffers, phasor or sample taps in spectral."})
        }
        "ui" => {
            json!({
                "default":"Native parameter inspector. No JS, React or WebKit.",
                "custom":"Edit View.mudx. Use mud guide meter for a working binding or mud guide imports for modules. For standalone files add view \"View.mudx\"; to the plugin. Bind a gesture region to params.id. Its children define appearance. Use mud guide headless for gestures, mud guide style for styling and mud guide signal for plots. The engine owns measurements. Use mud guide MUDX, Canvas, components, actions and shader. Use rehearse for native input and recording. Generate editor types with mud ui FILE --out MUD.d.ts. Explicit .html projects use mud guide api.",
                "test":["snapshot FILE --time 1.25 --out out/preview.png","build FILE","validate FILE --editor --capture out/native","web FILE --out out/audition.html"]
            })
        }
        "audio" => {
            json!({"commands":["audition FILE","probe FILE --hz 440,3200,12000 --db -18","sweep FILE --vary id=0,0.5,1","generate demo --seconds 8 --out out/dry.wav","render FILE --align --input out/dry.wav --out out/wet.wav --set id=0.5 --at 1:id=0.8","render FILE --tap wet --out out/tap.wav","analyze WAV --at 0.3,1.2","spectrum WAV --hz 1000,16000 --plot fft.png","spectrogram WAV --at 0.5 --hz 8000,12000 --plot time.png","focus WAV --low 3000 --high 6000 --offset 1 --seconds 2","harmonics WAV --freq 1000","decay WAV --plot echoes.png","response FILE --hz 1000","compare A.wav B.wav --bands 3000..5000,11000..18000","test FILE --out worst.wav","listen WAV --preview --seconds 2 --out clip.wav","bench FILE --automate"],"units":"CLI uses actual numeric values without suffixes. Seconds for --at. Stereo float32 WAV."})
        }
        "host" => {
            json!({"build":"mud build FILE [--out dist] creates Name.vst3, Name.component and Name.app. mud validate FILE --editor tests both formats, audio, controls and spectra in private hosts. No registration or speakers.","audio":"Mono or stereo float32. State per channel, reads causal. The host supplies actual parameter values at block boundaries. The kernel smooths at sample rate. Stable IDs support preset recall. Latency includes the longest aligned spectral path with spread and 0/64/72/76/78/79 samples for 1× through 32× (highest factor). Hosts send tempo per block. --bpm N simulates a host for render, web and validation.","editor":"Native MUDX. Use rehearse FILE --build --capture out/take on macOS. Use snapshot FILE --time 2.2 for WebKit. Test playback with validate FILE --web Name.html --play. The web player uses the same view and DSP, has its own transport and starts monitoring at -12 dB."})
        }
        "agent" => {
            json!({"small_queries":["symbols FILE","inspect FILE SYMBOL","affected FILE SYMBOL","references FILE SYMBOL","edit FILE SYMBOL --expr EXPR [--apply]","graph FILE"],"protocol":"serve • JSON-RPC lines over stdio. lsp • editor protocol.","details":"--fields metrics.peak,frames selects paths. Use --save FILE for full data without flooding context."})
        }
        term => crate::guide::lookup(term)?,
    };
    Ok(data)
}
