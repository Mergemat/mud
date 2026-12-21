//! Offline starters. Display, initialization and execution use identical DSP.
use crate::{
    audio::{Audio, Pass, Timing},
    compiler, lab,
    native::Engine,
    query, verify,
};
use anyhow::{Context, Result, ensure};
use clap::Subcommand;
use serde_json::{Value, json};
use std::fmt::Write;
use std::path::PathBuf;

struct Example {
    id: &'static str,
    about: &'static str,
    body: &'static str,
}
const EXAMPLES: &[Example] = &[
    Example {
        id: "spectral",
        about: "One stereo FFT stage. Set the mask directly and inspect the aligned difference.",
        body: r#"    spectral scale 2048 overlap 4 {
        mask = amount;
    }
    process {
        let wet = scale(input);
        observe difference = input - wet;
        output = wet;
    }"#,
    },
    Example {
        id: "linked-mask",
        about: "Stereo spectral suppression. Share a detector, smooth per bin and reuse the removed signal.",
        body: r#"    spectral remove 2048 overlap 4 {
        state depth = 0;
        let peak = max(magnitude, otherMagnitude);
        let target = clamp((peak - 0.08) / (peak + 0.0001), 0, 1);
        let rise = 1 - exp(-(hop / 8ms));
        let fall = 1 - exp(-(hop / 120ms));
        depth = lerp(depth, target, select(target > depth, rise, fall));
        mask = 1 - gain(-12dB * depth * amount);
    }
    process {
        let removed = remove(input);
        output = input - removed;
    }"#,
    },
    Example {
        id: "resonance",
        about: "Compare a peak with neighboring bins. Test for lost musical harmonics on clean input.",
        body: r#"    fn linked(k: Float) -> Float {
        return max(binMag(k), otherBinMag(k));
    }
    spectral remove 2048 overlap 4 {
        state depth = 0;
        let near = linked(bin - 4) + linked(bin + 4);
        let mid = linked(bin - 7) + linked(bin + 7);
        let far = linked(bin - 10) + linked(bin + 10);
        let bed = (near + mid + far) / 6;
        let peak = max(magnitude, otherMagnitude);
        let target = clamp((peak - 6 * bed) / (peak + 0.0001), 0, 1);
        let rise = 1 - exp(-(hop / 6ms));
        let fall = 1 - exp(-(hop / 80ms));
        depth = lerp(depth, target, select(target > depth, rise, fall));
        mask = 1 - gain(-6dB * depth * amount);
    }
    process {
        observe removed = remove(input);
        output = input - removed;
    }"#,
    },
    Example {
        id: "lowpass",
        about: "Resonant low-pass filter with a smoothed cutoff in Hz.",
        body: r#"    process {
        let cutoff = 80Hz * pow(200, amount);
        output = lowpass(input, cutoff, 0.707);
    }"#,
    },
    Example {
        id: "drive",
        about: "Oversampled soft clipping with constant small-signal gain.",
        body: r#"    oversample 2;
    process {
        let drive = 1 + amount * 8;
        output = tanh(input * drive) / drive;
    }"#,
    },
    Example {
        id: "delay",
        about: "Feedback echo with a private delay line per channel.",
        body: r#"    buffer memory = 500ms;
    tail 3s;
    process {
        let echo = read(memory, 250ms);
        write(memory, input + echo * 0.45);
        output = input * 0.6 + amount * echo * 0.4;
    }"#,
    },
    Example {
        id: "compressor",
        about: "Dynamics with a linked stereo peak detector and gain reduction.",
        body: r#"    process {
        let detector = max(abs(input), abs(other));
        let reduction = compressorGain(detector, -24dB, 4, 5ms, 80ms);
        output = input * lerp(1, reduction, amount);
    }"#,
    },
];

#[derive(Subcommand)]
pub enum Command {
    /// Find working processors by task
    Search {
        #[arg(required = true)]
        words: Vec<String>,
    },
    /// Print a complete processor to stdout
    Show { name: String },
    /// Compile and render an example in memory, optionally measure callbacks
    Run {
        name: String,
        /// Run a short unpaced callback comparison
        #[arg(long)]
        bench: bool,
    },
}
fn get(name: &str) -> Result<&'static Example> {
    EXAMPLES
        .iter()
        .find(|e| e.id == name)
        .with_context(|| format!("Unknown example '{name}'. Run mud examples."))
}

