//! Discover one operation at a time. The parser owns names, flags and defaults.
use crate::Cli;
use anyhow::{Context, Result, ensure};
use clap::CommandFactory;
use serde_json::{Value, json};

fn help(name: &str) -> (&'static str, &'static str) {
    match name {
        "init" => (
            "[DIR] [--name Glow] [--code Wglw] [--vendor NAME]",
            "Start here or create a directory. Writes Sound.mud, View.mudx, mud.toml (vendor defaults to MUD), and .gitignore. Reuses a single .mud file. With several, select its stem using --name. Existing files are kept. Paths in created and kept are relative to the project. For one new file use mud new.",
        ),
        "new" => (
            "Name.mud [--code Wabc] | mud new View.mudx | mud new Strip.html --transport",
            "Create a gain effect or native MUDX source. Add view \"View.mudx\"; inside the plugin. See mud guide view. Use --transport for editable player controls. Existing files are never replaced. A fresh code is written once. Keep it stable. --code assigns a specific four-character ID starting in uppercase. Check a set with mud check A.mud B.mud.",
        ),
        "inspect" => (
            "FILE [NAME]",
            "Use spectral_stages and offline_quality for FFT and bounce settings. One name shows a definition and its dependencies. Otherwise params is an array of id, optional label, unit, min, max, default, smooth_ms and optional choices. --fields params.0.choices lists option names and values on a Choice. oversample is the default, oversample_param selects the rate and oversample_offline reports a constant bounce rate. Use --json --fields params for all controls without source locations.",
        ),
        "check" => (
            "FILE [MORE_FILES...]",
            "Check entry points, including their fragments. Success is silent. First error has a code, file, line and column. Multiple entries also reject duplicate plugin codes ignoring case. Use different output paths for effects with the same name.",
        ),
        "test" => (
            "FILE [--suite Name.test.json --case NAME | --replay RATE/BLOCK[/stereo]] [--out WAV]",
            "Checks reset, block boundaries and parameter extremes. --out saves the highest-peak automation run. --case NAME runs one exact named test without stress checks. Its --out saves the passing audio. --fields stress includes the exact initial and target settings. --replay 48000/31 or 48000/31/stereo runs one case, skipping suite and block comparisons. Adds Name.test.json when present. Each case takes name, signal or input WAV, optional set/at, and expect bounds [lo,hi]. Use align for latency, windows for timed checks and bands for gain_db or outside_db. See mud guide tests, mud guide band-test and mud guide outside_db.",
        ),
        "render" => (
            "FILE --signal demo --seconds 10 --align [--offline] --out wet.wav",
            "--input dry.wav or generated sine (default), sweep, two-tone, demo, noise, stereo-noise, square, pink, impulse, silence. --set id=0.5 --at 1.2:id=0.8 --tap name --tail 2. Add --trim-tail -90 to keep the decay plus 250 ms within that limit. --bpm 120 --at 0.5:@bpm=90 sets tempo. For external inputs use --sidechain key.wav --at 0:@note60=127 --at 1:@cc1=64. WAV is float stereo. --align removes declared latency. Fields include faults, frames, process_ms, metrics.dynamics and metrics.lufs.",
        ),
        "audition" => (
            "FILE [--input dry.wav] [--offline] [--out new-directory]",
            "One native pass. Generates a ten-second demo by default, aligns processor latency and writes dry.wav, wet.wav, matched.wav when possible, clip.wav (dry then matched wet), spectrum.png, time.png, change.png, levels.png and report.json. Defaults to out/Name-01, -02, ... . Same --set and --at syntax as render. Query --fields compare.changes.worst_residual,compare.b.dynamics.warnings.",
        ),
        "snapshot" => (
            "FILE --time 2.75 --history 2 --out take.png",
            "Default 900×560 CSS px. --scale 1 saves at layout size (default 2). --no-image for checks. --sizes 390x700,900x560 tests resizing, optionally --out DIR for PNGs. Add --canvas for text collisions. See mud guide layouts. --time uses the HTML loop (≤30s) or .mud demo/--input WAV. --history 0.2 replays up to 6s before capture. --set id=0.5 applies controls. --script test.js runs in the editor after replay. Return JSON or throw. Fields include geometry, player.geometry, controls, layout, layouts, script, errors.",
        ),
        "ui" => (
            "FILE --out editor.html | MUD.d.ts",
            "Static preview. Edit View.mudx. Read mud guide view for native UI. For HTML projects use mud guide api and --out MUD.d.ts. Use web for playback, snapshot for a headless PNG.",
        ),
        "web" => (
            "FILE [--input loop.wav]... [--bpm 110] [--transport Player.html] --out play.html",
            "Standalone offline HTML with the editor, DSP and Save WAV. Repeat --input for a selector, or omit it for the built-in demo. Save WAV renders a fresh latency-aligned pass independent of playback level. The file picker decodes browser-supported audio. For custom controls run mud new Strip.html --transport and mud guide player-state.",
        ),
        "build" => (
            "FILE [--out dist]",
            "macOS arm64. Run mud doctor once. Build downloads missing dependencies automatically. Outputs locally signed .vst3, .component (AUv2), .app. Does not install or register. Files in products, elapsed seconds in seconds. Set the creator in mud.toml beside FILE. See mud guide vendor. Keep code and parameter IDs stable.",
        ),
        "spectrum" => (
            "WAV --against dry.wav --fft 8192 --plot peaks.png",
            "Hann-window power average and maximum hold. Compare summary.clip_rms_dbfs to the Hann-weighted summary.rms_dbfs. --hz 3000,16000 selects nearest bins. --fields points.hz,points.dbfs,points.hold_dbfs or points.delta_db against a reference (null below -120 dBFS on either side). One --hz gives scalars. summary.peaks contains interpolated frequencies and levels. summary.band_power_pct, centroid_hz, rolloff_95_hz, flatness. Raw hz, dbfs, hold_dbfs, reference. Left by default. --channel stereo adds left_dbfs, right_dbfs, mid_dbfs, side_dbfs, rl_phase_deg (R−L), coherence (magnitude squared), mono_loss_db, mono_null and stereo.worst_fold. Coherence needs two non-overlapping active windows in both channels.",
        ),
        "spectrogram" => (
            "WAV --at 0.5,1 --hz 3000,16000 --plot time.png",
            "Multiresolution image. Set --fft or --hop to plot the numeric grid. Data uses Hann STFT (default 1024), dbfs[time][bin]. --channel stereo averages L/R power. summary.slice_s_hz_dbfs in short JSON. --fields summary.slices for full records, summary.loudest for the peak interval. Center = first_center_s + row × hop_seconds. Bin frequency = index × bin_hz. --at times and --hz frequencies select up to 64 cells. points.0.time_s and hz report actual centers. Auto includes clipped edge windows with partial=true and increases hop to fit 2M cells. Explicit --hop in samples uses full windows starting at 0. Check unmeasured for gaps and tail peaks. --page ROW,BIN,ROWS,BINS reads one rectangle up to 4096 cells. Use --fields dbfs,selection for exact values and offsets.",
        ),
        "focus" => (
            "WAV --offset 1.5 --seconds 0.8 --low 2000 --high 6000 --out band.wav",
            "Extract a stereo frequency range with a tapered FFT mask. Selects full passband by default, --fft 4096. --plot band.png overlays the selection on its source. energy_share compares the same interval. source_peak_s is relative to the file.",
        ),
        "response" => (
            "FILE --fft 32768 --plot response.png",
            "Measure a finite dual-mono impulse on a fresh kernel. --hz 1000 for magnitude_db, phase_deg and group_delay_samples. --hz 1000,3000 for multiple points. summary.bookmarks, nulls_hz, warnings and time. Use --amp to check level dependence. A time-varying or nonlinear processor has no single fixed response. Capture longer than the delay.",
        ),
        "harmonics" => (
            "WAV --freq 997 --plot partials.png",
            "Use a steady sinusoid of known frequency. Fit up to 64 in-band orders. thd_db, thdn_db, summary.odd_dbc, summary.even_dbc, strongest, residual_dbfs, warnings. Folded tones are alias candidates. --fields harmonics.2.dbc measures H3.",
        ),
        "analyze" => (
            "WAV [--at 0.1,1.25] --plot levels.png",
            "Integrated lufs, true_peak_dbtp, RMS, crest, mid_peak, side_peak, width, correlation, band_power_fractions. dynamics.timeline, first_clip, loudest, worst_mono, warnings identify events in seconds. LUFS may be undefined for short or silent audio. --at selects a 50 ms interval (longer on very long files). points.0.momentary_lufs uses the 400 ms ending there. --save includes history.rows.",
        ),
        "compare" => (
            "dry.wav wet.wav [--bands 3000..5000,11000..18500] [--plot change.png]",
            "Aligned WAVs of equal length and rate. --bands measures RMS gain through the same filters as focus. Band gain needs both levels at or above -120 dBFS. --fft 4096. --fields bands.gain_db or bands.0.a.rms_dbfs. --window 0.103..0.115,0.6..0.68 limits measurements in seconds. With both, rows are band then window. --hz 3200,16000 queries stereo Welch bins. points.delta_db is null below the input gate. detail.loss, detail.gain and detail.peak locate changes. --save includes detail.hz, a_dbfs, b_dbfs, delta_db and residual_dbfs. --difference diff.wav writes B−A. --match matched.wav level-matches B.",
        ),
        "bench" => (
            "FILE --rate 48000 --block 128 --iterations 20000 --automate",
            "Measures the stereo kernel, with optional parameter changes. Inspect mean_budget_pct, p999_budget_pct, max_budget_pct and deadline_misses. For large FFTs see mud guide spread. Preflight, GUI, host and I/O are outside the timed callback.",
        ),
        "generate" => (
            "demo --seconds 10 --out dry.wav",
            "Sine, impulse, noise, stereo-noise, two-tone, sweep, pink, square, silence and demo. Use lowercase. --rate Hz, --freq Hz, --amp linear peak, --seed integer.",
        ),
        "listen" => (
            "WAV --offset 1 --seconds 2 --out clip.wav",
            "Default stereo float WAV at source rate. --preview writes 48 kHz PCM16. --rate 24000 selects a smaller preview (12 kHz bandwidth limit). --peak 0.84 explicitly normalizes. Otherwise gain stays at unity unless PCM16 would clip. Check gain_db. Attach the WAV via an audio tool. No speaker playback or encoded text.",
        ),
        "edit" => (
            "FILE SYMBOL --expr 'input * 0.5'",
            "Preview a checked expression edit. Add --expect OLD to guard against concurrent changes, --apply to publish. Supports let, output, spectral targets and observation expressions.",
        ),
        "symbols" => (
            "FILE [--query NAME]",
            "Names, kinds, types and source locations. A substring query filters names. Use mud inspect FILE NAME for the exact expression.",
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
            "Low-level SDK export for embedding MUD in another application. For plugin authoring, use inspect, probe, snapshot and build. The host already compiles the processor and embeds its editor.",
        ),
        "skill" => (
            "[topics|TERM]",
            "Read one authoring section. Use mud guide skill for agent setup. Try mud guide delay, mud guide MUD.onAudio or mud guide presets. Use mud describe COMMAND for flags and output.",
        ),
        "describe" => (
            "COMMAND [FIELD]",
            "Read usage or search --fields paths without running a command. Try mud describe spectrum phase, mud describe compare gain or mud describe analyze fields. Results show observed types, [] for columns and example options. Values may be null and available fields depend on inputs. Add --json for matches.path or --full for all matches. Use --fields arguments --json on command help for option details.",
        ),
        "doctor" => (
            "",
            "Check compiler, language services and plugin build prerequisites. Run mud setup to prefetch build tools.",
        ),
        "decay" => (
            "WAV [--period-ms 410 --start-ms 400] [--plot echoes.png]",
            "Use render FILE --signal impulse --tail 5 --out echoes.wav first. Crossings measure remaining captured energy after onset. A known repeat interval gives RMS, stereo balance R−L, crest and centroid per repeat. --start-ms counts from file start. Fields periods.0.balance_db, periods.1.centroid_hz. Fields regular_spacing_ms, crossings.db60.elapsed_ms, events.0.channel, tail.rms_dbfs, warnings. Retriggered peaks are heuristic. For room or delay timing use a clean impulse.",
        ),
        "portable" => (
            "FILE --out out/portable",
            "Export standalone CMake sources for VST3 and desktop app. Use a fresh directory. Requires local JUCE 8 or a JUCE package at build time. See mud guide portable.",
        ),
        "rehearse" => (
            "FILE --build --capture out/take --at 1 --duration 2 --movie out/demo.mov",
            "macOS native VST3. Fresh folder for numbered PNGs, manifest and processed WAV. Omit --duration for one image. Use --script events.json for timed input, --baseline DIR to compare frames, --size 900x560 or --set drive=6. Run mud guide rehearsal for a script.",
        ),
        "validate" => (
            "FILE [--out dist --editor [--capture DIR] | --web Name.html [--play | --timeline check.js]]",
            "Checks local VST3 and AU identity, controls, latency, bypass, state and audio against the kernel at 48 kHz. Tempo defaults to 120 BPM. --editor checks automation and reopen. --capture DIR saves native PNGs. Fields vst3.max_abs, au.receipt, au.editor. --web checks embedded WASM and aligned bypass in Node. Match mud web --bpm, including omission. Fields max_abs, rms, bypass_max_abs. Add --play for trusted HTML to test controls, spectra and WAV import/export in muted WebKit. Save WAV vs native: playback.export.max_abs. --script test.js runs at frame 45056 and returns playback.script, playback.checkpoint.rms_dbfs. Use --timeline test.js and await MUDTest.advance() for moving meters. See mud guide timeline.",
        ),
        "probe" => (
            "FILE --hz 440,3200,12000 --db -18,-6 --plot gain.png",
            "Tests each sine independently or fits all at once with --together. --db is peak dBFS per tone. --vary id=0,0.5,1 tries three settings. Aligns latency, discards --warmup, then measures --seconds. Use --rate 44100,48000,192000 for rate checks. To compare attack and sustain in one pass, replace warmup and seconds with --window 0.003..0.015,0.5..0.58 (seconds from onset). rows.0.left.gain_db and phase_deg are relative to dry. THD and THD+N use the left channel for isolated tones only. No WAV files.",
        ),
        "sweep" => (
            "FILE --vary mix=0,0.5,1 --input dry.wav",
            "Compare settings on a reset, latency-aligned kernel. Repeat --vary id=a,b for a grid, or use --presets bank.json with [{\"name\":\"Soft\",\"set\":{\"mix\":0.3}}]. Mix --input WAV and --signal NAME. WAVs come first at native rates. --rate, --amp, --seed, --freq apply to generated signals in a mixed batch. --seconds applies to all. Ten seconds of demo by default. --tail adds silence, --clips NEW_DIR saves matched A/B pairs. --plot grid.png visualizes levels and stereo by row. worst_mono locates the worst active 100 ms fold. --fields rows.settings,rows.worst_mono selects each row. --save grid.json keeps every row.",
        ),
        "update" => (
            "[--check]",
            "Compare the Apple Silicon release with this executable. --check reports current, latest, status and available without installing. With no flag, update the managed installation in place, including the manual. Never downgrades a newer version.",
        ),
        "self-install" => (
            "--prefix DIR",
            "Install the current MUD executable and its embedded manual into DIR.",
        ),
        "setup" => (
            "",
            "Fetch the pinned JUCE archive and CMake and Ninja into the MUD tools cache. Requires local macOS compiler tools. No DAW or shell configuration changes.",
        ),
        _ => ("", ""),
    }
}

