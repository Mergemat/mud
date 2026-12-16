//! Native agent-facing listening passes. Audio is never played automatically.
mod clip;
use crate::experiments::{MAX_WINDOWS, Window};
use crate::{Audio, Render, audio, lab, plots, protect};
use anyhow::{Context, Result, ensure};
pub use clip::Clip;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(clap::Args)]
pub struct Focus {
    file: PathBuf,
    /// Lower passband edge in Hz
    #[arg(long, default_value_t = 0.)]
    low: f64,
    /// Upper passband edge in Hz (defaults to Nyquist)
    #[arg(long)]
    high: Option<f64>,
    #[arg(long, default_value_t = 4096)]
    fft: usize,
    /// Start time in seconds, measured from file start
    #[arg(long, default_value_t = 0.)]
    offset: f64,
    /// Time to extract in seconds
    #[arg(long)]
    seconds: Option<f64>,
    #[arg(long, default_value = "out/focus.wav")]
    out: PathBuf,
    /// Write the spectrum of the excerpt, overlaid with the original
    #[arg(long, visible_alias = "image")]
    plot: Option<PathBuf>,
}

pub fn focus(r: &Focus) -> Result<Value> {
    protect(&r.file, &r.out)?;
    let a = Audio::read(&r.file)?;
    ensure!(
        r.offset.is_finite() && r.offset >= 0.,
        "offset must be a finite, non-negative time"
    );
    let start = (r.offset * a.rate as f64).round() as usize;
    ensure!(start < a.frames(), "offset exceeds input duration");
    let n = r
        .seconds
        .map(|d| audio::num_frames(d, a.rate))
        .transpose()?
        .unwrap_or(a.frames())
        .min(a.frames() - start);
    audio::check_fft(r.fft)?;
    // The WOLA grid stays locked to the original timeline. Include both
    // sides of a selection so cutting out a phrase cannot move the filter.
    let hop = r.fft / 4;
    let left = start.saturating_sub(r.fft) / hop * hop;
    let right = (start + n + r.fft).min(a.frames());
    let (l, rch, mut data) = lab::isolate(
        &a.left[left..right],
        &a.right[left..right],
        a.rate,
        r.fft,
        r.low,
        r.high.unwrap_or(a.rate as f64 * 0.5),
    )?;
    let from = start - left;
    let mut wet = Audio {
        left: l,
        right: rch,
        rate: a.rate,
    };
    for channel in [&mut wet.left, &mut wet.right] {
        channel.copy_within(from..from + n, 0);
        channel.truncate(n);
    }
    let dry = (&a.left[start..start + n], &a.right[start..start + n]);
    let region = lab::focus_stats(dry, (&wet.left, &wet.right), a.rate)?;
    data.as_object_mut()
        .unwrap()
        .extend(region.as_object().unwrap().clone());
    let t = start as f64 / a.rate as f64;
    data["offset_s"] = json!(t);
    data["end_s"] = json!((start + n) as f64 / a.rate as f64);
    data["source_peak_s"] = json!(data["peak_s"].as_f64().map(|p| t + p));
    data["output"] = json!(r.out);
    if let Some(p) = &r.plot {
        protect(&r.file, p)?;
        let left = wet.left.iter().map(|x| x.abs()).fold(0f32, f32::max)
            >= wet.right.iter().map(|x| x.abs()).fold(0f32, f32::max);
        let (a, b, ch) = if left {
            (dry.0, &wet.left, "left")
        } else {
            (dry.1, &wet.right, "right")
        };
        let mut v = lab::spectrum(b, wet.rate, r.fft)?;
        v["reference"] = lab::spectrum(a, wet.rate, r.fft)?;
        v["reference"]["source"] = json!(&r.file);
        plots::spectrum(&r.out, &v, ch, p)?;
        data["plot"] = json!(p);
        data["plot_channel"] = json!(ch);
    }
    wet.write(&r.out)?;
    Ok(data)
}

