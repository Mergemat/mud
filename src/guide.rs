//! The same reference ships with the executable, the skill and the CLI.
//! Each second-level heading is independently readable and fits one reply.
use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};

use clap::CommandFactory;

// One manifest for topic discovery, CLI answers and the website. Commands
// come from clap and the short structured answers retain their JSON fields.
const QUICK: &[&str] = &[
    "start", "syntax", "dsp", "spectral", "ui", "audio", "host", "agent",
];
#[derive(Clone, Copy)]
enum Kind {
    Manual(&'static str, &'static str),
    Short,
    Commands,
}
use Kind::*;
macro_rules! manual {
    ($id:literal, $name:literal) => {
        (
            $id,
            $name,
            Manual(
                concat!($id, ".md"),
                include_str!(concat!("../guide/", $id, ".md")),
            ),
        )
    };
}
const CHAPTERS: &[(&str, &str, Kind)] = &[
    manual!("start", "Your first plugin"),
    manual!("workflow", "Working with agents"),
    manual!("language", "Language"),
    manual!("spectral", "Spectral DSP"),
    manual!("views", "Native editors"),
    manual!("audio", "Audio lab"),
    manual!("products", "Build and validate"),
    ("commands", "CLI commands", Commands),
    ("quick", "Quick reference", Short),
    manual!("html", "HTML editors"),
];

fn command_names() -> Vec<String> {
    crate::Cli::command()
        .get_subcommands()
        .map(|c| match c.get_name() {
            "skill" => "guide".to_owned(),
            name => name.to_owned(),
        })
        .collect()
}

pub(crate) fn pages() -> impl Iterator<Item = (&'static str, &'static str)> {
    CHAPTERS.iter().filter_map(|&(_, _, kind)| match kind {
        Manual(file, body) => Some((file, body)),
        _ => None,
    })
}

fn sections(page: &str) -> impl Iterator<Item = (&str, &str)> {
    page.split("\n## ").skip(1).filter_map(|chunk| {
        let (heading, body) = chunk.split_once('\n')?;
        Some((heading.trim(), body.trim()))
    })
}

pub(crate) fn sample_program() -> Result<&'static str> {
    let Some((_, body)) = sections(include_str!("../guide/language.md"))
        .find(|(heading, _)| *heading == "Sample example")
    else {
        bail!("missing sample example in language guide");
    };
    let Some(code) = body
        .strip_prefix("```mud\n")
        .and_then(|s| s.strip_suffix("```"))
    else {
        bail!("expected a MUD code block in sample example");
    };
    Ok(code)
}

fn words(value: &str) -> impl Iterator<Item = &str> {
    value
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
}

// Prefer a complete heading, then its words, then a term in the body.
// API names are case-insensitive, including names without the MUD prefix.
fn score(title: &str, body: &str, key: &str) -> u8 {
    if title.eq_ignore_ascii_case(key) || title.replace(' ', "-").eq_ignore_ascii_case(key) {
        return 4;
    }
    let matches = |word: &str| {
        word.eq_ignore_ascii_case(key)
            || word
                .strip_suffix('s')
                .is_some_and(|s| s.eq_ignore_ascii_case(key))
    };
    if title.split_whitespace().any(matches) || words(title).any(matches) {
        return 3;
    }
    if words(body).any(matches) {
        return 2;
    }
    // A short substring ("air" in "pair") is rarely an answer.
    u8::from(key.len() >= 5 && body.to_ascii_lowercase().contains(key))
}

// Advertise short, directly queryable terms for the longest titles.
fn index_term(title: &str) -> &str {
    match title {
        "Headless controls" => "Headless",
        "Signal drawing" => "Signal",
        "Input channels and taps" => "Channels",
        "Parameter labels" => "Param",
        "Math, gain and phasor" => "Math",
        "State and smoothing" => "State",
        "Native validation" => "Validator",
        "Mono compatibility" => "Mono",
        "Includes and edits" => "Includes",
        "Out-of-band power" => "Leakage",
        _ => title,
    }
}

