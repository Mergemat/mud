//! Try a source edit in memory and compare its audio and callback cost.
use crate::{
    audio::{Audio, Pass, Timing},
    compiler, lab,
    native::Engine,
    query, verify,
};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::fmt::Write;
use std::path::PathBuf;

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
    let mut cmp = lab::compare_summary((&a.left, &a.right), (&b.left, &b.right), a.rate)?;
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

pub fn run(t: &Trial) -> Result<Value> {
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
    let mut out = format!(
        "{}  {} → {}  (source unchanged)",
        v["symbol"].as_str().unwrap(),
        v["before"].as_str().unwrap(),
        v["after"].as_str().unwrap()
    );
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
        for (label, row) in [("before", &bench["before"]), ("after", &bench["after"])] {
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
