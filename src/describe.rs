//! Discover one operation at a time. The parser owns names, flags and defaults.
use crate::Cli;
use anyhow::{Context, Result};
use clap::CommandFactory;
use serde_json::{Value, json};

fn help(name: &str) -> (&'static str, &'static str) {
    match name {
        "new" => (
            "Name.wave [--code Wabc]",
            "Creates one bare gain processor. Plugin name is an identifier. Use a stable unique four-character code starting in uppercase. Use wave guide syntax or wave guide spectral.",
        ),
        "inspect" => (
            "FILE [NAME]",
            "Without a name, prints the public parameter interface. With a name, shows one expression and its dependencies. --fields params.0.default,latency_samples.",
        ),
        "check" => (
            "FILE",
            "First compiler diagnostic on stderr with code, file, line and column. Success is silent. Run on the plugin entry even when editing included fragments.",
        ),
        "test" => (
            "FILE [--suite Name.test.json]",
            "Checks reset, block boundaries and parameter extremes. Adds Name.test.json when present. Each case takes name, signal, optional set/at arrays and expect, a map of numeric analyze metrics to inclusive [lo,hi]. Supports dotted keys and latency_samples. Set align to true to remove spectral latency.",
        ),
        "render" => (
            "FILE --signal demo --seconds 10 --align --out wet.wav",
            "--input dry.wav or generated sine (default), sweep, two-tone, demo, noise, square, pink, impulse, silence. --set id=0.5 --at 1.2:id=0.8 --tap name --tail 2. WAV is float stereo. --align removes declared latency. Fields include faults, frames, process_ms, metrics.dynamics and metrics.lufs.",
        ),
        "audition" => (
            "FILE [--input dry.wav] [--out new-directory]",
            "One native pass. Generates a ten-second demo by default, aligns processor latency and writes dry.wav, wet.wav, matched.wav when possible, clip.wav (dry then matched wet), spectrum.png, time.png, change.png, levels.png and report.json. Defaults to out/Name-01, -02, ... . Same --set and --at syntax as render. Query --fields compare.changes.worst_residual,compare.b.dynamics.warnings.",
        ),
        "snapshot" => (
            "FILE --time 2.75 --out take.png",
            "Private WKWebView at 900×560 CSS px. --time uses a demo or --input WAV, sending real aligned analyzer frames. Omit both for static. --set id=0.5 applies controls. --script test.js runs an expression or async body after paint. Return a JSON value or throw. Fields include geometry, accessibility, controls, script, errors.",
        ),
        "ui" => (
            "FILE --out editor.html",
            "Static WebKit editor with Wave bridge. Custom HTML owns the entire page. No audio. Use web for playback, snapshot for a headless PNG.",
        ),
        "web" => (
            "FILE [--input dry.wav] --out play.html",
            "Portable offline player with the editor and compiled WebAssembly DSP. Input is a mono or stereo WAV. Monitoring starts at −12 dB. First build fetches a checksum-verified WASI SDK. The audio graph follows user playback.",
        ),
        "build" => (
            "FILE [--out dist]",
            "macOS arm64. Run wave doctor once. If plugin_deps is false run wave setup. Outputs locally signed .vst3, .component (AUv2), .app. Does not install or register. Files in products, elapsed seconds in seconds. Keep code and parameter IDs stable.",
        ),
        "spectrum" => (
            "WAV --against dry.wav --fft 8192 --plot peaks.png",
            "Hann-window power average and maximum hold. Spectrum covers DC to Nyquist. --hz selects nearest bin. summary.peaks contains interpolated frequencies and levels. summary.band_power_pct, centroid_hz, rolloff_95_hz, flatness. Raw hz, dbfs, hold_dbfs, reference. Left by default, --channel right for the other side.",
        ),
        "spectrogram" => (
            "WAV --fft 2048 --hop 512 --plot time.png",
            "Hann STFT, dbfs[time][bin]. summary.slices, loudest, brightest, largest_change. Center time = (row × hop + window_frames / 2) / sample_rate. Bin frequency = index × bin_hz. For more than 2M cells choose a larger hop or shorten the clip. Select a region with wave focus.",
        ),
        "focus" => (
            "WAV --offset 1.5 --seconds 0.8 --low 2000 --high 6000 --out band.wav",
            "Extract a stereo frequency range with a tapered FFT mask. Selects full passband by default, --fft 4096. --plot band.png overlays the selection on its source. energy_share compares the same interval. source_peak_s is relative to the file.",
        ),
        "response" => (
            "FILE --fft 32768 --plot response.png",
            "Measure a finite dual-mono impulse on a fresh kernel. --hz 1000 for magnitude_db, phase_deg and group_delay_samples at one bin. summary.bookmarks, nulls_hz, warnings and time. Use --amp to check level dependence. A time-varying or nonlinear processor has no single fixed response. Capture longer than the delay.",
        ),
        "harmonics" => (
            "WAV --freq 997 --plot partials.png",
            "Use a steady sinusoid of known frequency. Fit up to 64 in-band orders. thd_db, thdn_db, summary.odd_dbc, summary.even_dbc, strongest, residual_dbfs, warnings. Folded tones are alias candidates. --fields harmonics.2.dbc measures H3.",
        ),
        "analyze" => (
            "WAV --plot levels.png",
            "Integrated lufs, true_peak_dbtp, RMS, crest, width, correlation, band_power_fractions. dynamics.timeline, first_clip, loudest, worst_mono, warnings identify events in seconds. LUFS may be undefined for short or silent audio.",
        ),
        "compare" => (
            "A.wav B.wav --plot change.png --match matched.wav",
            "Use aligned sources of identical length and rate. Raw B−A, level-matched residual, spectral_change.bands and lag, changes.worst_level and worst_residual. --difference writes B−A. Match uses LUFS, then RMS. It can exceed full scale. Positive lag means B is later and never shifts it.",
        ),
        "bench" => (
            "FILE --rate 48000 --block 128 --iterations 20000 --automate",
            "Measures the stereo kernel, with optional parameter changes. Inspect callback_ns.p99, deadline_misses, mean_budget_pct, faults. Preflight, GUI, host and I/O are outside the timed callback.",
        ),
        "generate" => (
            "demo --seconds 10 --out dry.wav",
            "Sine, impulse, noise, two-tone, sweep, pink, square, silence and demo. Use lowercase. --rate Hz, --freq Hz, --amp linear peak, --seed integer.",
        ),
        "listen" => (
            "WAV --offset 1 --seconds 2 --out clip.wav",
            "Extract a stereo float file. No system playback. wave focus adds frequency limits. wave audition writes a short A/B clip.",
        ),
        "edit" => (
            "FILE SYMBOL --expr 'input * 0.5'",
            "Preview a checked expression edit. Add --expect OLD to guard against concurrent changes, --apply to publish. Supports let, output, spectral targets and observation expressions.",
        ),
        "symbols" => (
            "FILE [--query NAME]",
            "Names, kinds, types and source locations. A substring query filters names. Use wave inspect FILE NAME for the exact expression.",
        ),
        "graph" => (
            "FILE",
            "Direct dependencies for each defined name. Use affected for impact analysis.",
        ),
        "references" => (
            "FILE NAME",
            "Direct users of a name, including state updates and spectral inputs.",
        ),
        "affected" => (
            "FILE NAME",
            "Transitive dependents, including effects on output. Feedback cycles do not repeat nodes.",
        ),
        "emit" => (
            "FILE --out generated",
            "Write the native kernel header, editor and parameter metadata to a directory. Build does this automatically.",
        ),
        "skill" => (
            "[syntax|dsp|spectral|ui|audio|agent]",
            "Get one authoring topic. Use wave describe COMMAND for an individual operation or --json --full to include its argument schema.",
        ),
        "describe" => (
            "COMMAND",
            "Concise command help, example and interpretation. Use --fields arguments --full --json for the option schema.",
        ),
        "doctor" => (
            "",
            "Check compiler, language services and plugin build prerequisites. Run wave setup if plugin_deps is false.",
        ),
        "setup" => (
            "",
            "Fetch the pinned JUCE archive and CMake and Ninja into the Wave tools cache. Requires local macOS compiler tools and Python 3. No DAW or shell configuration changes.",
        ),
        _ => ("", ""),
    }
}

