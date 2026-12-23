//! Reproducible execution tests and callback timing. No printing or allocation
//! occurs inside the timed block. Inputs are replenished before each measurement.
use crate::{
    audio::{self, Audio, performance},
    compiler::{self, Compiled},
    lab,
    native::Engine,
};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, hint::black_box, path::Path, time::Instant};

mod bands;
mod pacing;
mod stress;
pub use stress::StressId;

fn distribution(mut ns: Vec<u64>) -> Value {
    ns.sort_unstable();
    let percentile = |frac: f64| ns[((ns.len() - 1) as f64 * frac).round() as usize];
    let mean = ns.iter().map(|v| *v as f64).sum::<f64>() / ns.len() as f64;
    json!({"mean":mean,"min":ns[0],"p50":percentile(0.5),"p95":percentile(0.95),"p99":percentile(0.99),"p999":percentile(0.999),"max":ns.last()})
}

fn check_iterations(iterations: usize, frames: usize) -> Result<()> {
    ensure!(
        (10..=2_000_000).contains(&iterations) && iterations <= 1_000_000_000 / frames,
        "use 10..2000000 iterations and at most a billion frames (up to {} iterations for these settings)",
        (1_000_000_000 / frames).min(2_000_000)
    );
    Ok(())
}

pub(crate) struct Benchmark<'a> {
    pub iterations: usize,
    pub sets: &'a [String],
    pub automate: bool,
    pub bpm: Option<f64>,
    pub realtime: bool,
}
impl Benchmark<'_> {
    /// Keep all settings apart from rate and block fixed. Each row prepares a
    /// fresh instance and performs its own warmup outside the timed callbacks.
    pub fn matrix(&self, path: &Path) -> Result<Value> {
        let iterations = self.iterations;
        let automate = self.automate;
        const RATES: [u32; 4] = [44100, 48000, 96000, 192000];
        const BLOCKS: [usize; 4] = [16, 32, 64, 128];
        check_iterations(iterations, RATES.len() * BLOCKS.iter().sum::<usize>())?;
        let compiled = compiler::compile(path)?;
        let mut rows = Vec::new();
        let mut misses = 0;
        for rate in RATES {
            for block in BLOCKS {
                let row = self
                    .compiled(&compiled, rate, block)
                    .with_context(|| format!("benchmark at {rate} Hz, {block} frames"))?;
                misses += row["deadline_misses"].as_u64().unwrap();
                rows.push(row);
            }
        }
        let mut report = json!({
            "name":compiled.name, "automated":automate, "iterations":iterations,
            "total_callbacks":iterations*rows.len(), "deadline_misses":misses,
            "deadline_met":misses==0, "scope":rows[0]["scope"], "realtime":self.realtime
        });
        for key in ["cpu_deadline_misses", "kernel_deadline_misses"] {
            if rows[0].get(key).is_some() {
                report[key] = json!(
                    rows.iter()
                        .map(|row| row[key].as_u64().unwrap())
                        .sum::<u64>()
                );
            }
        }
        report["rows"] = Value::Array(rows);
        Ok(report)
    }

    pub fn bench(&self, path: &Path, rate: u32, block: usize) -> Result<Value> {
        let iterations = self.iterations;
        audio::check_rate(rate)?;
        audio::check_block(block)?;
        check_iterations(iterations, block)?;
        let compiled = compiler::compile(path)?;
        let mut times = Vec::with_capacity(100);
        for _ in 0..100 {
            let t = Instant::now();
            let c = compiler::compile(path)?;
            times.push(t.elapsed().as_nanos() as u64);
            black_box(c);
        }
        let mut result = self.compiled(&compiled, rate, block)?;
        result["compile_ns"] = distribution(times);
        Ok(result)
    }

    pub(crate) fn compiled(&self, compiled: &Compiled, rate: u32, block: usize) -> Result<Value> {
        if self.realtime {
            return std::thread::scope(|scope| {
                scope
                    .spawn(|| self.measure(compiled, rate, block))
                    .join()
                    .map_err(|_| anyhow::anyhow!("audio benchmark worker failed"))?
            });
        }
        self.measure(compiled, rate, block)
    }
    fn measure(&self, compiled: &Compiled, rate: u32, block: usize) -> Result<Value> {
        let Self {
            iterations,
            sets,
            automate,
            bpm,
            realtime,
        } = *self;
        let params = audio::settings(compiled, sets)?;
        let changes = compiled
            .params
            .iter()
            .zip(&params)
            .map(|(p, value)| {
                if p.choices.is_empty() {
                    0.75 * p.default + 0.25 * p.max
                } else if *value == p.max {
                    p.min
                } else {
                    p.max
                }
            })
            .collect::<Vec<_>>();
        let engine = Engine::load(compiled)?;
        let t = Instant::now();
        let mut k = engine.prepare(rate)?;
        k.set_tempo(bpm)?;
        let setup_us = t.elapsed().as_secs_f64() * 1e6;
        let frames = (rate as usize * 2).max(block * 2);
        let source = Audio::generate("noise", frames as f64 / rate as f64, rate, 1000., 0.45, 43)?;
        let side = stress::keys(compiled, frames, rate)?;
        let mut left = vec![0f32; block];
        let mut right = left.clone();
        // Write all pages before any audio deadlines start.
        let mut ns = vec![1u64; iterations];
        #[cfg(target_os = "macos")]
        let mut cpu = vec![1u64; iterations];
        let deadline = block as f64 * 1e9 / rate as f64;
        let warmup = (rate as usize * 2).div_ceil(block).max(64);
        let mut checksum = 0.0;
        let output_only = performance::output_only(compiled)?;
        let cycle = (rate as usize).div_ceil(block).max(1);
        let events = if compiled.midi {
            performance::performance(cycle * block)
        } else {
            vec![]
        };
        let mut next = 0;
        let mut peak = 0f32;
        let mut clipped = 0usize;
        let mut pacer = if realtime {
            Some(pacing::Pacer::start(rate, block, iterations)?)
        } else {
            None
        };
        for i in 0..iterations + warmup {
            let offset = (i * block) % (frames - block + 1);
            let x = &source.left[offset..offset + block];
            let y = &source.right[frames - offset - block..frames - offset];
            if output_only {
                left.fill(0.);
                right.fill(0.);
            } else {
                left.copy_from_slice(x);
                right.copy_from_slice(y);
            }
            // End warmup on a complete phrase so even short measurements
            // include an attack. Take the first (possibly partial) cycle as pickup.
            let phase = (i + cycle - warmup % cycle) % cycle * block;
            if phase == 0 {
                next = 0;
            }
            let p = if automate && i % 2 == 1 {
                &changes
            } else {
                &params
            };
            let wake = match &mut pacer {
                Some(clock) => clock.wait(i)?,
                None => 0,
            };
            #[cfg(target_os = "macos")]
            let cpu_start = pacing::thread_cpu_ns();
            let t = Instant::now();
            let mut cursor = 0;
            while cursor < block {
                while let Some(&(at, audio::Change::Midi(id, v))) = events.get(next) {
                    if at > phase + cursor {
                        break;
                    }
                    k.midi(id, v);
                    next += 1;
                }
                let end = events
                    .get(next)
                    .map_or(block, |&(at, _)| block.min(at - phase));
                k.process_with_side(
                    &mut left[cursor..end],
                    &mut right[cursor..end],
                    p,
                    None,
                    &side,
                    offset + cursor,
                );
                cursor = end;
            }
            let elapsed = t.elapsed().as_nanos() as u64;
            if i >= warmup {
                ns[i - warmup] = elapsed;
                if let Some(clock) = &mut pacer {
                    clock.record(i - warmup, wake);
                }
                #[cfg(target_os = "macos")]
                {
                    cpu[i - warmup] = pacing::thread_cpu_ns().saturating_sub(cpu_start);
                }
                for (&l, &r) in left.iter().zip(&right) {
                    let level = l.abs().max(r.abs());
                    peak = peak.max(level);
                    clipped += usize::from(level > 1.);
                }
            }
            checksum += black_box(left[i % block]) as f64;
        }
        let paced = pacer.map(|p| (p.wake, p.finish));
        let faults = k.faults();
        ensure!(
            faults == 0 && checksum.is_finite(),
            "benchmark detected {faults} invalid sample(s)"
        );
        let late = |times: &[u64]| times.iter().filter(|&&v| v as f64 >= deadline).count();
        let kernel_misses = late(&ns);
        let misses = paced
            .as_ref()
            .map_or(kernel_misses, |(_, finish)| late(finish));
        let stats = distribution(ns);
        let mean = stats["mean"].as_f64().unwrap();
        let mut result = json!({"name":compiled.name,"kernel_hash":engine.hash,"rate":rate,"block":block,"iterations":iterations,"automated":automate,"bpm":bpm,
        "workload":crate::query::workload(compiled,rate,block,&params),"deadline_met":misses==0,
        "warmup_blocks":warmup,"callback_ns":stats,"cache_hit":engine.cached,
        "native_load_ms":engine.load_ms,"prepare_us":setup_us,"ns_per_stereo_frame":mean/block as f64,
        "realtime":realtime,"realtime_x":deadline/mean,"mean_budget_pct":100.*mean/deadline,"deadline_ns":deadline,
        "p999_budget_pct":100.*stats["p999"].as_f64().unwrap()/deadline,
        "max_budget_pct":100.*stats["max"].as_f64().unwrap()/deadline,
        "midi_events_per_cycle":events.len(),"sidechain_active":compiled.sidechains > 0,
        "output_peak":peak,"silent":peak==0.,"over_full_scale_frames":clipped,
        "deadline_misses":misses,"faults":faults,"checksum":checksum,"scope":"in-process stereo kernel only"});
        #[cfg(target_os = "macos")]
        {
            result["cpu_deadline_misses"] = json!(late(&cpu));
            result["callback_cpu_ns"] = distribution(cpu);
        }
        if let Some((wake, finish)) = paced {
            let response = distribution(finish);
            result["kernel_deadline_misses"] = json!(kernel_misses);
            result["max_response_budget_pct"] =
                json!(100. * response["max"].as_f64().unwrap() / deadline);
            result["wake_ns"] = distribution(wake);
            result["response_ns"] = response;
            result["scope"] = json!("macOS real-time stereo kernel, deadline includes wake delay");
        }
        if automate {
            let alternate = crate::query::workload(compiled, rate, block, &changes);
            if alternate != result["workload"] {
                result["alternate_workload"] = alternate;
            }
        }
        Ok(result)
    }
}

