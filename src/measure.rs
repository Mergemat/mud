//! User-defined measurements use the existing DSP compiler and render path.
//! Neither the plugin under test nor the recorded audio is edited.
mod plan;
pub(crate) use plan::{check_file, check_source};

pub fn source_is_plan(source: &str) -> bool {
    source
        .lines()
        .find_map(|line| {
            let code = line.split("//").next()?.trim();
            (!code.is_empty()).then(|| {
                code.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                    .next()
                    == Some("measure")
            })
        })
        .unwrap_or(false)
}

pub fn is_plan(path: &std::path::Path) -> bool {
    use std::io::{BufRead, BufReader, Read};
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    BufReader::new(file.take(1_048_576))
        .lines()
        .map_while(Result::ok)
        .map(|line| line.trim().to_owned())
        .find(|line| !line.is_empty() && !line.starts_with("//"))
        .is_some_and(|line| source_is_plan(&line))
}

use crate::{
    Audio, Engine, audio, channel, compiler, lab, plots, protect, protocol, text::decimal, verify,
};
use anyhow::{Context, Result, ensure};
use clap::Args;
use serde_json::{Value, json};
use std::{fmt::Write, path::PathBuf};

#[derive(Args)]
#[command(after_help = "Examples:
  mud analyze take.wav
  mud analyze spectrogram take.wav --channel stereo --plot out/time.png
  mud analyze take.wav --window 0..0.1,0.4..0.6 --fields windows.rms
  mud analyze note.wav --freq 220 --window 0.5..1 --bands 350..900,900..1800
  mud analyze wet.wav --against dry.wav --expr 'input - sidechain |> abs' --fields mean,peak
  mud analyze mix.wav --expr '(input - other) * 0.5' --fields rms_dbfs
  mud analyze take.wav --plugin Detector.mud --fields last --expect last=0..1
  mud analyze Checks.mud --plugin Sound.mud --input take.wav

Save this as Checks.mud for the last command.\n  measure { report level = read(0) |> render(64) |> samples |> rms; }
For batch renders, custom signals, FFT and curve fitting use mud search --docs \"Measurement plans\".
For sample expressions use mud search --docs \"Custom measurements\".")]
pub struct Options {
    /// WAV to measure or .mud measurement plan for batch renders and statistics
    file: PathBuf,
    /// Inspect local levels and phase at one or more times in seconds
    #[arg(long, value_delimiter = ',')]
    at: Vec<f64>,
    /// Write a labeled PNG or SVG summary
    #[arg(long)]
    plot: Option<PathBuf>,
    /// Compile once for render() or run a stateful processor on a WAV. Read --fields last for a counter
    #[arg(long, conflicts_with = "expr")]
    plugin: Option<PathBuf>,
    /// WAV for a batch, in argument order. Use read() and windows() in a plan for pitch contours, FFT and model fitting
    #[arg(long)]
    input: Vec<PathBuf>,
    /// Single-channel statistics for transient steps, clicks, third difference and peak position. Processors see both channels
    #[arg(long, value_parser = ["left","right"])]
    channel: Option<String>,
    /// Seconds. One region uses --fields rms, several use --fields windows.rms. Repeat or comma-separate up to 16. State resets per region
    #[arg(long, value_delimiter = ',', value_name = "START..END,...")]
    window: Vec<audio::Window>,
    /// Aligned reference for level, step and third difference ratios. Use input-sidechain for a null test
    #[arg(long)]
    against: Option<PathBuf>,
    /// Measure this custom DSP expression per sample using input, other and optional sidechain
    #[arg(long)]
    expr: Option<String>,
    /// Repeat for each plugin parameter id=value
    #[arg(long)]
    set: Vec<String>,
    /// Expected steady fundamental in Hz. Check wobble, cycle residual, pulsing and amplitude modulation
    #[arg(long)]
    freq: Option<f64>,
    /// Guard around each harmonic for interharmonic leakage and sideband power (default four FFT bins)
    #[arg(long, requires = "freq")]
    guard_hz: Option<f64>,
    /// Spectral centroid and energy per Hz range for resonance or formant shifts
    #[arg(long, value_delimiter = ',', value_name = "LOW..HIGH,...")]
    bands: Vec<lab::Band>,
    /// Fail unless a numeric result is within inclusive bounds. Repeat for multiple checks
    #[arg(long, value_name = "FIELD=MIN..MAX")]
    expect: Vec<String>,
}

