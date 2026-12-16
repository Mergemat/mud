//! Reproducible execution tests and callback timing. No printing or allocation
//! occurs inside the timed block. Inputs are replenished before each measurement.
use crate::{
    audio::{self, Audio},
    compiler::{self, Compiled},
    lab,
    native::Engine,
};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, hint::black_box, path::Path, time::Instant};

fn distribution(mut ns: Vec<u64>) -> Value {
    ns.sort_unstable();
    let percentile = |frac: f64| ns[((ns.len() - 1) as f64 * frac).round() as usize];
    let mean = ns.iter().map(|v| *v as f64).sum::<f64>() / ns.len() as f64;
    json!({"mean":mean,"min":ns[0],"p50":percentile(0.5),"p95":percentile(0.95),"p99":percentile(0.99),"p999":percentile(0.999),"max":ns.last()})
}

pub fn bench(
    path: &Path,
    rate: u32,
    block: usize,
    iterations: usize,
    sets: &[String],
    automate: bool,
    bpm: Option<f64>,
) -> Result<Value> {
    audio::check_rate(rate)?;
    audio::check_block(block)?;
    ensure!(
        (10..=2_000_000).contains(&iterations) && iterations * block <= 1_000_000_000,
        "use 10..2000000 iterations and at most a billion frames"
    );
    let compiled = compiler::compile(path)?;
    let mut times = Vec::with_capacity(100);
    for _ in 0..100 {
        let t = Instant::now();
        let c = compiler::compile(path)?;
        times.push(t.elapsed().as_nanos() as u64);
        black_box(c);
    }
    let params = audio::settings(&compiled, sets)?;
    let changes = compiled
        .params
        .iter()
        .map(|p| 0.75 * p.default + 0.25 * p.max)
        .collect::<Vec<_>>();
    let engine = Engine::load(&compiled)?;
    let t = Instant::now();
    let mut k = engine.prepare(rate)?;
    k.set_tempo(bpm)?;
    let setup_us = t.elapsed().as_secs_f64() * 1e6;
    let frames = (rate as usize * 2).max(block * 2);
    let source = Audio::generate("noise", frames as f64 / rate as f64, rate, 1000., 0.45, 43)?;
    let mut left = vec![0f32; block];
    let mut right = left.clone();
    let mut ns = Vec::with_capacity(iterations);
    let deadline = block as f64 * 1e9 / rate as f64;
    let warmup = (rate as usize * 2).div_ceil(block).max(64);
    let mut checksum = 0.0;
    for i in 0..iterations + warmup {
        let offset = (i * block) % (frames - block + 1);
        left.copy_from_slice(&source.left[offset..offset + block]);
        right.copy_from_slice(&source.right[frames - offset - block..frames - offset]);
        let p = if automate && i % 2 == 1 {
            &changes
        } else {
            &params
        };
        let t = Instant::now();
        k.process(&mut left, &mut right, p, None);
        let elapsed = t.elapsed().as_nanos() as u64;
        if i >= warmup {
            ns.push(elapsed);
        }
        checksum += black_box(left[i % block]) as f64;
    }
    let faults = k.faults();
    ensure!(
        faults == 0 && checksum.is_finite(),
        "benchmark detected {faults} invalid sample(s)"
    );
    let misses = ns.iter().filter(|&&v| v as f64 >= deadline).count();
    let stats = distribution(ns);
    let mean = stats["mean"].as_f64().unwrap();
    Ok(
        json!({"name":compiled.name,"kernel_hash":engine.hash,"rate":rate,"block":block,"iterations":iterations,"automated":automate,"bpm":bpm,
        "warmup_blocks":warmup,"callback_ns":stats,"compile_ns":distribution(times),"cache_hit":engine.cached,
        "native_load_ms":engine.load_ms,"prepare_us":setup_us,"ns_per_stereo_frame":mean/block as f64,
        "realtime_x":deadline/mean,"mean_budget_pct":100.*mean/deadline,"deadline_ns":deadline,
        "deadline_misses":misses,"faults":faults,"checksum":checksum,"scope":"in-process stereo kernel only"}),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    name: String,
    signal: String,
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
    amp: Option<f32>,
    freq: Option<f64>,
    expect: BTreeMap<String, [f64; 2]>,
}

fn run_case(case: &Case, c: &Compiled, engine: &Engine) -> Result<Value> {
    let mut audio = Audio::generate(
        &case.signal,
        case.seconds.unwrap_or(1.),
        case.rate.unwrap_or(48000),
        case.freq.unwrap_or(1000.),
        case.amp.unwrap_or(0.5),
        1,
    )?;
    let events = audio::events(c, &case.at, &audio)?;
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
    k.render(
        &mut audio,
        audio::Pass {
            params: audio::settings(c, &case.set)?,
            block: case.block.unwrap_or(128),
            bpm: case.bpm,
            events: &events,
            tap,
            timing: audio::Timing::align(case.align),
        },
    )?;
    let mut metrics = lab::analyze(&audio.left, &audio.right, audio.rate)?;
    metrics["latency_samples"] = json!(c.latency_samples);
    metrics["faults"] = json!(k.faults());
    ensure!(!case.expect.is_empty(), "no assertions in {}", case.name);
    let mut values = BTreeMap::new();
    for (id, [lo, hi]) in &case.expect {
        let v = id
            .split('.')
            .try_fold(&metrics, |x, key| match key.parse::<usize>() {
                Ok(i) => x.get(i),
                Err(_) => x.get(key),
            })
            .and_then(Value::as_f64)
            .with_context(|| format!("{}: unknown or undefined metric {id}", case.name))?;
        ensure!(
            v >= *lo && v <= *hi,
            "{}: {id} was {v}, expected {lo}..{hi}",
            case.name
        );
        values.insert(id, v);
    }
    ensure!(
        k.faults() == 0,
        "{}: {} recovered faults",
        case.name,
        k.faults()
    );
    Ok(json!({"name":case.name,"values":values}))
}

pub fn test(path: &Path, suite: Option<&Path>) -> Result<Value> {
    let c = compiler::compile(path)?;
    let engine = Engine::load(&c)?;
    let mut cases = vec![];
    let mut sample_count = 0;
    let mut biggest = 0f32;
    let mut max_delta = 0f32;
    let mut checks = 0;
    for rate in [44100, 48000, 96000, 192000] {
        let mut kernel = engine.prepare(rate)?;
        let mut input = Audio::generate(
            "noise",
            0.125 + c.latency_samples as f64 / rate as f64,
            rate,
            1000.,
            0.5,
            17,
        )?;
        input.right.reverse();
        let params = audio::settings(&c, &[])?;
        let mut reference = input.clone();
        kernel.render(
            &mut reference,
            audio::Pass {
                params: params.clone(),
                ..Default::default()
            },
        )?;
        ensure!(
            kernel.faults() == 0,
            "invalid output or state at {rate} Hz, default settings"
        );
        for (index, block) in [1, 31, 64, 257, 1024].into_iter().enumerate() {
            let mut probe = input.clone();
            kernel.render(
                &mut probe,
                audio::Pass {
                    params: params.clone(),
                    block,
                    ..Default::default()
                },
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
            // Cover both boundaries at every rate, including live changes.
            let mut probe = Audio::generate(
                "noise",
                if index == 1 { 1.0 } else { 0.08 } + c.latency_samples as f64 / rate as f64,
                rate,
                1000.,
                0.6,
                29,
            )?;
            let mut values = params.clone();
            let mut events = vec![];
            for (i, p) in c.params.iter().enumerate() {
                let (v1, v2) = if (i * index + index / 2) % 2 == 0 {
                    (p.min, p.max)
                } else {
                    (p.max, p.min)
                };
                values[i] = v1;
                events.push((probe.frames() / 3, audio::Change::Control(i, v2)));
            }
            kernel.render(
                &mut probe,
                audio::Pass {
                    params: values,
                    block,
                    events: &events,
                    ..Default::default()
                },
            )?;
            ensure!(
                kernel.faults() == 0,
                "{} non-finite recoveries in automation at {rate} Hz, block {block}",
                kernel.faults()
            );
            for &v in probe.left.iter().chain(&probe.right) {
                ensure!(v.is_finite(), "non-finite output");
                biggest = biggest.max(v.abs());
            }
            sample_count += probe.frames();
            checks += 1;
        }
    }
    let sibling = path.with_extension("test.json");
    if let Some(p) = suite.or_else(|| sibling.exists().then_some(sibling.as_path())) {
        let tests: Vec<Case> = serde_json::from_slice(&std::fs::read(p)?)
            .with_context(|| format!("reading test suite {}", p.display()))?;
        ensure!(!tests.is_empty(), "empty suite");
        for case in tests {
            cases.push(run_case(&case, &c, &engine)?);
        }
    }
    Ok(
        json!({"name":c.name,"checks":checks+cases.len(),"stress_frames":sample_count,"max_block_delta":max_delta,"stress_peak":biggest,"faults":0,"cases":cases}),
    )
}