pub(crate) type Expectations = BTreeMap<String, [f64; 2]>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WindowCheck {
    start: f64,
    end: f64,
    #[serde(default)]
    expect: Expectations,
    #[serde(default)]
    bands: Vec<bands::Check>,
}

fn key_files<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Vec<std::path::PathBuf>, D::Error> {
    use std::path::PathBuf;
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Keys {
        One(PathBuf),
        Many(Vec<PathBuf>),
    }
    Ok(match Keys::deserialize(d)? {
        Keys::One(file) => vec![file],
        Keys::Many(files) => files,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    name: String,
    signal: Option<String>,
    input: Option<std::path::PathBuf>,
    #[serde(default, deserialize_with = "key_files")]
    sidechain: Vec<std::path::PathBuf>,
    sample: Option<std::path::PathBuf>,
    fft: Option<usize>,
    #[serde(default)]
    bands: Vec<bands::Check>,
    #[serde(default)]
    set: Vec<String>,
    #[serde(default)]
    at: Vec<String>,
    #[serde(default)]
    tap: Option<String>,
    rate: Option<u32>,
    bpm: Option<f64>,
    seconds: Option<f64>,
    block: Option<usize>,
    #[serde(default)]
    align: bool,
    #[serde(default)]
    offline: bool,
    amp: Option<f32>,
    freq: Option<f64>,
    #[serde(default)]
    expect: Expectations,
    #[serde(default)]
    windows: Vec<WindowCheck>,
}

fn run_case(case: &Case, c: &Compiled, engine: &Engine) -> Result<(Value, Audio)> {
    ensure!(
        !case.expect.is_empty() || !case.windows.is_empty() || !case.bands.is_empty(),
        "no assertions in {}",
        case.name
    );
    ensure!(
        case.windows.len() <= audio::MAX_WINDOWS,
        "{}: at most {} windows",
        case.name,
        audio::MAX_WINDOWS
    );
    let mut audio = match (&case.signal, &case.input) {
        (Some(signal), None) => Audio::generate(
            signal,
            case.seconds.unwrap_or(1.),
            case.rate.unwrap_or(48000),
            case.freq.unwrap_or(1000.),
            case.amp.unwrap_or(0.5),
            1,
        )?,
        (None, Some(input)) => {
            ensure!(
                case.amp.is_none() && case.freq.is_none(),
                "{}: amp and freq apply to generated signals only",
                case.name
            );
            let (audio, _) = Audio::read_region(input, 0., case.seconds, |_, _| (0, 0))?;
            ensure!(
                case.rate.is_none_or(|r| r == audio.rate),
                "{}: rate must match input ({} Hz)",
                case.name,
                audio.rate
            );
            audio
        }
        _ => anyhow::bail!("{}: choose exactly one signal or input WAV", case.name),
    };
    let mut intervals = Vec::with_capacity(case.windows.len());
    for item in &case.windows {
        let span = audio::Window {
            start: item.start,
            end: item.end,
        };
        let label = || format!("{} [{}..{}s)", case.name, span.start, span.end);
        let range = span.frames(audio.rate).with_context(label)?;
        ensure!(
            range.end <= audio.frames(),
            "{}: end frame {} exceeds {} rendered frames",
            label(),
            range.end,
            audio.frames()
        );
        ensure!(
            !item.expect.is_empty() || !item.bands.is_empty(),
            "{}: window has no assertions",
            label()
        );
        for key in ["faults", "latency_samples"] {
            ensure!(
                !item.expect.contains_key(key),
                "{}: {key} belongs in the whole-case expect",
                label()
            );
        }
        intervals.push(range);
    }
    let plan = bands::Plan::new(case, &audio, &intervals)?;
    let dry = plan.needs_dry().then(|| audio.clone());
    let mut events = audio::events(c, &case.at, &audio)?;
    let mut params = audio::settings(c, &case.set)?;
    if case.offline {
        audio::apply_offline(c, &mut params, &mut events);
    }
    let mut k = engine.prepare(audio.rate)?;
    let tap = case
        .tap
        .as_ref()
        .map(|id| {
            c.observations
                .iter()
                .position(|o| o == id)
                .with_context(|| format!("unknown observation {id}"))
        })
        .transpose()?;
    if let Some(path) = &case.sample {
        k.set_sample(Audio::read(path)?)?;
    }
    ensure!(
        case.sidechain.len() <= c.sidechains,
        "processor accepts {} sidechain buses",
        c.sidechains
    );
    let side = case
        .sidechain
        .iter()
        .map(|x| Audio::read(x))
        .collect::<Result<Vec<_>>>()?;
    k.render_with_side(
        &mut audio,
        audio::Pass {
            params,
            block: case.block.unwrap_or(128),
            bpm: case.bpm,
            events: &events,
            tap,
            timing: audio::Timing::align(case.align),
        },
        side,
    )?;
    let values = check_metrics(
        &case.name,
        &case.expect,
        &audio,
        0..audio.frames(),
        Some((k.latency_samples(), k.faults())),
    )?;
    let mut result = json!({"name":case.name,"values":values});
    if !case.windows.is_empty() {
        // Render once. Only analysis is scoped to a slice. This preserves
        // the effect's prior history, feedback and sample-offset automation.
        let mut windows = Vec::with_capacity(case.windows.len());
        for (item, range) in case.windows.iter().zip(intervals) {
            let label = format!("{} [{}..{}s)", case.name, item.start, item.end);
            let values = check_metrics(&label, &item.expect, &audio, range.clone(), None)?;
            windows.push(json!({"start_frame":range.start,"end_frame":range.end,"values":values}));
        }
        result["windows"] = Value::Array(windows);
    }
    ensure!(
        k.faults() == 0,
        "{}: {} recovered faults",
        case.name,
        k.faults()
    );
    plan.check(dry.as_ref(), &audio, &mut result)?;
    Ok((result, audio))
}

fn check_metrics<'a>(
    label: &str,
    expect: &'a Expectations,
    audio: &Audio,
    range: std::ops::Range<usize>,
    status: Option<(usize, u64)>,
) -> Result<BTreeMap<&'a str, f64>> {
    // Reuse the analysis planner. Author checks name exactly which
    // measurements they need, often just one peak or a recovery count.
    let mut requested = expect
        .keys()
        .map(|path| path.split('.').next().unwrap())
        .filter(|key| !matches!(*key, "latency_samples" | "faults"))
        .peekable();
    let start = range.start;
    let mut metrics = if requested.peek().is_some() {
        lab::Analysis::selected(requested)
            .without_history()
            .measure(&audio.left[range.clone()], &audio.right[range], audio.rate)?
    } else {
        json!({})
    };
    if let Some((latency, faults)) = status {
        metrics["latency_samples"] = json!(latency);
        metrics["faults"] = json!(faults);
    }
    check_bounds(label, expect, &metrics, start)
}