fn bounds(checks: &[String]) -> Result<verify::Expectations> {
    let mut limits = verify::Expectations::new();
    for check in checks {
        let usage = "use --expect FIELD=MIN..MAX, e.g. --expect max_step.ratio=0..2";
        let (field, range) = check.split_once('=').context(usage)?;
        let (lo, hi) = range.split_once("..").context(usage)?;
        let lo: f64 = lo.parse().context(usage)?;
        let hi: f64 = hi.parse().context(usage)?;
        ensure!(
            !field.is_empty() && lo.is_finite() && hi.is_finite() && lo <= hi,
            "{usage}"
        );
        ensure!(
            limits.insert(field.to_owned(), [lo, hi]).is_none(),
            "duplicate --expect {field}"
        );
    }
    Ok(limits)
}

fn expression(expr: &str) -> Result<compiler::Compiled> {
    ensure!(
        !expr.trim().is_empty() && !expr.contains([';', '{', '}']),
        "use one MUD expression or a .mud file for a program"
    );
    Ok(compiler::compile_str(&format!(
        r#"plugin Measurement "Mmsr" {{ process {{ output = ({expr}); }} }}"#
    ))?)
}

fn overview(opt: &Options, display: &protocol::Display, a: &Audio) -> Result<Value> {
    let Options { file, at, plot, .. } = opt;
    let query = if opt.expect.is_empty() {
        display.analysis(!at.is_empty(), plot.is_some())
    } else {
        lab::Analysis::REPORT
    };
    let mut v = query.measure(&a.left, &a.right, a.rate)?;
    if !at.is_empty() {
        let seconds = a.frames() as f64 / a.rate as f64;
        ensure!(
            at.len() <= 64 && at.iter().all(|x| *x >= 0. && *x < seconds),
            "choose up to 64 times from 0 to before {seconds:.6}s"
        );
        let rows = v["history"]["rows"].as_array().unwrap();
        v["points"] = Value::Array(
            at.iter()
                .map(|t| {
                    let k = rows.partition_point(|x| x["end_s"].as_f64().unwrap() <= *t);
                    let mut row = rows[k].clone();
                    row["requested_s"] = json!(t);
                    row
                })
                .collect(),
        );
    }
    if let Some(p) = plot {
        protect(file, p)?;
        plots::waveform(file, &v, a, p)?;
        v["plot"] = json!(p);
    }
    Ok(v)
}

pub fn run(opt: &Options, display: &protocol::Display) -> Result<Value> {
    let expect = bounds(&opt.expect)?;
    for path in std::iter::once(&opt.file)
        .chain(&opt.input)
        .chain(&opt.against)
        .chain(&opt.plugin)
    {
        display.protect_input(path)?;
        if let Some(plot) = &opt.plot {
            protect(path, plot)?;
        }
    }
    let mut v = run_inner(opt, display)?;
    if let [w] = opt.window.as_slice() {
        v["region"] = json!({"start_s":w.start,"end_s":w.end});
    }
    verify::check_bounds("analyze", &expect, &v, 0)?;
    if let Some(p) = &opt.plot
        && v["metrics"].is_object()
    {
        plots::observations(&opt.file, &v["values"], None, p)?;
        v["plot"] = json!(p);
    }
    Ok(v)
}

// Place each sample on the full selection's timeline, even when a bin
// spans two reads or the first block contains a plugin's latency.
fn add_peaks(peaks: &mut [f32], frames: usize, mut offset: usize, mut samples: &[f32]) {
    while !samples.is_empty() {
        let bin = offset * peaks.len() / frames;
        let next = ((bin + 1) * frames).div_ceil(peaks.len());
        let len = (next - offset).min(samples.len());
        let (part, rest) = samples.split_at(len);
        peaks[bin] = part.iter().fold(peaks[bin], |peak, x| peak.max(x.abs()));
        samples = rest;
        offset += len;
    }
}

