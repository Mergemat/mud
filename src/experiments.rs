//! Compare independent conditions on one warm kernel without per-case process
//! launch, recompilation or intermediate WAVs. Every condition gets a reset.
use crate::{
    Audio, Engine, Source, audio,
    compiler::{self, Compiled},
    lab,
};
use anyhow::{Context, Result, ensure};
use clap::Args;
use serde_json::{Value, json};
use std::{collections::BTreeSet, fmt::Write, path::PathBuf};

const MAX_ROWS: usize = 1024;
const FRAME_LIMIT: usize = 240_000_000;

#[derive(Args)]
struct Settings {
    /// Simulate host tempo in quarter notes per minute. Unset uses the processor fallback
    #[arg(long,value_parser=crate::audio::tempo_value)]
    bpm: Option<f64>,
    /// Fixed physical parameter value. Repeat to set more than one
    #[arg(long)]
    set: Vec<String>,
    /// Try id=v1,v2,v3. Repeating --vary builds a Cartesian product
    #[arg(long)]
    vary: Vec<String>,
    #[arg(long, default_value_t = 128)]
    block: usize,
}
struct Point {
    params: Vec<f32>,
    labels: Vec<(String, f32)>,
}

impl Point {
    fn label(&self) -> String {
        self.labels
            .iter()
            .map(|(name, v)| format!("{name}={v}"))
            .collect::<Vec<_>>()
            .join(" ")
    }
}
impl Settings {
    fn points(&self, c: &Compiled) -> Result<Vec<Point>> {
        audio::check_block(self.block)?;
        let params = audio::settings(c, &self.set)?;
        let mut touched = self
            .set
            .iter()
            .filter_map(|a| a.split_once('=').map(|p| p.0))
            .collect::<BTreeSet<_>>();
        ensure!(touched.len() == self.set.len(), "duplicate --set parameter");
        let mut grid = vec![Point {
            params,
            labels: vec![],
        }];
        for item in &self.vary {
            let (id, values) = item
                .split_once('=')
                .context("expected --vary id=value,value")?;
            ensure!(touched.insert(id), "use only one --set or --vary for {id}");
            let choices = values
                .split(',')
                .map(|x| audio::assignment(c, &format!("{id}={}", x.trim())))
                .collect::<Result<Vec<_>>>()?;
            ensure!(
                grid.len() * choices.len() <= MAX_ROWS,
                "grid exceeds {MAX_ROWS} settings"
            );
            let mut expanded = Vec::with_capacity(grid.len() * choices.len());
            for from in &grid {
                for &(i, value) in &choices {
                    let mut params = from.params.clone();
                    params[i] = value;
                    let mut labels = from.labels.clone();
                    labels.push((id.to_owned(), value));
                    expanded.push(Point { params, labels });
                }
            }
            grid = expanded;
        }
        Ok(grid)
    }
}

#[derive(Args)]
pub struct Probe {
    file: PathBuf,
    /// Comma-separated frequencies. Without this flag use five reference tones
    #[arg(long, visible_alias = "freq", value_delimiter = ',')]
    hz: Vec<f64>,
    /// Peak dBFS per tone, comma-separated
    #[arg(
        long,
        visible_alias = "levels",
        value_delimiter = ',',
        allow_hyphen_values = true,
        default_value = "-12"
    )]
    db: Vec<f64>,
    /// Play tones simultaneously and estimate their levels jointly
    #[arg(long)]
    together: bool,
    /// Time to let the effect settle before measuring
    #[arg(long, default_value_t = 0.25)]
    warmup: f64,
    /// Measurement duration excluding warmup and latency
    #[arg(long, default_value_t = 0.25)]
    seconds: f64,
    #[arg(long, default_value_t = 48000)]
    rate: u32,
    #[command(flatten)]
    settings: Settings,
    /// Write a gain versus frequency figure
    #[arg(long, visible_alias = "image")]
    plot: Option<PathBuf>,
}