pub(crate) fn listening_clip(a: &Audio, b: &Audio, event: f64) -> (Audio, Value) {
    let rate = a.rate as usize;
    let length = (rate * 5 / 4).min(a.frames());
    let gap = rate / 10;
    let center = (event * rate as f64).round() as usize;
    let start = center.saturating_sub(length / 2).min(a.frames() - length);
    let fade = (rate / 200).min(length / 4);
    let pair = |a: &[f32], b: &[f32]| {
        let mut result = vec![0.; 2 * length + gap];
        for (&offset, signal) in [0, length + gap].iter().zip([a, b]) {
            for (i, &x) in signal[start..start + length].iter().enumerate() {
                let weight = if fade > 0 {
                    (i.min(length - i - 1).min(fade) as f32 / fade as f32).sqrt()
                } else {
                    1.
                };
                result[offset + i] = x * weight;
            }
        }
        result
    };
    let mut clip = Audio {
        left: pair(&a.left, &b.left),
        right: pair(&a.right, &b.right),
        rate: a.rate,
    };
    let peak = clip
        .left
        .iter()
        .chain(&clip.right)
        .fold(0f32, |x, s| x.max(s.abs()));
    let gain = if peak > 0.7 { 0.7 / peak } else { 1. };
    if gain != 1. {
        for x in clip.left.iter_mut().chain(&mut clip.right) {
            *x *= gain;
        }
    }
    (
        clip,
        json!({"start_s":start as f64/rate as f64,"each_s":length as f64/rate as f64,"gap_s":gap as f64/rate as f64,"monitor_gain":gain}),
    )
}

fn destination(root: &Render, name: &str) -> Result<PathBuf> {
    if let Some(dir) = &root.out {
        ensure!(
            !dir.exists()
                || (!dir.is_symlink() && dir.is_dir() && dir.read_dir()?.next().is_none()),
            "--out needs a new or empty directory. Omit for a numbered audition."
        );
        return Ok(dir.clone());
    }
    (1..=10000)
        .map(|i| PathBuf::from(format!("out/{name}-{i:02}")))
        .find(|p| !p.exists())
        .context("choose a new directory with --out")
}

#[derive(Default)]
pub struct Comparison<'a> {
    pub hz: &'a [f64],
    pub bands: &'a [lab::Band],
    pub fft: Option<usize>,
    pub plot: Option<&'a Path>,
    pub dense: bool,
    pub windows: &'a [Window],
    pub local: bool,
}

/// Shared by explicit WAV comparisons and full auditions.
pub fn comparison(a: &Audio, b: &Audio, query: Comparison<'_>) -> Result<Value> {
    let Comparison {
        hz,
        bands,
        fft,
        plot,
        dense,
        windows,
        local,
    } = query;
    ensure!(a.rate == b.rate, "sample rates differ");
    let nyquist = f64::from(a.rate) * 0.5;
    ensure!(
        hz.len() <= 64 && hz.iter().all(|x| (0.0..=nyquist).contains(x)),
        "choose up to 64 frequencies from 0 to {nyquist} Hz"
    );
    let l = (&a.left[..], &a.right[..]);
    let r = (&b.left[..], &b.right[..]);
    ensure!(
        windows.len() <= MAX_WINDOWS,
        "at most {MAX_WINDOWS} windows"
    );
    let intervals = windows
        .iter()
        .map(|w| w.frames(a.rate))
        .collect::<Result<Vec<_>>>()?;
    let mut value = json!({"sample_rate":a.rate, "frames":a.frames()});
    if !intervals.is_empty() {
        let rows = intervals
            .iter()
            .map(|w| lab::compare_window(l, r, a.rate, w.clone()))
            .collect::<Result<Vec<_>>>()?;
        value["windows"] = Value::Array(rows);
    }
    if !bands.is_empty() {
        let fft = fft.unwrap_or(4096);
        audio::check_fft(fft)?;
        value["bands"] = Value::Array(lab::compare_bands(l, r, a.rate, fft, bands, &intervals)?);
    }
    if local {
        return Ok(value);
    }
    if let Value::Object(full) = lab::compare(l, r, a.rate)? {
        value.as_object_mut().unwrap().extend(full);
    }
    let map = lab::difference_map(l, r, a.rate)?;
    if let Some(dest) = plot {
        plots::comparison(a, &value, &map, dest)?;
    }
    let mut detail = map.summary;
    detail["bins"] = json!(map.hz.len());
    if !hz.is_empty() {
        let step = map.hz[1];
        value["points"]=Value::Array(hz.iter().map(|freq|{
            let i=(freq/step).round() as usize;
            json!({"requested_hz":freq,"hz":map.hz[i],"bin":i,"a_dbfs":map.a_dbfs[i],"b_dbfs":map.b_dbfs[i],"residual_dbfs":map.residual_dbfs[i],"delta_db":map.delta_db[i]})
        }).collect());
    }
    if dense {
        // All vectors include DC and Nyquist. Preserve undefined gain at
        // silent inputs and use a finite floor for the spectral densities.
        detail["hz"] = json!(map.hz);
        detail["a_dbfs"] = json!(map.a_dbfs);
        detail["b_dbfs"] = json!(map.b_dbfs);
        detail["delta_db"] = json!(map.delta_db);
        detail["residual_dbfs"] = json!(map.residual_dbfs);
    }
    value["detail"] = detail;
    Ok(value)
}