fn run_inner(opt: &Options, display: &protocol::Display) -> Result<Value> {
    ensure!(
        opt.set.is_empty() || opt.plugin.is_some(),
        "--set needs --plugin"
    );
    if opt
        .file
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("mud"))
    {
        ensure!(
            opt.expr.is_none()
                && opt.against.is_none()
                && opt.window.is_empty()
                && opt.freq.is_none()
                && opt.bands.is_empty(),
            "use read, slice and periodic inside a measurement plan. For a sample processor use mud analyze FILE.wav --plugin FILE.mud"
        );
        ensure!(opt.at.is_empty(), "use slice() in a measurement");
        let include_values = display.needs("values")
            || opt.plot.is_some()
            || opt.expect.iter().any(|field| field.starts_with("values."));
        return plan::run(opt, include_values);
    }
    ensure!(
        opt.input.is_empty(),
        "--input is for .mud measurement plans. For a reference use --against"
    );
    let mut source = audio::Input::open(&opt.file)?;
    ensure!(
        opt.window.len() <= audio::MAX_WINDOWS,
        "at most {} windows",
        audio::MAX_WINDOWS
    );
    ensure!(
        opt.window.len() < 2 || opt.plot.is_none(),
        "--plot needs one window per image"
    );
    let rate = source.rate();
    let mut reference = opt.against.as_deref().map(audio::Input::open).transpose()?;
    // Check all limits before compiling or processing the first selection.
    let range = |w| {
        let span = source.range(w)?;
        if let Some(r) = &reference {
            ensure!(
                r.rate() == rate && r.range(w).context("reference WAV")? == span,
                "--against must match the sample rate and selected frame count. Align the two WAVs first"
            );
        }
        Ok(span)
    };
    let ranges = if opt.window.is_empty() {
        vec![range(None)?]
    } else {
        opt.window
            .iter()
            .map(|&w| range(Some(w)))
            .collect::<Result<Vec<_>>>()?
    };
    let custom = opt.expr.is_some()
        || opt.plugin.is_some()
        || opt.against.is_some()
        || opt.freq.is_some()
        || !opt.bands.is_empty()
        || opt.channel.is_some();
    let compiled = if let Some(expr) = &opt.expr {
        Some(expression(expr)?)
    } else {
        opt.plugin
            .as_ref()
            .map(|p| compiler::compile(p))
            .transpose()?
    };
    let keyed = compiled.as_ref().is_some_and(|c| c.sidechains > 0);
    ensure!(
        !keyed || reference.is_some(),
        "pass --against FILE.wav to read sidechain"
    );
    let mut params = vec![];
    let engine = if let Some(c) = &compiled {
        ensure!(c.sidechains <= 1, "a measurement accepts one reference bus");
        params = audio::settings(c, &opt.set)?;
        Some(Engine::load(c)?)
    } else {
        None
    };
    let mut measure = |span: std::ops::Range<usize>| {
        if !custom && span.len() <= audio::MAX_FRAMES {
            let mut audio = Audio {
                rate,
                left: vec![],
                right: vec![],
            };
            source.read(span, &mut audio)?;
            overview(opt, display, &audio)
        } else {
            stream(
                opt,
                &mut source,
                reference.as_mut(),
                span,
                engine.as_ref(),
                &params,
                keyed,
            )
        }
    };
    if let [span] = ranges.as_slice() {
        return measure(span.clone());
    }
    let mut windows = Vec::with_capacity(ranges.len());
    for (w, span) in opt.window.iter().zip(ranges) {
        let mut row = measure(span).with_context(|| format!("window {}..{} s", w.start, w.end))?;
        row["start_s"] = json!(w.start);
        row["end_s"] = json!(w.end);
        windows.push(row);
    }
    Ok(json!({"windows":windows}))
}