pub(crate) fn check_bounds<'a>(
    label: &str,
    expect: &'a Expectations,
    metrics: &Value,
    start: usize,
) -> Result<BTreeMap<&'a str, f64>> {
    let mut values = BTreeMap::new();
    for (id, [lo, hi]) in expect {
        ensure!(lo <= hi, "{label}: {id} lower bound {lo} exceeds {hi}");
        let v = id
            .split('.')
            .try_fold(metrics, |x, key| match key.parse::<usize>() {
                Ok(i) => x.get(i),
                Err(_) => x.get(key),
            })
            .and_then(Value::as_f64)
            .with_context(|| format!("{label}: unknown or undefined metric {id}"))?;
        if !(v >= *lo && v <= *hi) {
            let location = match id.as_str() {
                "peak" | "peak_dbfs" => metrics["peak_frame"].as_u64(),
                "mid_peak" => metrics["mid_peak_frame"].as_u64(),
                "side_peak" => metrics["side_peak_frame"].as_u64(),
                _ => None,
            }
            .map(|frame| format!(" at frame {}", start + frame as usize))
            .unwrap_or_default();
            anyhow::bail!("{label}: {id} was {v}{location}, expected {lo}..{hi}");
        }
        values.insert(id.as_str(), v);
    }
    Ok(values)
}