pub fn audition(r: &Render, dry: &Audio, wet: &Audio, mut report: Value) -> Result<Value> {
    let name = report["name"].as_str().context("missing plugin name")?;
    let dir = destination(r, name)?;
    let parent = audio::parent_dir(&dir);
    fs::create_dir_all(parent)?;
    let tmp = tempfile::Builder::new()
        .prefix(".wave-pass-")
        .tempdir_in(parent)?;
    let path = |file: &str| tmp.path().join(file);
    let mut cmp = comparison(
        dry,
        wet,
        Comparison {
            plot: Some(&path("change.png")),
            ..Default::default()
        },
    )?;
    dry.write(&path("dry.wav"))?;
    wet.write(&path("wet.wav"))?;
    let mut files = vec![
        "dry.wav",
        "wet.wav",
        "clip.wav",
        "spectrum.png",
        "time.png",
        "change.png",
        "levels.png",
        "report.json",
    ];
    let mut matched = wet.clone();
    if let Some(g) = cmp["match_gain"].as_f64() {
        matched.scale(g as f32)?;
        matched.write(&path("matched.wav"))?;
        files.push("matched.wav");
    }
    let e = &cmp["changes"]["worst_residual"];
    let center = if let (Some(a), Some(b)) = (e["start_s"].as_f64(), e["end_s"].as_f64()) {
        (a + b) / 2.
    } else {
        0.
    };
    let (clip, mut region) = listening_clip(dry, &matched, center);
    clip.write(&path("clip.wav"))?;
    region["order"] = json!(if cmp["match_gain"].is_number() {
        "dry, matched wet"
    } else {
        "dry, wet"
    });
    cmp["b"]["history"] = lab::meter_history(&wet.left, &wet.right, wet.rate)?;
    plots::waveform(Path::new("wet.wav"), &cmp["b"], wet, &path("levels.png"))?;
    let ch = "stereo";
    let fft = (wet.rate as usize / 8)
        .next_power_of_two()
        .clamp(2048, 16384);
    let mut spectrum = lab::stereo_spectrum(&wet.left, &wet.right, wet.rate, fft)?;
    spectrum["reference"] = lab::stereo_spectrum(&dry.left, &dry.right, dry.rate, fft)?;
    spectrum["reference"]["source"] = json!("dry.wav");
    plots::spectrum(Path::new("wet.wav"), &spectrum, ch, &path("spectrum.png"))?;
    let width = (wet.rate as usize / 32)
        .next_power_of_two()
        .clamp(512, 4096);
    let step = (width / 4).max(wet.frames().div_ceil(1_800_000 / (width / 2 + 1)));
    let stft = lab::time_map(
        &wet.left,
        wet.rate,
        width,
        lab::TimeQuery {
            right: Some(&wet.right),
            hop: Some(step),
            detail: lab::TimeDetail::Full,
            ..Default::default()
        },
    )?;
    plots::spectrogram(
        Path::new("wet.wav"),
        &stft,
        ch,
        &path("time.png"),
        &wet.left,
        Some(&wet.right),
    )?;
    report["stereo"] = spectrum["stereo"].take();
    report["dir"] = json!(dir);
    report["files"] = json!(files);
    report["clip"] = region;
    report["channel"] = json!(ch);
    report["spectrum"] = spectrum["summary"].take();
    report["spectrogram"] = stft["summary"].clone();
    report["compare"] = cmp;
    report["source"] = json!({"plugin":r.file,"input":r.input,"signal":if r.input.is_some(){None}else{Some(r.signal.as_deref().unwrap_or("demo"))},
    "freq":r.source.freq,"amp":r.source.amp,"seed":r.source.seed,"offset":r.offset,"seconds":r.source.seconds,"tail":r.tail,"set":r.set,"at":r.at,"tap":r.tap,"bpm":r.bpm});
    report["ok"] = json!(true);
    audio::write_file(&path("report.json"), serde_json::to_vec_pretty(&report)?)?;
    fs::rename(tmp.path(), &dir).context("publishing audition")?;
    Ok(report)
}