pub(crate) fn lookup(term: &str) -> Result<Value> {
    let key = term.trim().to_ascii_lowercase();
    ensure!(
        (2..=96).contains(&key.len()),
        "use mud guide topics to find a term"
    );
    if key == "book" {
        return book();
    }
    if key == "topics" || key == "list" || key.ends_with("-topics") {
        let chapter = key.strip_suffix("-topics");
        let mut lines = Vec::new();
        for &(id, title, kind) in CHAPTERS {
            if chapter.is_some_and(|c| c != id) {
                continue;
            }
            let names = match kind {
                Manual(_, doc) => sections(doc)
                    .map(|(topic, _)| index_term(topic))
                    .collect::<Vec<_>>()
                    .join(", "),
                Kind::Short => QUICK.join(", "),
                Kind::Commands => command_names().join(", "),
            };
            if chapter.is_some() {
                lines.push(format!("{title}  {names}"));
            } else {
                lines.push(format!("mud guide {id}-topics  {title}"));
            }
        }
        ensure!(!lines.is_empty(), "unknown chapter. Try mud guide topics");
        return Ok(json!({"text":lines.join("\n")}));
    }
    // Common notation and terminology. Resolve to a heading, keeping the
    // actual reference in the same Markdown the installed skill links to.
    let preferred = match key.as_str() {
        "native" | "native ui" | "editor" | "ui view" => "View",
        "jsx" | "tsx" | "mudx" | "panel" => "MUDX",
        "drag" | "rotary" | "knob" | "slider" | "select" | "xypad" | "toggle" | "button"
        | "onclick" | "headless" => "Headless controls",
        "image" | "mesh" | "png" | "obj" | "3d" => "Assets",
        "mud/ui" | "signal" | "envelope" | "hold" | "canvas signals" => "Signal drawing",
        "metal" | "gpu" | "wgsl" | "webgpu" | "vulkan" => "Shader",
        "physics" | "animation" | "canvas2d" | "behavior" => "Canvas",
        "rehearsal" | "movie" | "record" => "Rehearse",
        "neural" | "models" | "ai" | "gru" | "lstm" => "Model",
        "component" | "typescript" => "Components",
        "css" | "styling" | "appearance" => "Style",
        "readout" | "waveform" | "observation" | "analysis block" => "Signals UI",
        "a/b" | "ab" | "undo" | "redo" | "action" => "Actions",
        "script" | "scripts" | "library" | "libraries" => "Libraries",
        "import" | "module" | "modules" => "Imports",
        "apply" | "mud.apply" | "mud.validate" | "mud.capture" | "mud.onedit" | "transaction"
        | "transactions" => "Patches",
        "mud.session" | "mud.ready" | "session" => "Session",
        "mudcompare" | "mudhistory" | "mudpresets" => "Libraries",
        "preset" | "presetmenu" => "Preset bank",
        "pitchhz" | "pitchconfidence" | "nearestnote" => "Pitch tracking",
        "sampleopen" => "Actions",
        "clipms" | "clipmax" | "clipmin" | "clippeak" | "cliprms" => "Sample timeline",
        "midikey" | "midivelocity" | "instrument" | "generator" | "kind" => "Instruments",
        "sampleat" | "sampleduration" | "sampler" => "Sample files",
        "sidechain" | "othersidechain" | "midinote" | "midicc" | "midi" => "Inputs",
        "pipe" | "pipes" | "pipeline" | "chain" | "stage" | "|>" => "Stages",
        "spectral-quality" | "spectral quality" | "fft quality" | "overlap" | "hop" => {
            "Hop and latency"
        }
        "quality" | "choice" | "choices" | "oversample" | "aliasing" | "offline" | "hq" => {
            "Oversampling"
        }
        "tail" | "tails" | "trim-tail" | "trim_tail" | "trim tail" => "Echo tails",
        "layout" | "sizes" => "Layouts",
        "hz" | "ms" | "db" | "float" | "bool" => "Units",
        "param" | "params" | "parameter" => "Parameter labels",
        "truepeak" | "true peak" | "true_peak_dbtp" | "dbtp" | "rms" => "Loudness",
        "mud.drag" | "gesture" => "Gestures",
        "aria" | "accessibility" | "keys" | "dblclick" | "aria-label" => "Controls",
        "code" | "codes" | "plugin code" | "plugin id" | "identity" | "bundle" => "Plugin codes",
        "mud.values" | "values" | "subscribe" => "MUD.subscribe",
        "meters" | "level meter" | "peak meter" => "Meter",
        "analyzer" | "visualizer" | "scope" => "Signals UI",
        "mud.onspectrum" => "MUD.onSpectrum",
        "html meter" => "HTML meters",
        "first" | "quickstart" | "tutorial" | "first plugin" => "Make a processor",
        "install" => "Install on Apple Silicon",
        "agents" | "workflow" => "Start with the sound",
        "analysis" | "levels" | "level" | "lufs" | "loudness" => "Loudness",
        "air" | "passband" | "harshness" => "Bands",
        "workspace" | "project" | "vendor" | "creator" | "manufacturer" | "ableton" => "Init",
        "lowpass" | "highpass" | "low-pass" | "high-pass" => "Filters",
        "impulse" | "noise" | "stereo-noise" | "sine" | "demo" => "Signals",
        "assert" | "assertion" | "test windows" | "side_peak" | "mid_peak" => "Assertions",
        "state" | "reset" => "State and smoothing",
        "math" => "Math, gain and phasor",
        "channels" => "Input channels and taps",
        "includes" => "Includes and edits",
        "band-test" | "band tests" | "band test" | "test bands" | "band assertions" | "gain_db" => {
            "Band assertions"
        }
        "outside_db" | "out-of-band" | "leakage" => "Out-of-band power",
        "mudplayer.state" | "playerstate" | "gaindb" | "playhead" | "setgain" | "loops"
        | "seek" => "Player state",
        "mudplayer" | "player api" | "custom transport" => "Transport",
        "bridge" | "declarations" | "mud" => "API",
        "volume" => "Player state",
        "pointer" | "keyboard" | "drag test" => "Interactions",
        "numeric" | "focusin" | "focusout" => "Entry",
        "download" | "export" | "save wav" => "Save WAV",
        "mono" | "worst_mono" => "Mono compatibility",
        "validator" => "Native validation",
        "signing" | "signature" | "icon" | "installation" => "Build",
        "import audio" | "openfile" | "local file" | "file picker" => "Player",
        "audioworklet" => "Playback tests",
        "webgl" | "glsl" => "Shaders",
        _ => &key,
    };
    let mut best = None;
    let mut priority = 0;
    for (source, doc) in pages() {
        for (topic, text) in sections(doc) {
            let rank = score(topic, text, preferred);
            if rank > priority {
                priority = rank;
                best = Some((source, topic, text));
                if rank == 4 {
                    break;
                }
            }
        }
        if priority == 4 {
            break;
        }
    }
    // A dedicated guide section wins. Otherwise the command's own help is
    // more useful than a passing mention elsewhere in the guide.
    if priority < 4
        && let Ok(cmd) = crate::describe::command_help(&key)
    {
        return Ok(json!({"source":"mud describe","topic":key,"text":cmd["text"]}));
    }
    let Some((source, topic, text)) = best else {
        bail!("unknown guide term. Try mud guide topics or mud describe COMMAND")
    };
    Ok(json!({"source":source,"topic":topic,"text":text}))
}