fn phase(angle: f64) -> f64 {
    (angle.to_degrees() + 180.).rem_euclid(360.) - 180.
}
fn db(value: f64) -> Option<f64> {
    (value > 0. && value.is_finite()).then(|| 20. * value.log10())
}
fn stimulus(tones: &[f64], amp: f64, frames: usize, rate: u32) -> Audio {
    use std::f64::consts::{PI, TAU};
    let mut left = vec![0f32; frames];
    for (i, hz) in tones.iter().enumerate() {
        // Fixed quadratic phases reduce the crest factor of many-tone stimuli.
        let phase = -PI * (i * (i + 1)) as f64 / tones.len() as f64;
        let step = TAU * hz / rate as f64;
        let (s, c) = step.sin_cos();
        let (mut a, mut b) = (0., 0.);
        for (n, sample) in left.iter_mut().enumerate() {
            if n % 4096 == 0 {
                (a, b) = (phase + step * n as f64).sin_cos();
            }
            *sample += (a * amp) as f32;
            (a, b) = (a * c + b * s, b * c - a * s);
        }
    }
    Audio {
        rate,
        right: left.clone(),
        left,
    }
}
pub fn probe(args: &Probe) -> Result<Value> {
    let c = compiler::compile(&args.file)?;
    let points = args.settings.points(&c)?;
    let sr = args.rate;
    let frames = audio::num_frames(args.seconds, sr)?;
    let pre = if args.warmup == 0. {
        0
    } else {
        audio::num_frames(args.warmup, sr)?
    };
    let input_frames = frames + pre;
    let latency = c.latency_samples;
    let mut hz = args.hz.clone();
    if hz.is_empty() {
        hz = [100., 1000., 3200., 8000., 16000.]
            .into_iter()
            .filter(|h| *h < sr as f64 / 2.)
            .collect();
    }
    ensure!(
        hz.len() <= 64 && hz.iter().all(|f| *f > 0. && *f < sr as f64 / 2.),
        "supply up to 64 tones above DC and below Nyquist"
    );
    ensure!(
        args.db.iter().all(|v| (-140.0..=12.).contains(v)),
        "--db expects -140..12 dBFS"
    );
    let count = hz.len() * args.db.len() * points.len();
    ensure!(
        count > 0 && count <= MAX_ROWS,
        "use 1..{MAX_ROWS} tone measurements"
    );
    ensure!(
        (input_frames + latency) * count <= FRAME_LIMIT && input_frames + latency <= 24_000_000,
        "use fewer tones, settings or shorter captures"
    );
    let engine = Engine::load(&c)?;
    let mut k = engine.prepare(sr)?;
    k.set_tempo(args.settings.bpm)?;
    let mut rows = Vec::with_capacity(count);
    let mut runs = 0;
    let mut recovered = 0;
    let bundle = if args.together { hz.len() } else { 1 };
    let mut high = 0f64;
    for (level, &input_db) in args.db.iter().enumerate() {
        let amp = 10_f64.powf(input_db / 20.);
        for tones in hz.chunks(bundle) {
            // Continue exciting the processor while the final analyzed frames
            // emerge. A zero flush would create a turn-off transient inside
            // the measurement for look-ahead and spectral processors.
            let input = stimulus(tones, amp, input_frames + latency, sr);
            let top = input
                .left
                .iter()
                .fold(0f64, |m, &v| m.max((v as f64).abs()));
            high = high.max(top);
            let dry = lab::carriers(&input.left[pre..input_frames], sr, tones)?;
            for (id, point) in points.iter().enumerate() {
                let mut wet = input.clone();
                k.reset();
                audio::run(
                    &mut k,
                    &mut wet,
                    point.params.clone(),
                    args.settings.block,
                    &[],
                    None,
                )?;
                let left = &wet.left[pre + latency..];
                let right = &wet.right[pre + latency..];
                let l = lab::carriers(left, sr, tones)?;
                let r = lab::carriers(right, sr, tones)?;
                let peak = left
                    .iter()
                    .chain(right)
                    .fold(0f64, |m, &x| m.max((x as f64).abs()));
                let faults = k.faults();
                let harmonics = if tones.len() == 1 {
                    lab::harmonics(left, sr, tones[0]).ok()
                } else {
                    None
                };
                let series = level * points.len() + id;
                for (idx, &h) in tones.iter().enumerate() {
                    let (a, b) = dry[idx];
                    let measure = |(x, y): (f64, f64)| {
                        let audible = x > peak * 1e-10 && x > 1e-14;
                        json!({"amplitude":x,"dbfs":db(x),"gain_db":if audible {db(x/a)}else{None},"phase_deg":audible.then(||phase(y-b))})
                    };
                    let mut row = json!({"series":series,"settings":point.label(),"input_dbfs":input_db,
                        "input_peak":top,"hz":h,"left":measure(l[idx]),"right":measure(r[idx]),"peak":peak,"faults":faults});
                    if let Some(m) = &harmonics {
                        for key in ["thd_db", "thdn_db", "alias_candidate_dbc"] {
                            row[key] = m[key].clone();
                        }
                        row["warnings"] = m["summary"]["warnings"].clone();
                    }
                    rows.push(row);
                }
                recovered += faults;
                runs += 1;
            }
        }
    }
    rows.sort_by_key(|row| row["series"].as_u64());
    let mut report = json!({"name":c.name,"kernel_hash":engine.hash,"rate":sr,"block":args.settings.block,
        "aligned":true,"latency_samples":latency,"warmup_frames":pre,"frames":frames,"together":args.together,
        "runs":runs,"faults":recovered,"input_peak":high,"bpm":args.settings.bpm,"fixed":args.settings.set,"count":count,"rows":rows});
    if let Some(p) = &args.plot {
        crate::protect(&args.file, p)?;
        crate::plots::probe(&args.file, &report, p)?;
        report["plot"] = json!(p);
    }
    Ok(report)
}