fn stream(
    opt: &Options,
    source: &mut audio::Input,
    mut reference: Option<&mut audio::Input>,
    range: std::ops::Range<usize>,
    engine: Option<&Engine>,
    params: &[f32],
    keyed: bool,
) -> Result<Value> {
    let rate = source.rate();
    let ch = opt.channel.as_deref().unwrap_or("left");
    ensure!(
        opt.at.is_empty(),
        "use --window for a single-channel measurement"
    );
    let spectral = opt.freq.is_some() || !opt.bands.is_empty();
    ensure!(
        !spectral || range.len() <= 1_048_576,
        "one FFT supports up to 1048576 frames. Use --window or scan the whole recording with windows(). See mud search --docs long recordings"
    );
    let mut instance = engine.map(|e| e.prepare(rate)).transpose()?;
    let latency = if let Some(i) = &mut instance {
        i.start(rate, None)?;
        i.latency_samples()
    } else {
        0
    };
    let empty = || Audio {
        rate,
        left: vec![],
        right: vec![],
    };
    let mut data = empty();
    let mut dry = empty();
    let mut measured = lab::StreamStats::default();
    let mut original = lab::StreamStats::default();
    let mut envelope = opt.plot.as_ref().map(|_| vec![0.; range.len().min(4096)]);
    let mut wet_samples = Vec::new();
    let mut dry_samples = Vec::new();
    // Flush once at EOF. Neither the processor nor the difference history
    // resets at a read boundary. Reference statistics use the original clock.
    let total = range.len() + latency;
    for offset in (0..total).step_by(65536) {
        let count = (total - offset).min(65536);
        let real = count.min(range.len().saturating_sub(offset));
        let span = range.start + offset..range.start + offset + real;
        if real != 0 {
            source.read(span.clone(), &mut data)?;
            if let Some(r) = &mut reference {
                r.read(span, &mut dry)?;
                let samples = channel(&dry, ch)?;
                if spectral {
                    dry_samples.extend_from_slice(samples);
                } else {
                    original.push(samples)?;
                }
            }
        }
        for a in [&mut data, &mut dry] {
            a.left.truncate(real);
            a.right.truncate(real);
            a.left.resize(count, 0.);
            a.right.resize(count, 0.);
        }
        if let Some(i) = &mut instance {
            let side = if keyed {
                std::slice::from_ref(&dry)
            } else {
                &[]
            };
            for start in (0..count).step_by(128) {
                let end = count.min(start + 128);
                i.process_with_side(
                    &mut data.left[start..end],
                    &mut data.right[start..end],
                    params,
                    None,
                    side,
                    start,
                );
            }
            ensure!(
                i.faults() == 0,
                "measurement produced {} invalid sample(s)",
                i.faults()
            );
        }
        let skip = latency.saturating_sub(offset).min(count);
        let samples = &channel(&data, ch)?[skip..];
        if let Some(peaks) = &mut envelope {
            add_peaks(peaks, range.len(), offset.saturating_sub(latency), samples);
        }
        if spectral {
            wet_samples.extend_from_slice(samples);
        } else {
            measured.push(samples)?;
        }
    }
    let mut report = if spectral {
        lab::measure(
            &wet_samples,
            reference.as_ref().map(|_| dry_samples.as_slice()),
            rate,
            opt.freq,
            opt.guard_hz,
            &opt.bands,
        )?
    } else {
        measured.report(rate, reference.as_ref().map(|_| &original))?
    };
    if let (Some(p), Some(peaks)) = (&opt.plot, envelope) {
        let seconds = range.len() as f64 / f64::from(rate);
        plots::observations(
            &opt.file,
            &json!({"peak_by_window":peaks}),
            Some(seconds),
            p,
        )?;
        report["plot"] = json!(p);
    }
    report["channel"] = json!(ch);
    Ok(report)
}