/// Search observed paths without opening a project, loading a DSP kernel or
/// constructing its measurements. Only the describe command scans this data.
pub fn selectors(command: &str, term: &str) -> Result<Value> {
    let term = term.trim().to_ascii_lowercase().replace('-', "_");
    ensure!(
        !term.is_empty() && term.len() <= 96,
        "use a field name or 'fields'"
    );
    let mut matches = Vec::new();
    let mut known = false;
    for row in include_str!("result_fields.tsv").lines() {
        let mut cells = row.split('\t');
        if cells.next() != Some(command) {
            continue;
        }
        known = true;
        let kind = cells.next().unwrap();
        let example = cells.next().unwrap();
        for path in cells.next().unwrap().split_ascii_whitespace() {
            let key = path.to_ascii_lowercase();
            let root = term == "fields";
            if (root && !key.contains('.')) || (!root && key.contains(&term)) {
                let last = key.rsplit('.').next().unwrap();
                // Put a usable exact selection before a longer partial match.
                let rank = if root {
                    0
                } else if key == term {
                    1
                } else if last == term {
                    2
                } else if last.starts_with(&term) {
                    3
                } else if last.contains(&term) {
                    4
                } else {
                    5
                };
                matches.push((rank, path.matches('.').count(), path, kind, example));
            }
        }
    }
    ensure!(
        known,
        "no field examples for {command}. Try mud describe {command}"
    );
    matches.sort_unstable();
    let rows = matches
        .into_iter()
        .map(|(_, _, path, kind, example)| {
            let mut result = json!({"path":path,"type":kind});
            if example != "-" {
                result["example"] = json!(example);
            }
            result
        })
        .collect::<Vec<_>>();
    Ok(json!({"command":command, "query":term, "count":rows.len(), "matches":rows}))
}