#[derive(Args)]
pub struct Sweep {
    file: PathBuf,
    /// Evaluate the same source WAV at all settings
    #[arg(long, conflicts_with = "signal")]
    input: Option<PathBuf>,
    /// Built-in signal, defaults to demo
    #[arg(long)]
    signal: Option<String>,
    #[command(flatten)]
    source: Source,
    #[arg(long, default_value_t = 0.)]
    tail: f64,
    #[command(flatten)]
    settings: Settings,
    /// Compare loudness, peak and stereo metrics in setting order
    #[arg(long, visible_alias = "image")]
    plot: Option<PathBuf>,
}

pub fn sweep(args: &Sweep) -> Result<Value> {
    let c = compiler::compile(&args.file)?;
    let settings = args.settings.points(&c)?;
    ensure!(
        !args.settings.vary.is_empty(),
        "pass --vary id=value,value to compare settings"
    );
    let mut input = if let Some(path) = &args.input {
        let mut a = Audio::read(path)?;
        ensure!(
            args.source.rate.is_none_or(|sr| a.rate == sr),
            "rate does not match the input WAV"
        );
        ensure!(
            args.source.amp == 0.5 && args.source.freq == 1000. && args.source.seed == 1,
            "--amp, --freq and --seed apply to generated signals"
        );
        a.slice(0., args.source.seconds)?;
        a
    } else {
        let signal = args.signal.as_deref().unwrap_or("demo");
        Audio::generate(
            signal,
            args.source
                .seconds
                .unwrap_or(if signal == "demo" { 10. } else { 2. }),
            args.source.rate.unwrap_or(48000),
            args.source.freq,
            args.source.amp,
            args.source.seed,
        )?
    };
    input.tail(args.tail)?;
    let n = input.frames();
    let latency = c.latency_samples;
    if latency > 0 {
        input.tail(latency as f64 / input.rate as f64)?;
    }
    ensure!(
        input.frames() * settings.len() <= FRAME_LIMIT,
        "over {FRAME_LIMIT} total frames. Use a shorter source or smaller grid"
    );
    let engine = Engine::load(&c)?;
    let mut k = engine.prepare(input.rate)?;
    k.set_tempo(args.settings.bpm)?;
    let mut rows = Vec::with_capacity(settings.len());
    let mut total_faults = 0;
    let mut clips = 0usize;
    for point in settings {
        k.reset();
        let mut wet = input.clone();
        let name = point.label();
        audio::run(
            &mut k,
            &mut wet,
            point.params,
            args.settings.block,
            &[],
            None,
        )?;
        let m = lab::analyze(&wet.left[latency..], &wet.right[latency..], wet.rate)?;
        let mut row = json!({"settings":name,"faults":k.faults()});
        for key in [
            "peak",
            "peak_dbfs",
            "rms_dbfs",
            "lufs",
            "true_peak_dbtp",
            "clipped_samples",
            "correlation",
            "width",
            "crest_db",
            "centroid_hz",
        ] {
            row[key] = m[key].clone();
        }
        row["mono_loss_db"] = m["dynamics"]["mono_loss_db"].clone();
        row["warnings"] = m["dynamics"]["warnings"].clone();
        clips += usize::from(m["clipped_samples"].as_u64().unwrap_or(0) > 0);
        total_faults += k.faults();
        rows.push(row);
    }
    let bounds = |key: &str| -> Value {
        let values = || {
            rows.iter()
                .filter_map(|v| v[key].as_f64().map(|n| (n, &v["settings"])))
        };
        let min = values().min_by(|a, b| a.0.total_cmp(&b.0));
        let max = values().max_by(|a, b| a.0.total_cmp(&b.0));
        json!({"min":min,"max":max})
    };
    let ranges = json!({"lufs":bounds("lufs"),"true_peak_dbtp":bounds("true_peak_dbtp"),"rms_dbfs":bounds("rms_dbfs"),"mono_loss_db":bounds("mono_loss_db"),"correlation":bounds("correlation")});
    let mut report = json!({"name":c.name,"kernel_hash":engine.hash,"rate":input.rate,"frames":n,"block":args.settings.block,
        "aligned":true,"latency_samples":latency,"faults":total_faults,"clipped_settings":clips,
        "bpm":args.settings.bpm,"fixed":args.settings.set,"count":rows.len(),"ranges":ranges,"rows":rows});
    if let Some(p) = &args.plot {
        crate::protect(&args.file, p)?;
        if let Some(input) = &args.input {
            crate::protect(input, p)?;
        }
        crate::plots::sweep(&args.file, &report, p)?;
        report["plot"] = json!(p);
    }
    Ok(report)
}