// Only an explicit full export serializes the entire manual. Plain output
// is the chapter index, so guide discovery never prints the whole book.
fn book() -> Result<Value> {
    let mut chapters = Vec::new();
    for &(id, title, kind) in CHAPTERS {
        let mut rows = Vec::new();
        let mut add = |heading: &str, command: String, text: &str, format: &str| {
            rows.push(json!({"title":heading,"command":command,"text":text,"format":format}));
        };
        match kind {
            Manual(_, doc) => {
                for (heading, text) in sections(doc) {
                    let key = heading.to_ascii_lowercase().replace(' ', "-");
                    add(heading, format!("mud guide {key}"), text, "markdown");
                }
            }
            Short => {
                for &key in QUICK {
                    let action = crate::Action::Skill {
                        topic: Some(key.into()),
                    };
                    let text = crate::text::format(&action, &crate::query::skill(Some(key))?);
                    add(key, format!("mud guide {key}"), &text, "plain");
                }
            }
            Commands => {
                for name in command_names() {
                    let data = crate::describe::command_help(&name)?;
                    add(
                        &name,
                        format!("mud describe {name}"),
                        data["text"].as_str().unwrap(),
                        "command",
                    );
                }
            }
        }
        let source = match kind {
            Manual(file, _) => Some(file),
            _ => None,
        };
        chapters.push(json!({"id":id,"title":title,"source":source,"sections":rows}));
    }
    Ok(
        json!({"text":lookup("topics")?["text"], "chapters":chapters, "version":env!("CARGO_PKG_VERSION")}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checked_examples_and_command_answers() {
        for (source, doc) in pages() {
            for (topic, text) in sections(doc) {
                for chunk in text.split("```mud\n").skip(1) {
                    let (code, _) = chunk.split_once("```").unwrap();
                    let code = if code.starts_with("fn linked(") {
                        format!(
                            "plugin Example \"Wtst\" {{ {code} spectral 512 {{ mask = linked(bin - 2); }} }}"
                        )
                    } else if code.starts_with("process {") {
                        format!(
                            "plugin Glow \"Glw1\" {{ param amount: Float = 1 in 0..1; {code} }}"
                        )
                    } else {
                        code.to_owned()
                    };
                    if code.contains("view \"View.mudx\";") {
                        let dir = tempfile::tempdir().unwrap();
                        let file = dir.path().join("Level.mud");
                        let view = lookup("meter").unwrap();
                        let markup = view["text"]
                            .as_str()
                            .unwrap()
                            .split("```mudx\n")
                            .nth(1)
                            .unwrap()
                            .split("```")
                            .next()
                            .unwrap();
                        std::fs::write(&file, code).unwrap();
                        std::fs::write(dir.path().join("View.mudx"), markup).unwrap();
                        mud::compiler::compile(&file).unwrap();
                    } else {
                        mud::compiler::compile_str(&code)
                            .unwrap_or_else(|e| panic!("{source} {topic}: {e:?}"));
                    }
                }
            }
        }
        use clap::CommandFactory;
        for command in crate::Cli::command().get_subcommands() {
            let name = command.get_name();
            let mut answer = lookup(name).unwrap();
            let origin = answer["source"].as_str().unwrap();
            assert!(
                origin == "mud describe"
                    || answer["topic"].as_str().unwrap().eq_ignore_ascii_case(name)
            );
            answer["ok"] = json!(true);
            assert!(answer.to_string().len() < 1024, "{name}");
        }
    }

    #[test]
    fn each_reference_is_unique_balanced_and_fits_the_wire_budget() {
        let mut titles = std::collections::HashSet::new();
        for (page, doc) in pages() {
            for (topic, text) in sections(doc) {
                assert!(titles.insert(topic), "{topic}");
                assert_eq!(text.matches("\x60\x60\x60").count() % 2, 0, "{topic}");
                let mut data = lookup(topic).unwrap();
                assert_eq!(data["source"], page);
                assert_eq!(lookup(index_term(topic)).unwrap()["topic"], topic);
                assert_eq!(data["text"], text);
                data["ok"] = json!(true);
                assert!(serde_json::to_vec(&data).unwrap().len() < 1024, "{topic}");
            }
        }
        assert!(lookup("topics").unwrap().to_string().len() < 1000);
    }
}