fn load_suite(
    path: &Path,
    suite: Option<&Path>,
    name: Option<&str>,
    out: Option<&Path>,
    display: &crate::protocol::Display,
) -> Result<Vec<Case>> {
    let sibling = path.with_extension("test.json");
    let p = suite.unwrap_or(&sibling);
    if suite.is_none() && !p.try_exists()? {
        ensure!(name.is_none(), "no test suite at {}", p.display());
        return Ok(Vec::new());
    }
    let mut tests: Vec<Case> = serde_json::from_slice(
        &std::fs::read(p).with_context(|| format!("reading test suite {}", p.display()))?,
    )
    .with_context(|| format!("reading test suite {}", p.display()))?;
    ensure!(!tests.is_empty(), "empty suite");
    if let Some(name) = name {
        tests.retain(|c| c.name == name);
        ensure!(
            !tests.is_empty(),
            "no case named {name:?} in {}",
            p.display()
        );
        ensure!(
            tests.len() == 1,
            "multiple cases named {name:?} in {}",
            p.display()
        );
    }
    // Resolve only selected cases. WAV fixtures travel with the suite and
    // stay inside its directory even when reached through a symbolic link.
    for case in &mut tests {
        for path in case
            .input
            .iter_mut()
            .chain(&mut case.sidechain)
            .chain(&mut case.sample)
        {
            let root = std::path::absolute(p)?.parent().unwrap().canonicalize()?;
            ensure!(
                path.is_relative()
                    && path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("wav")),
                "{}: input must be a WAV relative to the suite",
                case.name
            );
            let src = root
                .join(&path)
                .canonicalize()
                .with_context(|| format!("{}: reading {}", case.name, path.display()))?;
            ensure!(
                src.starts_with(&root) && src.is_file(),
                "{}: expected a WAV inside the suite directory",
                case.name
            );
            if let Some(dst) = out {
                crate::protect(&src, dst)?;
            }
            display.protect_input(&src)?;
            *path = src;
        }
    }
    Ok(tests)
}

