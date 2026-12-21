//! Compare independent conditions on one warm library without per-case process
//! launch, recompilation or intermediate WAVs. Every condition gets a reset.
use crate::{
    Audio, Engine, Source,
    audio::{self, MAX_WINDOWS, Window},
    compiler::{self, Compiled},
    lab,
    native::Instance,
};
use anyhow::{Context, Result, ensure};
use clap::Args;
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fmt::Write,
    ops::Range,
    path::PathBuf,
    sync::{
        OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};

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
    /// Seconds to settle before measuring. Omit with --window
    #[arg(long, default_value_t = 0.25)]
    warmup: f64,
    /// Duration excluding warmup and latency. Omit with --window
    #[arg(long, default_value_t = 0.25)]
    seconds: f64,
    /// Seconds from tone onset, e.g. 0.003..0.015,0.5..0.58. One continuous pass
    #[arg(long, value_delimiter = ',', conflicts_with_all = ["warmup", "seconds"])]
    window: Vec<Window>,
    /// Sample rates in Hz. Comma-separated or repeated
    #[arg(long, value_delimiter = ',', default_value = "48000")]
    rate: Vec<u32>,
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

struct Capture {
    rate: u32,
    windows: Vec<Range<usize>>,
    // Sustain the input through the latency flush. A zero pad would introduce
    // a turn-off transient in look-ahead and spectral measurements.
    end: usize,
    excitation: usize,
}

impl Capture {
    fn new(args: &Probe, rate: u32, latency: usize) -> Result<Self> {
        audio::check_rate(rate)?;
        let windows = if args.window.is_empty() {
            let len = audio::num_frames(args.seconds, rate)?;
            let pre = if args.warmup == 0. {
                0
            } else {
                audio::num_frames(args.warmup, rate)?
            };
            std::iter::once(pre..pre + len).collect()
        } else {
            args.window
                .iter()
                .map(|w| w.frames(rate))
                .collect::<Result<Vec<_>>>()?
        };
        let end = windows.iter().map(|w| w.end).max().unwrap();
        let excitation = end + latency;
        ensure!(
            excitation <= 24_000_000,
            "use fewer tones, settings or shorter captures"
        );
        Ok(Self {
            rate,
            windows,
            end,
            excitation,
        })
    }

    fn fits(&self, hz: f64) -> bool {
        let f = hz / self.rate as f64;
        self.windows.iter().all(|w| {
            let n = w.len() as f64;
            n >= 8. && f * n >= 3. && (0.5 - f) * n > 0.5
        })
    }
}

// All frequencies in an interval are estimated jointly, including a DC term.
// Comparing to the same interval of the dry signal cancels phase at its start.
fn measure_window(
    wet: &Audio,
    interval: &Range<usize>,
    tones: &[f64],
    dry: &[(f64, f64)],
    mut row: Value,
    rows: &mut Vec<Value>,
) -> Result<()> {
    let left = &wet.left[interval.clone()];
    let right = &wet.right[interval.clone()];
    let l = lab::carriers(left, wet.rate, tones)?;
    let r = lab::carriers(right, wet.rate, tones)?;
    let peak = left
        .iter()
        .chain(right)
        .fold(0f64, |m, &x| m.max((x as f64).abs()));
    row["peak"] = json!(peak);
    if tones.len() == 1
        && let Ok(m) = lab::harmonics(left, wet.rate, tones[0])
    {
        for key in ["thd_db", "thdn_db", "alias_candidate_dbc"] {
            row[key] = m[key].clone();
        }
        row["warnings"] = m["summary"]["warnings"].clone();
    }
    for (idx, &h) in tones.iter().enumerate() {
        let (a, b) = dry[idx];
        let measure = |(x, y): (f64, f64)| {
            let audible = x > peak * 1e-10 && x > 1e-14;
            json!({"amplitude":x,"dbfs":db(x),"gain_db":if audible {db(x/a)}else{None},"phase_deg":audible.then(||phase(y-b))})
        };
        row["hz"] = json!(h);
        row["left"] = measure(l[idx]);
        row["right"] = measure(r[idx]);
        rows.push(row.clone());
    }
    Ok(())
}