pub fn describe(name: &str) -> Result<Value> {
    let cli = Cli::command();
    let command = cli
        .find_subcommand(name)
        .context("unknown command. Try wave --help")?;
    let heading = command
        .get_about()
        .map(|s| s.to_string())
        .unwrap_or_default();
    let (example, note) = help(command.get_name());
    let mut args = Vec::new();
    let mut fields = vec![];
    for arg in command.get_arguments().filter(|arg| !arg.is_global_set()) {
        let id = arg.get_id().to_string();
        let flag = arg
            .get_long()
            .map(|v| format!("--{v}"))
            .unwrap_or_else(|| id.to_uppercase());
        let defaults = arg
            .get_default_values()
            .iter()
            .map(|v| v.to_string_lossy().to_string())
            .collect::<Vec<_>>();
        fields.push(flag.clone());
        args.push(json!({"name":flag,"required":arg.is_required_set(),"defaults":defaults,"help":arg.get_help().map(|h|h.to_string())}));
    }
    let usage = if !example.is_empty() {
        format!("wave {name} {example}")
    } else {
        format!("wave {name} {}", fields.join(" "))
            .trim_end()
            .to_string()
    };
    let options = if example.is_empty() {
        String::new()
    } else {
        fields
            .iter()
            .filter(|n| n.starts_with("--") && !example.contains(n.as_str()))
            .cloned()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let hint = if fields.iter().any(|f| f == "--plot") {
        "PNG or SVG. --fields selects data, --save full.json keeps full precision and arrays on disk."
    } else {
        ""
    };
    let text = [
        heading.as_str(),
        usage.as_str(),
        note,
        options.as_str(),
        hint,
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join("\n");
    Ok(json!({"command":name,"text":text,"arguments":args}))
}