pub fn test(
    path: &Path,
    suite: Option<&Path>,
    name: Option<&str>,
    replay: Option<StressId>,
    out: Option<&Path>,
    display: &crate::protocol::Display,
) -> Result<Value> {
    let c = compiler::compile(path)?;
    ensure!(
        name.is_none() || replay.is_none(),
        "choose either an authored case or a stress replay"
    );
    let tests = if replay.is_none() {
        load_suite(path, suite, name, out, display)?
    } else {
        Vec::new()
    };
    let engine = Engine::load(&c)?;
    if name.is_some() {
        let (case, audio) = run_case(&tests[0], &c, &engine)?;
        let mut result = json!({"name":c.name,"checks":1,"faults":0,"cases":[case]});
        if let Some(out) = out {
            audio.write(out)?;
            result["rate"] = json!(audio.rate);
            result["frames"] = json!(audio.frames());
            result["output"] = json!(out);
        }
        return Ok(result);
    }
    let mut cases = vec![];
    let mut sample_count = 0;
    let mut stress = stress::Stress::default();
    let mut max_delta = 0f32;
    let mut checks = 0;
    if let Some(id) = replay {
        let frames = stress.run(id, &c, &mut engine.prepare(id.rate)?, out.is_some())?;
        let mut result = json!({"name":c.name,"checks":1,"replay":true,"stress_frames":frames,"max_block_delta":null,"cases":[],"faults":0});
        stress.report(&c, out, &mut result)?;
        return Ok(result);
    }
    for rate in stress::RATES {
        let mut kernel = engine.prepare(rate)?;
        let mut input = Audio::generate(
            "noise",
            0.125 + c.timing.at(rate) as f64 / rate as f64,
            rate,
            1000.,
            0.5,
            17,
        )?;
        input.right.reverse();
        let params = audio::settings(&c, &[])?;
        let (events, side) = stress::excite(&c, &mut input)?;
        let mut reference = input.clone();
        kernel.render_with_side(
            &mut reference,
            audio::Pass {
                params: params.clone(),
                events: &events,
                ..Default::default()
            },
            side.clone(),
        )?;
        ensure!(
            kernel.faults() == 0,
            "invalid output or state at {rate} Hz, default settings"
        );
        for (index, block) in stress::BLOCKS.into_iter().enumerate() {
            let mut probe = input.clone();
            kernel.render_with_side(
                &mut probe,
                audio::Pass {
                    params: params.clone(),
                    block,
                    events: &events,
                    ..Default::default()
                },
                side.clone(),
            )?;
            for (&x, &y) in probe
                .left
                .iter()
                .chain(&probe.right)
                .zip(reference.left.iter().chain(&reference.right))
            {
                ensure!(x.is_finite() && y.is_finite(), "non-finite output");
                max_delta = max_delta.max((x - y).abs());
                ensure!(
                    (x - y).abs() <= 2e-5 * (1. + y.abs()),
                    "block-size variance at {rate} Hz, block {block}: {x} vs {y}"
                );
            }
            ensure!(kernel.faults() == 0, "faults after reset");
            sample_count += probe.frames();
            checks += 1;
            if index == 0 {
                continue;
            }
            for id in StressId::cases(rate, index, c.reads_other) {
                sample_count += stress.run(id, &c, &mut kernel, out.is_some())?;
                checks += 1;
            }
        }
    }
    for case in tests {
        cases.push(run_case(&case, &c, &engine)?.0);
    }
    let mut result = json!({"name":c.name,"checks":checks+cases.len(),"stress_frames":sample_count,"max_block_delta":max_delta,"faults":0,"cases":cases});
    stress.report(&c, out, &mut result)?;
    Ok(result)
}