pub fn probe(args: &Probe) -> Result<Value> {
    let c = compiler::compile(&args.file)?;
    let points = args.settings.points(&c)?;
    ensure!(
        args.rate.len() <= 16 && args.rate.iter().collect::<BTreeSet<_>>().len() == args.rate.len(),
        "choose 1..16 distinct sample rates"
    );
    ensure!(
        args.window.len() <= MAX_WINDOWS,
        "choose at most {MAX_WINDOWS} windows"
    );
    let captures = args
        .rate
        .iter()
        .map(|&rate| Capture::new(args, rate, c.timing.at(rate)))
        .collect::<Result<Vec<_>>>()?;
    let window_count = args.window.len().max(1);
    let nyquist = f64::from(*args.rate.iter().min().unwrap()) / 2.;
    let mut hz = args.hz.clone();
    if hz.is_empty() {
        hz = [100., 1000., 3200., 8000., 16000.]
            .into_iter()
            .filter(|&h| {
                h < nyquist && (args.window.is_empty() || captures.iter().all(|c| c.fits(h)))
            })
            .collect();
        ensure!(
            !hz.is_empty(),
            "no reference tone fits every window. Use a longer window or supply --hz"
        );
    }
    ensure!(
        hz.len() <= 64 && hz.iter().all(|&f| f > 0. && f < nyquist),
        "supply up to 64 tones above DC and below Nyquist"
    );
    ensure!(
        args.db.iter().all(|v| (-140.0..=12.).contains(v)),
        "--db expects -140..12 dBFS"
    );
    let per_group = args
        .db
        .len()
        .saturating_mul(points.len())
        .saturating_mul(hz.len());
    let count = per_group.saturating_mul(captures.len() * window_count);
    ensure!(
        count > 0 && count <= MAX_ROWS,
        "use 1..{MAX_ROWS} tone measurements"
    );
    // Bound both rendering and fitting work. Overlapping windows reuse audio
    // but still require separate fits. The single-interval limit is unchanged.
    let mut work = 0usize;
    for cap in &captures {
        let fitted = cap.windows.iter().map(Range::len).sum::<usize>();
        work = work.saturating_add(cap.excitation.max(fitted).saturating_mul(per_group));
        ensure!(
            work <= FRAME_LIMIT,
            "use fewer tones, settings or shorter captures"
        );
        if !args.window.is_empty() {
            for &h in &hz {
                ensure!(
                    cap.fits(h),
                    "{h} Hz needs at least three cycles, eight samples and space below Nyquist in every window at {} Hz. Use a longer window",
                    cap.rate
                );
            }
        }
    }

    let engine = Engine::load(&c)?;
    let mut rows = Vec::with_capacity(count);
    let mut runs = 0;
    let mut recovered = 0;
    let bundle = if args.together { hz.len() } else { 1 };
    let mut high = 0f64;
    for (rate_id, cap) in captures.iter().enumerate() {
        let sr = cap.rate;
        let mut k = engine.prepare(sr)?;
        for (level, &input_db) in args.db.iter().enumerate() {
            let amp = 10_f64.powf(input_db / 20.);
            for tones in hz.chunks(bundle) {
                let input = stimulus(tones, amp, cap.excitation, sr);
                let top = input
                    .left
                    .iter()
                    .fold(0f64, |m, &v| m.max((v as f64).abs()));
                high = high.max(top);
                let dry = cap
                    .windows
                    .iter()
                    .map(|w| lab::carriers(&input.left[w.clone()], sr, tones))
                    .collect::<Result<Vec<_>>>()?;
                let mut wet = input.clone();
                for (id, point) in points.iter().enumerate() {
                    if id > 0 {
                        wet.left.clone_from(&input.left);
                        wet.right.clone_from(&input.right);
                    }
                    k.render(
                        &mut wet,
                        audio::Pass {
                            params: point.params.clone(),
                            block: args.settings.block,
                            bpm: args.settings.bpm,
                            timing: audio::Timing::AlignedUntil(cap.end),
                            ..Default::default()
                        },
                    )?;
                    let faults = k.faults();
                    recovered += faults;
                    runs += 1;
                    let group = (rate_id * args.db.len() + level) * points.len() + id;
                    for (window, interval) in cap.windows.iter().enumerate() {
                        let row = json!({
                            "series":group * window_count + window,"settings":point.label(),"input_dbfs":input_db,
                            "input_peak":top,"faults":faults,"rate":sr,"window":window,
                            "start_frame":interval.start,"end_frame":interval.end,
                            "start_s":interval.start as f64 / sr as f64,"end_s":interval.end as f64 / sr as f64
                        });
                        measure_window(&wet, interval, tones, &dry[window], row, &mut rows)?;
                    }
                }
            }
        }
    }
    rows.sort_by_key(|row| row["series"].as_u64());
    let mut report = json!({"name":c.name,"kernel_hash":engine.hash,"block":args.settings.block,
        "aligned":true,"latency_samples":c.latency_samples,"together":args.together,
        "runs":runs,"faults":recovered,"input_peak":high,"bpm":args.settings.bpm,"fixed":args.settings.set,"count":count});
    report["rows"] = Value::Array(rows);
    if let [capture] = captures.as_slice() {
        report["rate"] = json!(capture.rate);
        report["latency_samples"] = json!(c.timing.at(capture.rate));
        if let [span] = capture.windows.as_slice() {
            report["warmup_frames"] = json!(span.start);
            report["frames"] = json!(span.len());
        }
    }
    if captures.len() > 1 || !args.window.is_empty() {
        report["rates"] = json!(args.rate);
        let delays: Vec<_> = args.rate.iter().map(|&r| c.timing.at(r)).collect();
        report["latency_samples"] = if delays.iter().all(|&d| d == delays[0]) {
            json!(delays[0])
        } else {
            Value::Null
        };
        report["latency_by_rate"] = json!(delays);
        report["window_count"] = json!(window_count);
    }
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
    /// Compare one or more WAVs in order at their own rates, before generated signals
    #[arg(long)]
    input: Vec<PathBuf>,
    /// Repeat for multiple signals. Defaults to demo when there are no WAVs
    #[arg(long)]
    signal: Vec<String>,
    /// A JSON array of named {name, set} presets, instead of --vary
    #[arg(long, conflicts_with = "vary")]
    pub presets: Option<PathBuf>,
    /// Write short, matched dry/wet comparisons to a new directory
    #[arg(long)]
    clips: Option<PathBuf>,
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

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Preset {
    name: String,
    set: std::collections::BTreeMap<String, PresetValue>,
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum PresetValue {
    Number(f32),
    Choice(String),
}

impl Sweep {
    fn conditions(&self, c: &Compiled) -> Result<Vec<(String, Vec<f32>)>> {
        let points = self.settings.points(c)?;
        let Some(bank) = &self.presets else {
            ensure!(
                !self.settings.vary.is_empty(),
                "pass --vary id=value,value or --presets FILE.json to compare settings"
            );
            return Ok(points.into_iter().map(|p| (p.label(), p.params)).collect());
        };
        ensure!(
            std::fs::metadata(bank)?.len() <= 1024 * 1024,
            "preset file exceeds one MiB"
        );
        let presets: Vec<Preset> = serde_json::from_slice(&std::fs::read(bank)?)
            .context("expected a JSON array of presets with name and set")?;
        ensure!(
            !presets.is_empty() && presets.len() <= MAX_ROWS,
            "choose 1..{MAX_ROWS} presets"
        );
        let mut names = BTreeSet::new();
        let mut bank = Vec::with_capacity(presets.len());
        for preset in presets {
            let name = preset.name;
            ensure!(
                name.trim() == name
                    && !name.is_empty()
                    && name.chars().count() <= 64
                    && !name.contains(char::is_control),
                "preset names need 1..64 printable characters, no surrounding spaces"
            );
            ensure!(names.insert(name.clone()), "duplicate preset name {name}");
            let mut params = points[0].params.clone();
            for (id, value) in preset.set {
                ensure!(
                    !self
                        .settings
                        .set
                        .iter()
                        .any(|x| x.split_once('=').is_some_and(|(k, _)| k == id)),
                    "preset {name} conflicts with --set {id}"
                );
                let value =
                    match value {
                        PresetValue::Number(number) => number.to_string(),
                        PresetValue::Choice(label) => {
                            ensure!(
                                c.params.iter().any(|p| p.id == id
                                    && p.choices.iter().any(|opt| opt.label == label)),
                                "preset {name} has unknown choice {id}={label}"
                            );
                            label
                        }
                    };
                let (k, x) = audio::assignment(c, &format!("{id}={value}"))
                    .with_context(|| format!("preset {name}"))?;
                params[k] = x;
            }
            bank.push((name, params));
        }
        Ok(bank)
    }
}

// Keep only one source in memory. The worker budget covers an aligned stereo
// copy, metering (including the three-second loudness ring), A/B clips and
// scratch space. Durations aren't part of the public buffer metadata, so
// reserve the compiler's full 120 s/channel limit, including oversampling.
fn sweep_workers(c: &Compiled, input: &Audio, jobs: usize) -> usize {
    if jobs == 1 || jobs * input.frames() < 32_768 {
        return 1;
    }
    let rate = input.rate as usize;
    let buffers = c
        .symbols
        .as_array()
        .is_none_or(|s| s.iter().any(|v| v["kind"] == "buffer"));
    let delay = if buffers { 120 * rate * 8 } else { 0 };
    let per_worker = 8 * (input.frames() + c.timing.at(input.rate)) + delay + 64 * rate + (8 << 20);
    let limit = (256 << 20) / per_worker;
    let cores = thread::available_parallelism().map_or(1, usize::from);
    jobs.min(cores).min(limit).clamp(1, 4)
}

// Claim settings in order and publish only completed rows into their original
// slots. Native instances never leave the thread on which they were prepared.
fn sweep_source(
    engine: &Engine,
    input: &Audio,
    jobs: usize,
    workers: usize,
    measure: impl Fn(usize, &mut Instance<'_>, &mut Audio) -> Result<Value> + Sync,
) -> Result<Vec<Value>> {
    let primary = engine.prepare(input.rate)?;
    let next = AtomicUsize::new(0);
    let slots: Vec<_> = (0..jobs).map(|_| OnceLock::new()).collect();
    let work = |mut k: Instance<'_>| {
        let capacity = input.frames() + k.latency_samples();
        let mut wet = Audio {
            left: Vec::with_capacity(capacity),
            right: Vec::with_capacity(capacity),
            rate: input.rate,
        };
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            if i >= jobs {
                break;
            }
            wet.left.clone_from(&input.left);
            wet.right.clone_from(&input.right);
            let result = measure(i, &mut k, &mut wet);
            if result.is_err() {
                // Earlier settings are already claimed. Finish them so the
                // caller gets the first error in the same order as serial.
                next.store(jobs, Ordering::Relaxed);
            }
            slots[i].set(result).expect("unique sweep setting");
        }
    };
    thread::scope(|scope| {
        // The calling thread always participates. Missing helper threads or
        // kernels simply leave more work for the remaining participants.
        for _ in 1..workers {
            let spawn = thread::Builder::new().spawn_scoped(scope, || {
                if let Ok(k) = engine.prepare(input.rate) {
                    work(k);
                }
            });
            if spawn.is_err() {
                break;
            }
        }
        work(primary);
    });
    slots
        .into_iter()
        .map(|s| s.into_inner().expect("claimed sweep setting"))
        .collect()
}

pub fn sweep(args: &Sweep) -> Result<Value> {
    use std::fs;
    let c = compiler::compile(&args.file)?;
    let settings = args.conditions(&c)?;
    let count = (args.input.len() + args.signal.len()).max(1);
    ensure!(
        settings.len() * count <= MAX_ROWS,
        "grid exceeds {MAX_ROWS} total settings × inputs"
    );
    let staging = if let Some(dir) = &args.clips {
        ensure!(!dir.try_exists()?, "--clips needs a new directory");
        let parent = audio::parent_dir(dir);
        fs::create_dir_all(parent)?;
        Some(tempfile::tempdir_in(parent)?)
    } else {
        None
    };
    let engine = Engine::load(&c)?;
    let mut latencies = BTreeSet::new();
    let mut rows = Vec::with_capacity(settings.len() * count);
    let mut sources = Vec::with_capacity(count);
    let mut total_frames = 0;
    let mut total_faults = 0;
    let mut clips = 0usize;
    let mut clipped_presets = BTreeSet::new();
    for index in 0..count {
        let (mut input, label) = if let Some(path) = args.input.get(index) {
            (
                args.source.read_input(path, 0., !args.signal.is_empty())?,
                path.display().to_string(),
            )
        } else {
            let signal = args
                .signal
                .get(index - args.input.len())
                .map(String::as_str)
                .unwrap_or("demo");
            let duration = if signal == "demo" { 10. } else { 2. };
            (
                args.source.audio(None, signal, 0., duration)?,
                signal.to_owned(),
            )
        };
        input.tail(args.tail)?;
        let latency = c.timing.at(input.rate);
        latencies.insert(latency);
        total_frames += (input.frames() + latency) * settings.len();
        ensure!(
            total_frames <= FRAME_LIMIT,
            "over {FRAME_LIMIT} total frames. Use a shorter source or smaller grid"
        );
        let dry = lab::analyze(&input.left, &input.right, input.rate)?;
        let id = index + 1;
        sources.push(json!({"index":id,"input":label,"rate":input.rate,"latency_samples":latency,"frames":input.frames(),"lufs":dry["lufs"],"true_peak_dbtp":dry["true_peak_dbtp"],"rms_dbfs":dry["rms_dbfs"]}));
        let workers = sweep_workers(&c, &input, settings.len());
        let measured = sweep_source(&engine, &input, settings.len(), workers, |n, k, wet| {
            let (preset, params) = &settings[n];
            k.render(
                wet,
                audio::Pass {
                    params: params.clone(),
                    block: args.settings.block,
                    bpm: args.settings.bpm,
                    timing: audio::Timing::Aligned,
                    ..Default::default()
                },
            )?;
            let m = lab::analyze(&wet.left, &wet.right, wet.rate)?;
            let (gain_db, method) = lab::match_level(&dry, &m);
            let name = if count == 1 {
                preset.clone()
            } else {
                format!("#{id} {preset}")
            };
            let mut row = json!({"settings":name,"faults":k.faults(),"source":id,"match_gain_db":gain_db,"match_method":method,
                 "lufs_delta":m["lufs"].as_f64().zip(dry["lufs"].as_f64()).map(|(a,b)|a-b)});
            if args.presets.is_some() {
                row["preset"] = json!(preset);
            }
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
                "dc",
            ] {
                row[key] = m[key].clone();
            }
            row["mono_loss_db"] = m["dynamics"]["mono_loss_db"].clone();
            row["warnings"] = m["dynamics"]["warnings"].clone();
            row["worst_mono"] = m["dynamics"]["worst_mono"].clone();
            if let (Some(tmp), Some(dest)) = (&staging, &args.clips) {
                if let Some(gain) = gain_db {
                    wet.scale(10f64.powf(gain / 20.) as f32)?;
                }
                let center = dry["peak_frame"].as_f64().unwrap_or_default() / input.rate as f64;
                let (pair, mut segment) = crate::listening::listening_clip(&input, wet, center);
                let file = format!("{id:03}-{:03}.wav", n + 1);
                pair.write(&tmp.path().join(&file))?;
                segment["path"] = json!(dest.join(file));
                segment["order"] = json!(if gain_db.is_some() {
                    "dry, matched wet"
                } else {
                    "dry, wet"
                });
                row["clip"] = segment;
            }
            Ok(row)
        })?;
        for (n, row) in measured.into_iter().enumerate() {
            if row["clipped_samples"].as_u64().unwrap_or(0) > 0 {
                clips += 1;
                clipped_presets.insert(n);
            }
            total_faults += row["faults"].as_u64().expect("native fault count");
            rows.push(row);
        }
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
    let ranges = json!({"lufs":bounds("lufs"),"true_peak_dbtp":bounds("true_peak_dbtp"),"rms_dbfs":bounds("rms_dbfs"),"mono_loss_db":bounds("mono_loss_db"),"correlation":bounds("correlation"),"dc":bounds("dc"),"lufs_delta":bounds("lufs_delta")});
    let mut report = json!({"name":c.name,"kernel_hash":engine.hash,"block":args.settings.block,
        "aligned":true,"latency_samples":if latencies.len()==1 {latencies.first()} else {None},"faults":total_faults,"clipped_settings":clips,
        "conditions":settings.len(),"input_count":count,"conditions_clipped":clipped_presets.len(),
        "bpm":args.settings.bpm,"fixed":args.settings.set,"count":rows.len(),"ranges":ranges});
    if count == 1 {
        report["rate"] = sources[0]["rate"].clone();
        report["frames"] = sources[0]["frames"].clone();
    }
    // Reuse the gated 100 ms analysis already measured for each condition.
    // Nulls outrank finite losses. Keep the first row for deterministic ties.
    let mut max_loss = 0.0;
    report["worst_mono"] = Value::Null;
    for (index, row) in rows.iter().enumerate() {
        let interval = &row["worst_mono"];
        let loss = if interval["mono_null"] == true {
            f64::INFINITY
        } else {
            interval["loss_db"].as_f64().unwrap_or(0.)
        };
        if loss > max_loss {
            let mut event = interval.clone();
            event["row"] = json!(index);
            event["settings"] = row["settings"].clone();
            event["source"] = row["source"].clone();
            report["worst_mono"] = event;
            max_loss = loss;
        }
    }
    report["inputs"] = Value::Array(sources);
    report["rows"] = Value::Array(rows);
    if let Some(p) = &args.plot {
        crate::protect(&args.file, p)?;
        for source in args.input.iter().chain(&args.presets) {
            crate::protect(source, p)?;
        }
        if let Some(dest) = &args.clips {
            ensure!(
                !p.starts_with(dest),
                "write the plot outside the new clips directory"
            );
        }
        crate::plots::sweep(&args.file, &report, p)?;
        report["plot"] = json!(p);
    }
    if let (Some(tmp), Some(dest)) = (staging, &args.clips) {
        ensure!(!dest.try_exists()?, "--clips path already exists");
        fs::rename(tmp.path(), dest)?;
        report["clips"] = json!(dest);
    }
    Ok(report)
}

fn number(v: &Value) -> String {
    crate::text::decimal(v, 3)
}
fn rows(v: &Value) -> &[Value] {
    v["rows"].as_array().expect("experiment rows")
}

fn window_text(out: &mut String, data: &[Value], series: usize, joined: bool) {
    let ms = |x: &Value| {
        let s = format!("{:.3}", x.as_f64().unwrap() * 1000.);
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    };
    let tones = data.len() / series;
    let grid = data.len() > 10 && tones > 1;
    if grid {
        out.push_str("\nL gain in dB by tone frequency (Hz)");
    }
    out.push_str("\nRate Hz          Window ms");
    if grid {
        for row in data.iter().take(tones.min(8)) {
            let _ = write!(out, " {:>7}", row["hz"].as_f64().unwrap());
        }
    } else {
        out.push_str("        Hz    L dB    R dB      L°");
        if !joined {
            out.push_str("    THD L dB");
        }
    }
    let mut previous = None;
    for group in data.chunks(if grid { tones } else { 1 }).take(16) {
        let row = &group[0];
        let condition = (&row["input_dbfs"], &row["settings"]);
        if previous != Some(condition) {
            let _ = write!(out, "\n{} dBFS/tone", number(condition.0));
            if let Some(settings) = condition.1.as_str().filter(|s| !s.is_empty()) {
                let _ = write!(out, "  {settings}");
            }
            previous = Some(condition);
        }
        let range = format!("{}..{}", ms(&row["start_s"]), ms(&row["end_s"]));
        let _ = write!(out, "\n{:>7} {:>18}", row["rate"].as_u64().unwrap(), range);
        if grid {
            for tone in group.iter().take(8) {
                let _ = write!(out, " {:>7}", number(&tone["left"]["gain_db"]));
            }
        } else {
            let _ = write!(
                out,
                " {:>9} {:>7} {:>7} {:>7}",
                number(&row["hz"]),
                number(&row["left"]["gain_db"]),
                number(&row["right"]["gain_db"]),
                number(&row["left"]["phase_deg"])
            );
            if !joined {
                let _ = write!(out, " {:>11}", number(&row["thd_db"]));
            }
        }
    }
    if series > 16 || grid && tones > 8 {
        out.push_str("\nMore results available with --save or --fields.");
    }
}

pub fn probe_text(v: &Value) -> String {
    let joined = v["together"] == true;
    let rate = if let Some(rate) = v["rate"].as_u64() {
        format!("{rate} Hz")
    } else {
        format!("{} rates", v["rates"].as_array().unwrap().len())
    };
    let mut out = format!(
        "{}   {}   {} {}   latency removed {} samples   faults {}",
        rate,
        if joined { "simultaneous" } else { "isolated" },
        v["runs"],
        if v["runs"] == 1 { "run" } else { "runs" },
        v["latency_samples"]
            .as_u64()
            .map(|n| n.to_string())
            .unwrap_or_else(|| v["latency_by_rate"].to_string()),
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
    if v.get("rates").is_some() {
        window_text(&mut out, results, series, joined);
        return out;
    }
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
        for i in 0..width.min(8) {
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
    for row in rows(v).iter().take(10) {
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
    }
    out
}
pub(crate) fn worst_mono_text(v: &Value) -> Option<String> {
    let loss = if v["mono_null"] == true {
        "null".to_owned()
    } else if v["loss_db"].as_f64()? >= 0.01 {
        format!("{} dB loss", number(&v["loss_db"]))
    } else {
        return None;
    };
    Some(format!(
        "Worst mono   {}   {}   {:.3}–{:.3} s",
        v["settings"].as_str()?,
        loss,
        v["start_s"].as_f64()?,
        v["end_s"].as_f64()?
    ))
}

pub fn sweep_text(v: &Value) -> String {
    let mut out = if v["input_count"] == 1 {
        format!(
            "{} settings   {} Hz   clipped {}   faults {}",
            v["count"], v["rate"], v["clipped_settings"], v["faults"]
        )
    } else {
        format!(
            "{} settings × {} inputs   clipped {}/{}   faults {}",
            v["conditions"], v["input_count"], v["clipped_settings"], v["count"], v["faults"]
        )
    };
    if let Some(finding) = worst_mono_text(&v["worst_mono"]) {
        let _ = write!(out, "\n{finding}");
    }
    if let Some(dir) = v["clips"].as_str() {
        let _ = write!(out, "\nA/B  {dir}/001-001.wav  (input-setting)");
    }
    if v["input_count"] != 1 {
        for source in v["inputs"].as_array().unwrap().iter().take(4) {
            let _ = write!(
                out,
                "\n#{}  {}  {} Hz",
                source["index"],
                source["input"].as_str().unwrap_or_default(),
                source["rate"]
            );
        }
    }
    for (name, unit) in [
        ("lufs", "LUFS"),
        ("lufs_delta", "Δ LU"),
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
    out.push_str("\n    LUFS     Δ LU      dBTP   RMS dBFS      corr    settings");
    for row in rows(v).iter().take(8) {
        let _ = write!(
            out,
            "\n{:>8} {:>8} {:>9} {:>10} {:>9}    {}",
            number(&row["lufs"]),
            number(&row["lufs_delta"]),
            number(&row["true_peak_dbtp"]),
            number(&row["rms_dbfs"]),
            number(&row["correlation"]),
            row["settings"].as_str().unwrap_or("")
        );
    }
    out
}