pub fn source(name: &str, plugin: &str, code: &str, view: bool) -> Result<String> {
    let body = get(name)?.body;
    let editor = if view {
        "    view \"View.mudx\";\n"
    } else {
        ""
    };
    Ok(format!(
        "plugin {plugin} \"{code}\" {{\n{editor}    param amount: Float = 0.7 in 0..1 smooth 15ms;\n{body}\n}}\n"
    ))
}

pub fn run(action: Option<&Command>) -> Result<Value> {
    let query = match action {
        None => String::new(),
        Some(Command::Search { words }) => words.join(" ").to_ascii_lowercase(),
        Some(Command::Show { name } | Command::Run { name, .. }) => {
            let source = source(name, "Example", "Ex01", false)?;
            let mut v = json!({"example":name,"source":source});
            if let Some(Command::Run { bench, .. }) = action {
                let c = compiler::compile_str(&source)?;
                let dry = Audio::generate("demo", 1., 48000, 1000., 0.5, 1)?;
                let wet = render(&c, &dry, 64, &[])?;
                v["workload"] =
                    query::workload(&c, dry.rate, 64, &crate::audio::settings(&c, &[])?);
                v["audio"] = wet.summary();
                v["comparison"] = comparison(&dry, &wet)?;
                if *bench {
                    v["bench"] = measure(&c, 48000, 64, &[], true)?;
                }
            }
            return Ok(v);
        }
    };
    let keys = query.split_whitespace().collect::<Vec<_>>();
    let mut hits = EXAMPLES
        .iter()
        .filter_map(|e| {
            let rank = crate::find::score(&query, &keys, e.id, &format!("{} {}", e.about, e.body));
            (query.is_empty() || rank > 0).then_some((rank, e))
        })
        .collect::<Vec<_>>();
    hits.sort_by_key(|(rank, _)| std::cmp::Reverse(*rank));
    let items = hits
        .into_iter()
        .map(|(_, e)| json!({"name":e.id,"description":e.about}))
        .collect::<Vec<_>>();
    Ok(json!({"query":query,"count":items.len(),"examples":items}))
}

#[derive(clap::Args)]
pub struct Trial {
    pub file: PathBuf,
    /// Local let, observation or output to replace
    #[arg(default_value = "output")]
    pub symbol: String,
    /// Candidate right hand side, without a semicolon
    #[arg(long)]
    pub expr: String,
    /// Compare latency-aligned audio with the original
    #[arg(long)]
    pub compare: bool,
    /// Measure both stereo kernels with the same unpaced callback settings
    #[arg(long)]
    pub bench: bool,
    /// Change parameters during both benchmarks
    #[arg(long, requires = "bench")]
    pub automate: bool,
    /// WAV instead of the deterministic demo
    #[arg(long, requires = "compare")]
    pub input: Option<PathBuf>,
    #[arg(long)]
    pub rate: Option<u32>,
    #[arg(long, default_value_t = 64)]
    pub block: usize,
    #[arg(long)]
    pub set: Vec<String>,
}
fn render(c: &compiler::Compiled, dry: &Audio, block: usize, set: &[String]) -> Result<Audio> {
    let mut wet = dry.clone();
    let engine = Engine::load(c)?;
    let mut instance = engine.prepare(dry.rate)?;
    instance.render(
        &mut wet,
        Pass {
            params: crate::audio::settings(c, set)?,
            block,
            timing: Timing::Aligned,
            ..Default::default()
        },
    )?;
    ensure!(instance.faults() == 0, "Trial produced invalid samples");
    Ok(wet)
}
fn comparison(a: &Audio, b: &Audio) -> Result<Value> {
    let mut cmp = lab::compare((&a.left, &a.right), (&b.left, &b.right), a.rate)?;
    cmp.as_object_mut().unwrap().retain(|key, _| {
        matches!(
            key.as_str(),
            "frames"
                | "sample_rate"
                | "difference_rms"
                | "difference_dbfs"
                | "correlation"
                | "matched_difference_dbfs"
                | "difference_peak"
        )
    });
    Ok(cmp)
}
fn measure(
    c: &compiler::Compiled,
    rate: u32,
    block: usize,
    set: &[String],
    automate: bool,
) -> Result<Value> {
    let mut v = verify::Benchmark {
        iterations: 512,
        sets: set,
        automate,
        bpm: None,
        realtime: false,
    }
    .compiled(c, rate, block)?;
    v.as_object_mut().unwrap().retain(|key, _| {
        matches!(
            key.as_str(),
            "mean_budget_pct"
                | "max_budget_pct"
                | "p999_budget_pct"
                | "deadline_misses"
                | "iterations"
                | "scope"
                | "automated"
                | "faults"
                | "silent"
        )
    });
    Ok(v)
}