pub fn summary(v: &Value) -> String {
    if v["metrics"].is_object() {
        let mut out = format!(
            "{} renders   {} observations",
            v["renders"], v["observations"]
        );
        let number = |x: &Value| {
            let f = x.as_f64().unwrap_or_default();
            if f != 0. && !(0.0001..1e6).contains(&f.abs()) {
                format!("{f:.4e}")
            } else {
                decimal(x, 6)
            }
        };
        for (name, row) in v["metrics"].as_object().unwrap() {
            let _ = write!(out, "\n{name}  ");
            if row["count"] == 1 {
                out.push_str(&number(&row["mean"]));
            } else {
                let _ = write!(
                    out,
                    "median {}  min {}  max {}  n={}",
                    number(&row["median"]),
                    number(&row["min"]),
                    number(&row["max"]),
                    row["count"]
                );
            }
        }
        return out;
    }
    let num = |key: &str| decimal(&v[key], 6);
    let mut s = format!(
        "{}  {} Hz  {} frames\nmean {}  RMS {} ({} dBFS)  peak {}  last {}",
        v["channel"].as_str().unwrap_or_default(),
        v["sample_rate"],
        v["frames"],
        num("mean"),
        num("rms"),
        decimal(&v["rms_dbfs"], 3),
        num("peak"),
        num("last")
    );
    if let Some(db) = v["gain_db"].as_f64() {
        let _ = write!(s, "  gain {db:+.3} dB");
    }
    for (k, label) in [
        ("max_step", "step"),
        ("max_third_difference", "third difference"),
    ] {
        let x = &v[k];
        let _ = write!(s, "\n{label} {}", decimal(&x["delta"], 6));
        if let Some(frame) = x["frame"].as_u64() {
            let _ = write!(s, " at frame {frame} ({} s)", decimal(&x["at_s"], 6));
        }
        if x["ratio"].is_number() {
            let _ = write!(s, "  {}× reference", decimal(&x["ratio"], 3));
        }
    }
    let p = &v["periodic"];
    if p.is_object() {
        let _ = write!(
            s,
            "\n{} Hz  {} cycles  residual {} dB  level p95−p05 {} dB\noff-harmonic power {} dB  guard ±{} Hz",
            decimal(&p["freq_hz"], 3),
            p["cycles"],
            decimal(&p["residual_db"], 3),
            decimal(&p["level_range_db"], 4),
            decimal(&p["off_harmonic_db"], 3),
            decimal(&p["guard_hz"], 3)
        );
        if p["silent_cycles"].as_u64().is_some_and(|n| n > 0) {
            let _ = write!(s, "  {} silent cycles", p["silent_cycles"]);
        }
    }
    for b in v["bands"].as_array().into_iter().flatten() {
        let _ = write!(
            s,
            "\n{}..{} Hz  centroid {} Hz  {}% of power",
            b["low_hz"],
            b["high_hz"],
            decimal(&b["centroid_hz"], 3),
            decimal(&b["power_pct"], 3)
        );
        if let Some(shift) = b["shift_hz"].as_f64() {
            let _ = write!(s, "  shift {shift:+.3} Hz");
        }
        if b.get("harmonic_centroid_hz").is_some() {
            let _ = write!(
                s,
                "  harmonic centroid {} Hz",
                decimal(&b["harmonic_centroid_hz"], 3)
            );
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::add_peaks;

    #[test]
    fn every_offline_language_example_type_checks() {
        for entry in mud::language::MEASUREMENTS.values() {
            let example = entry.example;
            let prelude = "let x = sine(220, 1s); let v = list(1, 2, 3); let w = v; let u = v;";
            let source = if example.starts_with("measure {") {
                example.to_owned()
            } else if example.contains("report ") {
                format!("measure {{ {prelude} {example} }}")
            } else {
                format!("measure {{ {prelude} let result = {example}; report ok = 1; }}")
            };
            super::check_source(std::path::Path::new("Example.mud"), &source)
                .unwrap_or_else(|e| panic!("{}: {e:?}", entry.name));
        }
    }

    #[test]
    fn streamed_peak_positions_are_independent_of_block_boundaries() {
        let n = 144001;
        let mut samples = vec![0f32; n];
        let mut expected = vec![0f32; 4096];
        for (i, amplitude) in [
            (0, 0.25),
            (65278, -0.91),
            (65279, 0.4),
            (65536, -0.73),
            (n - 1, 1.),
        ] {
            samples[i] = amplitude;
            let bin = i * expected.len() / n;
            expected[bin] = expected[bin].max(amplitude.abs());
        }
        // Include the shortened first block for a 257-frame plugin latency.
        for first in [65536, 65536 - 257, 1] {
            let mut peaks = vec![0.; expected.len()];
            add_peaks(&mut peaks, n, 0, &samples[..first]);
            for (i, chunk) in samples[first..].chunks(65536).enumerate() {
                add_peaks(&mut peaks, n, first + i * 65536, chunk);
            }
            assert_eq!(peaks, expected);
        }
    }
}