pub fn describe(name: &str) -> Result<Value> {
    if matches!(
        name,
        "start" | "syntax" | "dsp" | "spectral" | "audio" | "host" | "agent"
    ) {
        let data = crate::query::skill(Some(name))?;
        let msg = crate::text::format(
            &crate::Action::Skill {
                topic: Some(name.to_owned()),
            },
            &data,
        );
        return Ok(json!({"command":name,"text":msg,"topic":data}));
    }
    command_help(name)
}

pub(crate) fn command_help(name: &str) -> Result<Value> {
    let cli = Cli::command();
    let command = cli
        .find_subcommand(name)
        .context("unknown command. Try mud --help")?;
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
        format!("mud {name} {example}")
    } else {
        format!("mud {name} {}", fields.join(" "))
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
        "PNG or SVG. --fields selects values. --full expands. --save report.json writes all."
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

#[test]
fn every_command_has_room_for_default_json_help() {
    for command in Cli::command().get_subcommands() {
        let name = command.get_name();
        let result = command_help(name).unwrap();
        let json = json!({"ok":true, "command":name, "text":result["text"]});
        let bytes = serde_json::to_vec(&json).unwrap().len() + 1;
        assert!(
            bytes <= 1024,
            "mud describe {name} --json needs {bytes} bytes"
        );
    }
}