fn number(v: &Value) -> String {
    v.as_f64()
        .map(|f| {
            if f.abs() < 0.005 {
                "0.00".to_owned()
            } else {
                format!("{f:.2}")
            }
        })
        .unwrap_or_else(|| "–".into())
}
fn rows(v: &Value) -> &[Value] {
    v["rows"].as_array().expect("experiment rows")
}
pub fn probe_text(v: &Value) -> String {
    let joined = v["together"] == true;
    let mut out = format!(
        "{} Hz   {}   {} {}   latency removed {} samples   faults {}",
        v["rate"],
        if joined { "simultaneous" } else { "isolated" },
        v["runs"],
        if v["runs"] == 1 { "run" } else { "runs" },
        v["latency_samples"],
        v["faults"]
    );
    if v["input_peak"].as_f64().is_some_and(|n| n > 1.) {
        let _ = write!(
            out,
            "\n! summed input peak {:.3} exceeds full scale",
            v["input_peak"].as_f64().unwrap()
        );
    }
    let results = rows(v);
    // Give large grids a compact transfer table, with every condition
    // identified. Smaller probes also show phase and distortion in place.
    let series = results
        .last()
        .and_then(|r| r["series"].as_u64())
        .unwrap_or(0) as usize
        + 1;
    if results.len() > 10 && series > 1 {
        let width = results.len() / series;
        let _ = write!(
            out,
            "\nL gain in dB by frequency. Full rows include R, phase and distortion."
        );
        for (i, chunk) in results.chunks(width).enumerate() {
            let _ = write!(
                out,
                "\n{}  {} dBFS/tone  {}",
                i + 1,
                number(&chunk[0]["input_dbfs"]),
                chunk[0]["settings"].as_str().unwrap_or("")
            );
            if i + 1 >= 8 && i + 1 < series {
                let _ = write!(
                    out,
                    "\n{} more groups. Use --save grid.json",
                    series - i - 1
                );
                break;
            }
        }
        let _ = write!(out, "\n{:>9}", "Hz");
        for i in 1..=series.min(8) {
            let _ = write!(out, " {i:>8}");
        }
        for i in 0..width {
            let _ = write!(out, "\n{:>9}", number(&results[i]["hz"]));
            for chunk in results.chunks(width).take(8) {
                let _ = write!(out, " {:>8}", number(&chunk[i]["left"]["gain_db"]));
            }
        }
        if series > 8 {
            out.push_str("\nFirst eight groups shown. Use --save for all.");
        }
        return out;
    }
    let mut prev = Value::Null;
    for row in rows(v) {
        if prev != row["series"] {
            let _ = write!(
                out,
                "\n{} dBFS/tone  {}\n       Hz   gain dB L         R   phase L°",
                number(&row["input_dbfs"]),
                row["settings"].as_str().unwrap_or("")
            );
            if !joined {
                out.push_str("   THD L dB   THD+N L");
            }
            prev = row["series"].clone();
        }
        let _ = write!(
            out,
            "\n{:>9} {:>11} {:>9} {:>10}",
            number(&row["hz"]),
            number(&row["left"]["gain_db"]),
            number(&row["right"]["gain_db"]),
            number(&row["left"]["phase_deg"])
        );
        if !joined {
            let _ = write!(
                out,
                " {:>10} {:>9}",
                number(&row["thd_db"]),
                number(&row["thdn_db"])
            );
        }
        if out.len() > 1060 {
            break;
        }
    }
    out
}
pub fn sweep_text(v: &Value) -> String {
    let mut out = format!(
        "{} settings   {} Hz   clipped {}   faults {}",
        v["count"], v["rate"], v["clipped_settings"], v["faults"]
    );
    for (name, unit) in [
        ("lufs", "LUFS"),
        ("true_peak_dbtp", "dBTP"),
        ("mono_loss_db", "mono loss dB"),
    ] {
        let b = &v["ranges"][name];
        if b["min"].is_array() {
            let _ = write!(
                out,
                "\n{unit}  {} ({}) .. {} ({})",
                number(&b["min"][0]),
                b["min"][1].as_str().unwrap_or(""),
                number(&b["max"][0]),
                b["max"][1].as_str().unwrap_or("")
            );
        }
    }
    out.push_str("\n    LUFS      dBTP   RMS dBFS      corr    settings");
    for row in rows(v) {
        let _ = write!(
            out,
            "\n{:>8} {:>9} {:>10} {:>9}    {}",
            number(&row["lufs"]),
            number(&row["true_peak_dbtp"]),
            number(&row["rms_dbfs"]),
            number(&row["correlation"]),
            row["settings"].as_str().unwrap_or("")
        );
        if out.len() > 1060 {
            break;
        }
    }
    out
}