pub fn trial(t: &Trial) -> Result<Value> {
    crate::audio::check_block(t.block)?;
    let (mut report, original, candidate) =
        query::replacement(&t.file, &t.symbol, &t.expr, false, None)?;
    let input = t.input.as_deref().map(Audio::read).transpose()?;
    let rate = t
        .rate
        .or_else(|| input.as_ref().map(|a| a.rate))
        .unwrap_or(48000);
    crate::audio::check_rate(rate)?;
    ensure!(
        input.as_ref().is_none_or(|a| a.rate == rate),
        "--rate must match input sample rate"
    );
    report["workload"] = query::workload(
        &candidate,
        rate,
        t.block,
        &crate::audio::settings(&candidate, &t.set)?,
    );
    if t.compare {
        let dry = match input {
            Some(a) => a,
            None => Audio::generate("demo", 1., rate, 1000., 0.5, 1)?,
        };
        let baseline = render(&original, &dry, t.block, &t.set)?;
        let proposed = render(&candidate, &dry, t.block, &t.set)?;
        report["comparison"] = comparison(&baseline, &proposed)?;
        report["source"] = json!(if t.input.is_some() { "wav" } else { "demo" });
    }
    if t.bench {
        report["bench"] = json!({"before":measure(&original,rate,t.block,&t.set,t.automate)?,"after":measure(&candidate,rate,t.block,&t.set,t.automate)?});
    }
    Ok(report)
}
pub fn text(v: &Value) -> String {
    if let Some(rows) = v["examples"].as_array() {
        let mut s = String::new();
        for row in rows {
            let _ = writeln!(
                s,
                "{:<14} {}",
                row["name"].as_str().unwrap(),
                row["description"].as_str().unwrap()
            );
        }
        if rows.is_empty() {
            return "No matching example. Run mud examples to list all examples.".into();
        }
        if v["query"].as_str().is_some_and(|q| !q.is_empty()) {
            let row = &rows[0];
            let id = row["name"].as_str().unwrap();
            let _ = write!(
                s,
                "mud init . --example {id}   |   mud examples show {id}   |   mud examples run {id} --bench"
            );
            if id == "spectral" {
                s.push_str("\nmud guide spectral \"Stereo spectral processing\"");
            }
        } else {
            s.push_str("mud examples show NAME   |   mud examples run NAME --bench   |   mud init Glow --example NAME");
        }
        return s;
    }
    let mut out = if let Some(name) = v["example"].as_str() {
        if v.get("audio").is_none() {
            return v["source"].as_str().unwrap().trim_end().to_owned();
        }
        format!("{name}  demo at {} Hz", v["audio"]["rate"])
    } else {
        format!(
            "{}  {} → {}  (source unchanged)",
            v["symbol"].as_str().unwrap(),
            v["before"].as_str().unwrap(),
            v["after"].as_str().unwrap()
        )
    };
    if let Some(work) = v.get("workload") {
        crate::text::workload(&mut out, work);
    }
    if let Some(c) = v.get("comparison") {
        let _ = write!(
            out,
            "\n{} frames, aligned  difference RMS {:.7}  peak {:.7}",
            c["frames"],
            c["difference_rms"].as_f64().unwrap(),
            c["difference_peak"].as_f64().unwrap()
        );
    }
    if let Some(bench) = v.get("bench") {
        for (label, row) in [
            ("before", &bench["before"]),
            ("after", &bench["after"]),
            ("example", bench),
        ] {
            if let Some(mean) = row["mean_budget_pct"].as_f64() {
                let _ = write!(
                    out,
                    "\n{label}  {mean:.2}% mean  {:.2}% max  {} misses in {} unpaced stereo kernel callbacks",
                    row["max_budget_pct"].as_f64().unwrap(),
                    row["deadline_misses"],
                    row["iterations"]
                );
            }
        }
    }
    out
}
