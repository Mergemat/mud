//! Small-by-default CLI. Pass --full for array data or --save to retain it locally.
mod audio;
mod catalog;
mod decay;
mod demo;
mod desktop;
mod examples;
mod experiments;
mod find;
mod install;
mod installer;
mod lang;
mod listening;
mod lsp;
mod movie;
mod native;
mod package;
mod plots;
mod portable;
mod product;
mod project;
mod protocol;
mod query;
mod rehearsal;
mod sdk;
mod text;
mod toolchain;
mod update;
mod verify;
mod web;

use anyhow::{Context, Result, bail, ensure};
use audio::Audio;
use clap::{Args, Parser, Subcommand};
use mud::{compiler, lab};
use native::Engine;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::ExitCode,
};

#[derive(Parser)]
#[command(
    name = "mud",
    version = env!("MUD_BUILD_VERSION"),
    about = "Compile, audition and measure MUD plugins",
    override_help = concat!("MUD ",env!("MUD_BUILD_VERSION"),"   mud <command> [options]

Learn     guide [TOPIC]   commands   search WORDS...   describe COMMAND [--full] [--json]
          describe --errors   find WORDS...   find COMMAND FIELD
DSP       lang (sample and FFT execution)   lang search WORDS   lang describe NAME   lang list   lang complete FILE --at LINE:COLUMN
Start     init [DIR]   new Name.mud   new View.mudx   doctor   setup   update   self-install
          examples [search|show|run]   init DIR --example spectral   try FILE --expr EXPR --compare --bench
Source    check   inspect   explain   symbols   graph   affected   references   edit
Audio     generate   render   audition   listen   focus   analyze   spectrum   spectrogram
          response   harmonics   compare   probe   sweep   decay   test   bench
Product   snapshot   web   build   package   validate   rehearse   portable   ci   ui
Tools     serve   lsp

mud guide   →   mud init Glow   →   cd Glow   →   mud check Sound.mud   →   mud audition Sound.mud
mud COMMAND --help   for options
Audio reports start with a summary. --full expands it. --fields selects exact values.\n--json   --save out/result.json   --budget BYTES   -q")
)]
struct Cli {
    #[command(subcommand)]
    action: Action,
    #[command(flatten)]
    display: protocol::Display,
}

#[derive(Subcommand)]
enum CiAction {
    /// Build a pushed commit on the plugin repository's GitHub Actions runners
    Build {
        file: PathBuf,
        #[arg(long, default_value = "dist")]
        out: PathBuf,
    },
}

#[derive(Subcommand)]
enum Action {
    /// Search, print or run complete DSP examples offline
    Examples {
        #[command(subcommand)]
        action: Option<examples::Command>,
    },
    /// Try an expression in memory. Compare and benchmark without writing project files
    Try(examples::Trial),
    /// Start a plugin project with a bare processor, native editor and settings
    Init {
        /// Project directory (created if missing)
        #[arg(default_value = ".")]
        dir: PathBuf,
        /// New plugin name or existing entry stem. New projects use Sound.mud
        #[arg(long)]
        name: Option<String>,
        /// Four-character host ID for a new effect. Existing IDs stay fixed
        #[arg(long)]
        code: Option<String>,
        /// Plugin role and host I/O (default effect)
        #[arg(long, value_enum)]
        kind: Option<project::Kind>,
        /// Creator shown by plugin browsers. Stored in mud.toml
        #[arg(long)]
        vendor: Option<String>,
        /// Start an effect from a runnable processor. List with mud examples
        #[arg(long)]
        example: Option<String>,
        /// Add a GitHub Actions workflow for mud ci build
        #[arg(long)]
        ci: bool,
    },
    /// Create a bare processor (.mud) or editable native view (.mudx)
    New {
        file: PathBuf,
        #[arg(long)]
        code: Option<String>,
        /// Edit a bare player strip for mud web --transport
        #[arg(long, conflicts_with = "code")]
        transport: bool,
        /// Copy the editable mud/ui components into a local .mudx module
        #[arg(long, conflicts_with_all = ["code","transport"])]
        library: bool,
    },
    /// Print the offline plugin guide to DSP, spectral processing, editors, testing and delivery
    #[command(
        after_help = "Examples: mud guide   |   mud guide spectral   |   mud guide spectral \"Callback timing\""
    )]
    Guide {
        /// start, language, spectral, audio, views, html, products, build or skill
        topic: Option<String>,
        /// Heading from mud find, within the selected topic
        section: Option<String>,
    },
    /// Discover DSP syntax, execution rules and editor completions offline
    Lang {
        #[command(subcommand)]
        action: Option<lang::Command>,
    },
    /// List commands by category. Use --full for descriptions
    Commands {
        /// Restrict the list to learn, start, source, audio, product or tools
        #[arg(long)]
        category: Option<String>,
    },
    /// Find commands by name, task or option. For DSP symbols and guides use mud find
    Search {
        #[arg(required = true)]
        words: Vec<String>,
    },
    /// Show usage, an example and result fields. Use --full for argument details
    Describe {
        /// Command name, for example render or ci build
        #[arg(required_unless_present = "errors", num_args = 1..=2)]
        command: Vec<String>,
        /// List diagnostic codes and what to check before retrying
        #[arg(long, conflicts_with = "command")]
        errors: bool,
    },
    /// Search tools and skill references, or find result paths with mud find spectrum phase
    Find {
        #[arg(required = true)]
        words: Vec<String>,
    },
    /// Install native plugin build dependencies in the MUD cache
    Setup,
    /// Update the installed CLI and skill from mud.omarov.sh (Apple Silicon)
    Update {
        /// Compare versions and builds without changing the installation
        #[arg(long)]
        check: bool,
    },
    /// Install MUD for this user with its own tools, cache and offline guide
    SelfInstall {
        /// Use a standalone installation directory instead of the user default
        #[arg(long)]
        prefix: Option<PathBuf>,
    },
    /// Type and real-time checks. Multiple entries also check for conflicting plugin codes
    Check { file: PathBuf, others: Vec<PathBuf> },
    /// Explain the compiled execution schedule, stereo sharing, latency and repeated work
    Explain(query::Explain),
    /// Model, signal metadata and DSP workload at a host rate, or one definition
    Inspect {
        file: PathBuf,
        symbol: Option<String>,
        /// Host sample rate for the workload (Hz)
        #[arg(long, default_value_t = 48000, conflicts_with = "symbol")]
        rate: u32,
        /// Host frames per callback for the workload
        #[arg(long, default_value_t = 128, conflicts_with = "symbol")]
        block: usize,
        /// Select live settings for the workload, e.g. --set quality=High
        #[arg(long, conflicts_with = "symbol")]
        set: Vec<String>,
        /// Apply the plugin's bounce settings to the workload
        #[arg(long, conflicts_with = "symbol")]
        offline: bool,
    },
    /// List definitions with optional name filtering
    Symbols {
        file: PathBuf,
        #[arg(long)]
        query: Option<String>,
    },
    /// Direct dependencies by definition
    Graph { file: PathBuf },
    /// Transitive dependents of a definition
    Affected { file: PathBuf, symbol: String },
    /// Direct users of a definition
    References { file: PathBuf, symbol: String },
    /// Check a local expression replacement. Write only with --apply
    Edit {
        file: PathBuf,
        symbol: String,
        #[arg(long, allow_hyphen_values = true)]
        expr: String,
        #[arg(long)]
        apply: bool,
        #[arg(long)]
        expect: Option<String>,
    },
    /// Export C++ integration files for an external build system
    #[command(hide = true)]
    Emit {
        file: PathBuf,
        #[arg(long, default_value = "out/generated")]
        out: PathBuf,
    },
    /// Export a CMake project for desktop VST3 and standalone builds
    Portable {
        file: PathBuf,
        #[arg(long, default_value = "out/portable")]
        out: PathBuf,
    },
    /// Run optional GitHub Actions builds in your plugin repository
    Ci {
        #[command(subcommand)]
        action: CiAction,
    },
    /// Build a native installer (.pkg, .exe or .deb) with optional distribution signing
    Package(installer::Options),
    /// Build locally. VST3 and standalone, plus AU on macOS
    Build {
        file: PathBuf,
        #[command(flatten)]
        formats: desktop::Formats,
        /// Build both Apple Silicon and Intel slices on macOS
        #[arg(long)]
        universal: bool,
        /// Local target. Cross builds use MUD_TOOLCHAINS/<target>.cmake
        #[arg(long, value_enum, conflicts_with_all = ["universal", "all"])]
        target: Option<desktop::Target>,
        /// Build all four desktop targets locally. Requires a Mac with cross toolchains
        #[arg(long, conflicts_with = "universal")]
        all: bool,
        #[arg(long, default_value = "dist")]
        out: PathBuf,
    },
    /// Run a scripted native VST3 session and capture frames and sound on macOS
    Rehearse {
        file: PathBuf,
        #[command(flatten)]
        options: rehearsal::Rehearsal,
        /// Build the products from source before capture
        #[arg(long)]
        build: bool,
        /// Encode a QuickTime movie with processed audio (requires --duration)
        #[arg(long, value_name = "FILE.mov")]
        movie: Option<PathBuf>,
    },
    /// Check the local VST3 and AU or an offline WebAudio export against the source
    Validate {
        file: PathBuf,
        #[command(flatten)]
        options: product::Validation,
    },
    /// Emit an editor preview (.html) or its TypeScript declarations (.d.ts)
    Ui {
        file: PathBuf,
        #[arg(long, default_value = "out/editor.html")]
        out: PathBuf,
    },
    /// Bundle a playable WebAssembly audio preview
    Web {
        file: PathBuf,
        /// Simulate host tempo in quarter notes per minute. Unset uses the processor fallback
        #[arg(long,value_parser=crate::audio::tempo_value)]
        bpm: Option<f64>,

        #[arg(long, default_value = "out/play.html")]
        out: PathBuf,
        /// One WAV per demo loop. Repeat to embed selectable sources
        #[arg(long)]
        input: Vec<PathBuf>,
        /// Optional standalone HTML for custom playback controls
        #[arg(long)]
        transport: Option<PathBuf>,
    },
    /// Inspect a .mud editor or a built player .html in WebKit
    Snapshot {
        file: PathBuf,
        #[command(flatten)]
        capture: product::Capture,
        #[arg(long)]
        set: Vec<String>,
        #[arg(long)]
        script: Option<PathBuf>,
        #[command(flatten)]
        replay: product::Replay,
    },
    /// Measure gain, phase, distortion and dynamics across tones and levels
    Probe(experiments::Probe),
    /// Compare parameter combinations in one native run
    Sweep(experiments::Sweep),
    /// Generate a stereo float WAV from a named source
    Generate {
        signal: String,
        #[arg(long)]
        out: PathBuf,
        #[command(flatten)]
        source: Source,
    },
    /// Render plugin audio to a WAV with a source, tap or automation
    Render(Render),
    /// Render and compare a plugin. Returns figures and a matched A/B clip
    Audition(Render),
    /// Extract and measure a time and frequency region of stereo audio
    Focus(listening::Focus),
    /// Measure echo timing and room reverberation time (--rt60)
    Decay {
        file: PathBuf,
        /// Measure START..END seconds. Times in the result are relative to START
        #[arg(long, value_name = "START..END")]
        window: Option<audio::Window>,
        /// Fit broadband and octave RT60 and measure L/R arrival in an impulse recording
        #[arg(long, conflicts_with = "period_ms")]
        rt60: bool,
        /// Analyze each successive interval, e.g. 410 for a 410 ms delay
        #[arg(long)]
        period_ms: Option<f64>,
        /// Begin the first interval here, in milliseconds from the selected start
        #[arg(long, requires = "period_ms", default_value_t = 0.)]
        start_ms: f64,
        #[arg(long, visible_alias = "image")]
        plot: Option<PathBuf>,
    },
    /// Loudness, true peak, spectrum summary and stereo statistics
    Analyze {
        file: PathBuf,
        /// Measure START..END seconds. Times in the result are relative to START
        #[arg(long, value_name = "START..END")]
        window: Option<audio::Window>,
        /// Inspect local levels and phase at one or more times in seconds
        #[arg(long, value_delimiter = ',')]
        at: Vec<f64>,
        /// Write a labeled PNG or SVG summary
        #[arg(long, visible_alias = "image")]
        plot: Option<PathBuf>,
    },
    /// Measure spectral peaks, frequency drift, persistence and secondary partials
    Spectrum {
        file: PathBuf,
        /// Measure START..END seconds. Times in the result are relative to START
        #[arg(long, value_name = "START..END")]
        window: Option<audio::Window>,
        /// Overlay a reference signal at the same sample rate
        #[arg(long)]
        against: Option<PathBuf>,
        /// Hann FFT size, power of two from 16 to 4194304
        #[arg(long, default_value_t = 4096)]
        fft: usize,
        /// Query the nearest bins to these frequencies
        #[arg(long, value_delimiter = ',')]
        hz: Vec<f64>,
        /// left, right, or stereo for cross-channel phase, coherence and mono loss
        #[arg(long, default_value = "left")]
        channel: String,
        /// Write a labeled PNG or SVG summary
        #[arg(long, visible_alias = "image")]
        plot: Option<PathBuf>,
    },
    /// Time versus frequency bins
    Spectrogram {
        file: PathBuf,
        /// Measure START..END seconds. Times in the result are relative to START
        #[arg(long, value_name = "START..END")]
        window: Option<audio::Window>,
        /// Fixed FFT for both data and image. Default data uses 1024, image uses multiple scales.
        #[arg(long)]
        fft: Option<usize>,
        /// Window step in samples. Defaults to FFT/4, increased for long files
        #[arg(long)]
        hop: Option<usize>,
        /// Matrix slice with zero-based offsets and counts. Example 40,10,3,8
        #[arg(long, value_name="ROW,BIN,ROWS,BINS",conflicts_with_all=["at","hz"])]
        page: Option<lab::TimePage>,
        /// Times in seconds. Pair with --hz for nearest measured cells
        #[arg(long, value_delimiter = ',')]
        at: Vec<f64>,
        /// Frequencies to look up at each time
        #[arg(long, value_delimiter = ',')]
        hz: Vec<f64>,
        /// left, right, or stereo for the average of both channel powers
        #[arg(long, default_value = "left")]
        channel: String,
        /// Write a labeled PNG or SVG summary
        #[arg(long, visible_alias = "image")]
        plot: Option<PathBuf>,
    },
    /// Impulse-response magnitude, phase and group delay
    Response {
        file: PathBuf,
        /// Simulate host tempo in quarter notes per minute. Unset uses the processor fallback
        #[arg(long,value_parser=crate::audio::tempo_value)]
        bpm: Option<f64>,

        #[arg(long, default_value_t = 8192)]
        fft: usize,
        /// Query the nearest bins to these frequencies
        #[arg(long, value_delimiter = ',')]
        hz: Vec<f64>,
        #[arg(long, default_value_t = 48000)]
        rate: u32,
        #[arg(long)]
        set: Vec<String>,
        #[arg(long, default_value_t = 1.0)]
        amp: f32,
        #[arg(long, default_value = "left")]
        channel: String,
        /// Write a labeled PNG or SVG summary
        #[arg(long, visible_alias = "image")]
        plot: Option<PathBuf>,
    },
    /// Measure harmonic distortion (THD, THD+N) and partials of a steady tone
    Harmonics {
        file: PathBuf,
        /// Measure START..END seconds. Times in the result are relative to START
        #[arg(long, value_name = "START..END")]
        window: Option<audio::Window>,
        #[arg(long, default_value_t = 1000.)]
        freq: f64,
        #[arg(long, default_value = "left")]
        channel: String,
        /// Write a labeled PNG or SVG summary
        #[arg(long, visible_alias = "image")]
        plot: Option<PathBuf>,
    },
    /// Compare aligned audio and optionally write matched B or raw B minus A
    Compare {
        a: PathBuf,
        b: PathBuf,
        /// Inspect specific frequencies in the stereo Welch comparison
        #[arg(long, value_delimiter = ',')]
        hz: Vec<f64>,
        /// Measure passbands in Hz using the same filters as focus, e.g. 3000..5000,11000..18500
        #[arg(long, value_delimiter = ',')]
        bands: Vec<lab::Band>,
        /// FFT length for --bands (default 4096)
        #[arg(long, requires = "bands")]
        fft: Option<usize>,
        /// RMS change in exact regions of the aligned WAVs in seconds, e.g. 0.103..0.115,0.6..0.68
        #[arg(long, value_delimiter = ',')]
        window: Vec<audio::Window>,
        #[arg(long = "match")]
        matched: Option<PathBuf>,
        #[arg(long)]
        difference: Option<PathBuf>,
        /// Write a labeled PNG or SVG summary
        #[arg(long, visible_alias = "image")]
        plot: Option<PathBuf>,
    },
    /// Extract part of a WAV, optionally as a portable PCM16 preview
    Listen(listening::Clip),
    /// Verify reset, block boundaries, parameters and optional test suite
    Test {
        file: PathBuf,
        #[arg(long)]
        suite: Option<PathBuf>,
        /// Run one authored test by exact name, skipping the built-in grid
        #[arg(long, value_name = "NAME", conflicts_with = "replay")]
        case: Option<String>,
        /// Run just this automation case from the stress grid, e.g. 48000/31
        #[arg(long, value_name = "RATE/BLOCK[/stereo]", conflicts_with = "suite")]
        replay: Option<verify::StressId>,
        /// Save a passing named case or the highest-peak stress output as float WAV
        #[arg(long, value_name = "WAV")]
        out: Option<PathBuf>,
    },
    /// Measure plugin audio callback times, CPU budget and deadline misses
    Bench {
        file: PathBuf,
        /// Simulate host tempo in quarter notes per minute. Unset uses the processor fallback
        #[arg(long,value_parser=crate::audio::tempo_value)]
        bpm: Option<f64>,

        #[arg(long, default_value_t = 48000)]
        rate: u32,
        #[arg(long, default_value_t = 128)]
        block: usize,
        /// Test 44.1, 48, 96 and 192 kHz at 16, 32, 64 and 128 frames
        #[arg(long, conflicts_with_all = ["block","rate"])]
        matrix: bool,
        /// Pace callbacks and count wakeup delays (macOS default, about 5 minutes for --matrix)
        #[arg(long, default_value_t = cfg!(target_os = "macos"))]
        realtime: bool,
        /// Stress-test back-to-back callbacks (default outside macOS)
        #[arg(long, conflicts_with = "realtime")]
        unpaced: bool,
        /// Timed callbacks per case (10..2000000, up to a billion frames total)
        #[arg(long, default_value_t = 20000)]
        iterations: usize,
        #[arg(long)]
        set: Vec<String>,
        /// Alternate two parameter sets each block, including quality switches
        #[arg(long)]
        automate: bool,
    },
    /// JSON-RPC 2.0 on stdin and stdout
    Serve,
    /// Language Server Protocol over stdio
    Lsp,
    /// Discover toolchain and local build support
    Doctor,
}

#[derive(Args)]
struct Source {
    /// Duration in seconds. Defaults to 2 for generated signals or the whole input
    #[arg(long)]
    seconds: Option<f64>,
    /// Rate for generated audio. WAVs keep their own rate
    #[arg(long)]
    rate: Option<u32>,
    #[arg(long, default_value_t = 1000.)]
    freq: f64,
    /// Linear peak amplitude for generated sources
    #[arg(long, default_value_t = 0.5)]
    amp: f32,
    #[arg(long, default_value_t = 1)]
    seed: u64,
}
impl Source {
    fn read_input(&self, path: &Path, offset: f64, mixed: bool) -> Result<Audio> {
        let (a, _) = Audio::read_region(path, offset, self.seconds, |_, _| (0, 0))?;
        if !mixed {
            ensure!(
                self.rate.is_none_or(|sr| a.rate == sr),
                "--rate must match input sample rate"
            );
            ensure!(
                self.amp == 0.5 && self.freq == 1000. && self.seed == 1,
                "--amp, --seed and --freq apply to generated sources"
            );
        }
        Ok(a)
    }
    fn generate(&self, signal: &str) -> Result<Audio> {
        self.audio(None, signal, 0., 2.)
    }
    fn audio(
        &self,
        path: Option<&Path>,
        signal: &str,
        offset: f64,
        default_seconds: f64,
    ) -> Result<Audio> {
        if let Some(path) = path {
            return self.read_input(path, offset, false);
        }
        Audio::generate(
            signal,
            self.seconds.unwrap_or(default_seconds),
            self.rate.unwrap_or(48000),
            self.freq,
            self.amp,
            self.seed,
        )
    }
}

#[derive(Args)]
struct Render {
    file: PathBuf,
    /// Save outgoing note and CC events to a Standard MIDI file
    #[arg(long)]
    midi_out: Option<PathBuf>,
    /// Attach a WAV for sampleAt and sampleDuration independently of the input bus
    #[arg(long)]
    sample: Option<PathBuf>,
    /// Apply the plugin's host bounce settings, including offline menu automation
    #[arg(long)]
    offline: bool,
    /// External key WAV at the main sample rate. Repeat in bus order
    #[arg(long)]
    sidechain: Vec<PathBuf>,
    /// Simulate host tempo in quarter notes per minute. Unset uses the processor fallback
    #[arg(long,value_parser=crate::audio::tempo_value)]
    bpm: Option<f64>,

    #[arg(long, conflicts_with = "signal")]
    input: Option<PathBuf>,
    /// sine, impulse, demo, sweep, noise, stereo-noise, pink, two-tone, square or silence
    #[arg(long)]
    signal: Option<String>,
    #[command(flatten)]
    source: Source,
    #[arg(long, default_value_t = 128)]
    block: usize,
    /// Repeat for each id=value, in physical units
    #[arg(long)]
    set: Vec<String>,
    /// seconds:id=value for controls, seconds:@bpm=90 or seconds:@bpm=off for tempo
    #[arg(long)]
    at: Vec<String>,
    /// Capture a declared observation in place of output
    #[arg(long)]
    tap: Option<String>,
    /// Append seconds of silence
    #[arg(long, default_value_t = 0.)]
    tail: f64,
    /// Trim only the extension to the last sample above this dBFS level plus 250 ms
    #[arg(
        long,
        requires = "tail",
        allow_negative_numbers = true,
        value_name = "DBFS"
    )]
    trim_tail: Option<f64>,
    /// Start of input in seconds
    #[arg(long, default_value_t = 0., requires = "input")]
    offset: f64,
    /// Compensate processor latency (always on for audition)
    #[arg(long)]
    align: bool,
    /// Render WAV file, or a new output directory for audition
    #[arg(long)]
    out: Option<PathBuf>,
}

fn protect(source: &Path, out: &Path) -> Result<()> {
    if out.exists() {
        ensure!(
            source.canonicalize()? != out.canonicalize()?,
            "output would overwrite the source"
        );
    }
    Ok(())
}

fn protect_editor(c: &compiler::Compiled, out: &Path) -> Result<()> {
    ensure!(
        out.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm")),
        "editor output needs a .html extension"
    );
    for script in c.scripts.iter().filter(|s| s.is_absolute()) {
        protect(script, out)?;
    }
    for model in &c.models {
        protect(&model.path, out)?;
    }
    for impulse in &c.impulses {
        protect(impulse, out)?;
    }
    for input in &c.view_dependencies {
        protect(input, out)?;
    }
    if let Some(view) = &c.view {
        protect(view, out)?;
    }
    Ok(())
}

fn render(r: &Render, review: bool, display: &protocol::Display) -> Result<Value> {
    let out = r.out.as_deref().unwrap_or(Path::new("out/render.wav"));
    audio::check_block(r.block)?;
    let c = compiler::compile(&r.file)?;
    let mut params = audio::settings(&c, &r.set)?;
    let tap = r
        .tap
        .as_ref()
        .map(|t| {
            c.observations
                .iter()
                .position(|id| id == t)
                .with_context(|| format!("unknown tap {t}. Choices: {}", c.observations.join(", ")))
        })
        .transpose()?;
    if let Some(path) = &r.input {
        protect(path, out)?;
    }
    let signal = r
        .signal
        .as_deref()
        .unwrap_or(if review { "demo" } else { "sine" });
    let duration = if review && signal == "demo" { 10. } else { 2. };
    let mut audio = r
        .source
        .audio(r.input.as_deref(), signal, r.offset, duration)?;
    let original = audio.frames();
    if let Some(db) = r.trim_tail {
        ensure!(
            r.tail > 0. && (-160.0..=0.0).contains(&db),
            "use a positive --tail in seconds and --trim-tail from -160 to 0 dBFS"
        );
    }
    audio.tail(r.tail)?;
    let mut events = audio::events(&c, &r.at, &audio)?;
    if r.offline {
        audio::apply_offline(&c, &mut params, &mut events);
    }
    protect(&r.file, out)?;
    for (_, path) in project::sample_paths(&c)? {
        protect(&path, out)?;
    }
    let dry = review.then(|| audio.clone());
    let engine = Engine::load(&c)?;
    let mut k = engine.prepare(audio.rate)?;
    if let Some(sample) = &r.sample {
        protect(sample, out)?;
        k.set_sample(Audio::read(sample)?)?;
    }
    ensure!(
        r.sidechain.len() <= c.sidechains,
        "processor accepts {} sidechain buses",
        c.sidechains
    );
    let side = r
        .sidechain
        .iter()
        .map(|path| -> Result<_> {
            protect(path, out)?;
            Audio::read_key(path, audio.rate, r.offset, original)
        })
        .collect::<Result<Vec<_>>>()?;
    if let Some(path) = &r.midi_out {
        ensure!(!review, "use render for MIDI output");
        ensure!(
            c.midi_output,
            "MIDI export requires sendNote or sendCC in process"
        );
        ensure!(
            path.extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("mid"))
                && path != out,
            "use a separate .mid file for MIDI output"
        );
        ensure!(!path.try_exists()?, "choose a new MIDI output file");
        k.midi_output = Some(Vec::new());
    }
    let ms = k.render_with_side(
        &mut audio,
        audio::Pass {
            params,
            block: r.block,
            bpm: r.bpm,
            events: &events,
            tap,
            timing: audio::Timing::align(review || r.align),
        },
        side,
    )?;
    let decay = r.trim_tail.map(|db| audio.trim_tail(original, db));
    let mut report = json!({"name":c.name,"frames":audio.frames(),"rate":audio.rate,"block":r.block,"tap":r.tap,"bpm":r.bpm,
        "faults":k.faults(),"process_ms":ms,"latency_samples":k.latency_samples(),"aligned":review||r.align,
        "cache_hit":engine.cached,"native_load_ms":engine.load_ms,"kernel_hash":engine.hash});
    if r.offline {
        report["offline_quality"] = json!(c.offline_quality);
    }
    if let Some(result) = decay {
        report["tail"] = result;
    }
    if let Some(mut dry) = dry {
        dry.left.truncate(audio.frames());
        dry.right.truncate(audio.frames());
        return listening::audition(r, &dry, &audio, report);
    }
    if let (Some(path), Some(output)) = (&r.midi_out, &k.midi_output) {
        let (file, count) =
            audio::midi::encode(output, audio.frames(), audio.rate, r.bpm, &events)?;
        audio::write_file(path, file)?;
        report["midi_output"] = json!(path);
        report["midi_output_events"] = json!(count);
    }
    report["output"] = json!(out);
    if let Some(metrics) = display.render_metrics() {
        report["metrics"] = metrics.measure(&audio.left, &audio.right, audio.rate)?;
    }
    audio.write(out)?;
    Ok(report)
}

fn channel<'a>(a: &'a Audio, ch: &str) -> Result<&'a [f32]> {
    match ch {
        "left" => Ok(&a.left),
        "right" => Ok(&a.right),
        _ => bail!("channel must be left or right"),
    }
}

fn with_plot(
    mut bins: Value,
    hz: &[f64],
    file: &Path,
    ch: &str,
    plot: Option<&Path>,
    draw: impl FnOnce(&Path, &Value, &str, &Path) -> Result<()>,
) -> Result<Value> {
    bins["channel"] = json!(ch);
    let nyquist = bins["sample_rate"]
        .as_f64()
        .context("missing sample rate")?
        * 0.5;
    ensure!(
        hz.len() <= 64 && hz.iter().all(|f| (0.0..=nyquist).contains(f)),
        "choose up to 64 frequencies between DC and Nyquist"
    );
    if let Some(p) = plot {
        protect(file, p)?;
        draw(file, &bins, ch, p)?;
        bins["plot"] = json!(p);
    }
    if !hz.is_empty() {
        let step = bins["bin_hz"].as_f64().context("missing bin width")?;
        let count = bins["hz"].as_array().context("no spectral data")?.len();
        let point = |row: &Value, i: usize| {
            let mut p = json!({});
            for &key in [
                "hz",
                "dbfs",
                "hold_dbfs",
                "magnitude_db",
                "phase_deg",
                "group_delay_samples",
            ]
            .iter()
            .chain(lab::STEREO_FIELDS)
            {
                if let Some(Value::Array(values)) = row.get(key) {
                    p[key] = values[i].clone();
                }
            }
            p
        };
        let mut points = hz
            .iter()
            .map(|&freq| {
                let i = ((freq / step).round() as usize).min(count - 1);
                let mut p = point(&bins, i);
                p["requested_hz"] = json!(freq);
                p["bin"] = json!(i);
                if let Some(reference) = bins.get("reference") {
                    p["reference"] = point(reference, i);
                    let a = p["dbfs"].as_f64();
                    let b = p["reference"]["dbfs"].as_f64();
                    p["delta_db"] = json!(lab::supported_delta(b, a));
                }
                p
            })
            .collect::<Vec<_>>();
        if points.len() == 1 {
            // Keep the one-bin scalar contract used in plug-in tests.
            let p = points.pop().unwrap();
            for (key, value) in p.as_object().unwrap() {
                if key == "reference" {
                    bins["reference"]
                        .as_object_mut()
                        .unwrap()
                        .extend(value.as_object().unwrap().clone());
                } else {
                    bins[key] = value.clone();
                }
            }
        } else {
            bins["points"] = Value::Array(points);
        }
    }
    Ok(bins)
}

fn checked(c: &compiler::Compiled) -> Value {
    let mut v = json!({"name":c.name,"latency_samples":c.latency_samples,"timing":c.timing,"oversample":c.oversample,"fft_size":c.fft_size,"params":c.params.len(),"observations":c.observations,"symbols":c.symbols.as_array().unwrap().len()});
    if !c.offline_quality.is_empty() {
        v["offline_quality"] = json!(c.offline_quality);
    }
    if !c.spectral_stages.is_empty() {
        v["spectral_stages"] = json!(c.spectral_stages);
    }
    if c.midi_output {
        v["midi_output"] = json!(true);
    }
    if c.midi {
        v["midi"] = json!(true);
    }
    if c.sidechain {
        v["sidechain"] = json!(true);
    }
    if let Some(id) = &c.oversample_param {
        v["oversample_param"] = json!(id);
    }
    if let Some(factor) = c.oversample_offline {
        v["oversample_offline"] = json!(factor);
    }
    v
}

fn execute(action: &Action, display: &protocol::Display) -> Result<Value> {
    use Action::*;
    let mut v = match action {
        Explain(args) => {
            display.protect_input(&args.file)?;
            query::explain(args)?
        }
        Probe(args) => experiments::probe(args)?,
        Sweep(args) => {
            if let Some(bank) = &args.presets {
                display.protect_input(bank)?;
            }
            experiments::sweep(args)?
        }
        Examples { action } => examples::run(action.as_ref())?,
        Try(t) => {
            display.protect_input(&t.file)?;
            if let Some(p) = &t.input {
                display.protect_input(p)?;
            }
            examples::trial(t)?
        }
        Init {
            dir,
            example,
            name,
            code,
            vendor,
            kind,
            ci,
        } => project::init(
            dir,
            name.as_deref(),
            code.as_deref(),
            vendor.as_deref(),
            *kind,
            *ci,
            example.as_deref(),
        )?,
        New {
            file,
            code,
            transport,
            library,
        } => project::new_file(file, code.as_deref(), *transport, *library)?,
        Guide { topic, section } => find::guide(topic.as_deref(), section.as_deref())?,
        Commands { category } => catalog::commands(category.as_deref(), display.needs("commands"))?,
        Search { words } => catalog::search(words)?,
        Describe { errors: true, .. } => catalog::errors(),
        Describe { command, .. } => catalog::describe(
            &command.join(" "),
            display.needs("parameters") || display.needs("result_fields") || display.needs("help"),
        )?,
        Lang {
            action: Some(action),
        } => {
            if let lang::Command::Complete { file, entry, .. } = action {
                display.protect_input(file)?;
                if let Some(path) = entry {
                    display.protect_input(path)?;
                }
            }
            lang::run(action, display.needs("items"))?
        }
        Lang { action: None } => find::guide(Some("language"), Some("DSP in one page"))?,
        Find { words } => find::run(words)?,
        Update { check } => update::run(*check)?,
        SelfInstall { prefix } => install::install(prefix.as_deref())?,
        Setup => {
            if cfg!(target_os = "macos") {
                toolchain::Tools::setup()?;
            } else {
                product::command_output(std::process::Command::new("cmake").arg("--version"))?;
                toolchain::juce()?;
            }
            json!({"message":"Native build dependencies ready. Run mud build FILE."})
        }
        Check { file, others } if others.is_empty() => {
            project::vendor(file)?;
            let program = compiler::compile(file)?;
            project::presets(&program)?;
            project::factory(&program)?;
            project::sample_bank(&program)?;
            checked(&program)
        }
        Check { file, others } => {
            let paths = std::iter::once(file).chain(others);
            for path in paths.clone() {
                project::vendor(path)?;
                display.protect_input(path)?;
            }
            compiler::check_collection(paths.map(PathBuf::as_path))?;
            json!({"plugins":1 + others.len()})
        }
        Inspect {
            file,
            symbol,
            rate,
            block,
            set,
            offline,
        } => {
            let c = compiler::compile(file)?;
            match symbol {
                Some(name) => query::definition(&c, name)?,
                None => query::inspect(&c, &project::vendor(file)?, *rate, *block, set, *offline)?,
            }
        }
        Symbols { file, query } => {
            let mut c = compiler::compile(file)?;
            if let Some(needle) = query {
                c.symbols
                    .as_array_mut()
                    .unwrap()
                    .retain(|s| s["name"].as_str().is_some_and(|n| n.contains(needle)));
            }
            json!({"symbols":c.symbols})
        }
        Graph { file } => query::graph(&compiler::compile(file)?),
        Affected { file, symbol } | References { file, symbol } => query::affected(
            &compiler::compile(file)?,
            symbol,
            matches!(action, References { .. }),
        )?,
        Edit {
            file,
            symbol,
            expr,
            apply,
            expect,
        } => query::edit(file, symbol, expr, *apply, expect.as_deref())?,
        Emit { file, out } => {
            let c = compiler::compile(file)?;
            product::emit(&c, out, &project::vendor(file)?)?;
            json!({"name":c.name,"dir":out,"files":["kernel.hpp","metadata.json","plugin.hpp","editor.html"]})
        }
        Portable { file, out } => {
            portable::export(&compiler::compile(file)?, out, &project::vendor(file)?)?
        }
        Ci {
            action: CiAction::Build { file, out },
        } => {
            let c = compiler::compile(file)?;
            portable::check(&c)?;
            desktop::dispatch(file, out, &c.name)?
        }
        Package(options) => installer::run(options, display)?,
        Build {
            file,
            out,
            universal,
            formats,
            target,
            all,
        } => {
            let c = compiler::compile(file)?;
            let vendor = project::vendor(file)?;
            desktop::local(&c, out, &vendor, *universal, *target, *all, *formats)?
        }
        Rehearse {
            file,
            options,
            build,
            movie,
        } => {
            for path in options.script.iter().chain(options.input.iter()) {
                display.protect_input(path)?;
            }
            let c = compiler::compile(file)?;
            let vendor = project::vendor(file)?;
            if let Some(path) = movie {
                ensure!(
                    options.duration > 0.0
                        && !path.exists()
                        && path.extension().is_some_and(|x| x == "mov"),
                    "--movie requires a new .mov file and positive --duration"
                );
            }
            if *build {
                product::build(
                    &c,
                    &options.out,
                    &vendor,
                    false,
                    desktop::Formats::default(),
                )?;
            }
            let mut report = rehearsal::run(&c, options, &vendor)?;
            if let Some(path) = movie {
                movie::encode(&options.capture, path)?;
                report["movie"] = json!(path);
            }
            report
        }
        Validate { file, options } => {
            product::validate(&compiler::compile(file)?, options, &project::vendor(file)?)?
        }

        Ui { file, out } => {
            let c = compiler::compile(file)?;
            let text = if out.to_string_lossy().ends_with(".d.ts") {
                protect(file, out)?;
                if let Some(view) = &c.view {
                    protect(view, out)?;
                }
                product::editor_types(&c)
            } else {
                protect_editor(&c, out)?;
                product::editor(&c)?
            };
            audio::write_file(out, text)?;
            json!({"name":c.name,"output":out})
        }
        Web {
            file,
            out,
            input,
            bpm,
            transport,
        } => {
            let c = compiler::compile(file)?;
            protect_editor(&c, out)?;
            for p in input.iter().chain(transport) {
                protect(p, out)?;
                display.protect_input(p)?;
            }
            product::web(
                &c,
                &project::vendor(file)?,
                out,
                input,
                *bpm,
                transport.as_deref(),
            )?
        }
        Snapshot {
            file,
            capture,
            set,
            script,
            replay,
        } => product::snapshot(file, capture, set, script.as_deref(), replay)?,
        Generate {
            signal,
            out,
            source,
        } => {
            let audio = source.generate(signal)?;
            audio.write(out)?;
            let mut v = audio.summary();
            v["output"] = json!(out);
            v["signal"] = json!(signal);
            v
        }
        Render(r) => render(r, false, display)?,
        Audition(r) => render(r, true, display)?,
        Focus(r) => listening::focus(r)?,
        Decay {
            file,
            window,
            plot,
            period_ms,
            rt60,
            start_ms,
        } => {
            let a = Audio::selected(file, *window)?;
            let mut v = decay::measure(&a)?;
            if *rt60 {
                v["rt60"] = lab::room_decay(&a.left, &a.right, a.rate)?;
            }
            if let Some(duration) = period_ms {
                decay::periods(&a, *duration, *start_ms, &mut v)?;
            }
            if let Some(p) = plot {
                protect(file, p)?;
                plots::decay(file, &v, &a, p)?;
                v["plot"] = json!(p);
            }
            v
        }
        Analyze {
            file,
            at,
            plot,
            window,
        } => {
            let a = Audio::selected(file, *window)?;
            let mut v = display
                .analysis(!at.is_empty(), plot.is_some())
                .measure(&a.left, &a.right, a.rate)?;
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
                plots::waveform(file, &v, &a, p)?;
                v["plot"] = json!(p);
            }
            v
        }
        Spectrum {
            file,
            window,
            against,
            fft,
            hz,
            channel: ch,
            plot,
        } => {
            let compact = plot.is_none()
                && hz.is_empty()
                && !["hz", "hold_dbfs", "dbfs", "reference"]
                    .iter()
                    .chain(lab::STEREO_FIELDS)
                    .any(|key| display.needs(key));
            let measure = |a: &Audio| match ch.as_str() {
                "left" | "right" if compact => lab::spectrum_summary(channel(a, ch)?, a.rate, *fft),
                "stereo" if compact => {
                    lab::stereo_spectrum_summary(&a.left, &a.right, a.rate, *fft)
                }
                "stereo" => lab::stereo_spectrum(&a.left, &a.right, a.rate, *fft),
                "left" | "right" => lab::spectrum(channel(a, ch)?, a.rate, *fft),
                _ => bail!("spectrum channel must be left, right or stereo"),
            };
            let a = Audio::selected(file, *window)?;
            let mut v = measure(&a)?;
            if let Some(path) = against {
                let b = Audio::selected(path, *window)?;
                ensure!(b.rate == a.rate, "reference must have the same sample rate");
                let mut reference = measure(&b)?;
                reference["source"] = json!(path);
                if let Some(dest) = plot {
                    protect(path, dest)?;
                }
                v["reference"] = reference;
            }
            with_plot(v, hz, file, ch, plot.as_deref(), plots::spectrum)?
        }
        Spectrogram {
            file,
            window,
            fft,
            hop,
            page,
            at,
            hz,
            channel: ch,
            plot,
        } => {
            let adaptive = fft.is_none() && hop.is_none();
            let fft = fft.unwrap_or(1024);
            let rows = display.time_rows(page.is_some());
            let detail = match (plot, page, rows.as_deref()) {
                (Some(_), _, _) if !adaptive || page.is_some() || display.needs("dbfs") => {
                    lab::TimeDetail::Full
                }
                (Some(_), _, _) => lab::TimeDetail::Summary,
                (_, Some(p), _) => lab::TimeDetail::Page(
                    *p,
                    if rows.is_some() {
                        lab::PageScope::Local
                    } else if display.needs("summary") {
                        lab::PageScope::Summary
                    } else {
                        lab::PageScope::GapPeaks
                    },
                ),
                (_, _, Some(indices)) => lab::TimeDetail::Rows(indices),
                _ if display.needs("dbfs") => lab::TimeDetail::Full,
                _ if !at.is_empty() && !display.needs("summary") => lab::TimeDetail::Points,
                _ => lab::TimeDetail::Summary,
            };
            let query = lab::TimeQuery {
                hop: *hop,
                at,
                hz,
                detail,
            };
            if let Some(path) = plot {
                protect(file, path)?;
                let decoded = Audio::selected(file, *window)?;
                let (signal, right) = if ch == "stereo" {
                    (&decoded.left[..], Some(&decoded.right[..]))
                } else {
                    (channel(&decoded, ch)?, None)
                };
                let mut result = lab::time_map(signal, right, decoded.rate, fft, query)?;
                let crop = page.map(|p| p.from_dense(&result)).transpose()?;
                let mut edge = plots::spectrogram(&result, path, signal, right, adaptive)?;
                if edge.is_object() && right.is_none() {
                    edge["channel"] = json!(ch);
                }
                result["edge"] = edge;
                result["channel"] = json!(ch);
                result["plot"] = json!(path);
                if let Some((selection, dbfs)) = crop {
                    result["selection"] = selection;
                    result["dbfs"] = dbfs;
                }
                result
            } else {
                let mut reader = audio::Windows::open(file, ch, *window)?;
                let rate = reader.rate();
                let mut v = lab::time_map_from(&mut reader, rate, fft, query)?;
                v["channel"] = json!(ch);
                v
            }
        }
        Harmonics {
            file,
            window,
            freq,
            channel: ch,
            plot,
        } => {
            let a = Audio::selected(file, *window)?;
            let signal = channel(&a, ch)?;
            let v = lab::harmonics(signal, a.rate, *freq)?;
            with_plot(v, &[], file, ch, plot.as_deref(), |file, v, ch, path| {
                plots::harmonics(file, v, ch, path, signal)
            })?
        }
        Response {
            file,
            bpm,
            fft,
            hz,
            rate,
            set,
            amp,
            channel: ch,
            plot,
        } => {
            audio::check_fft(*fft)?;
            audio::check_rate(*rate)?;
            ensure!(*amp > 0., "impulse must have positive amplitude");
            let mut a = Audio::generate("impulse", *fft as f64 / *rate as f64, *rate, 0., *amp, 0)?;
            let c = compiler::compile(file)?;
            let engine = Engine::load(&c)?;
            let mut kernel = engine.prepare(*rate)?;
            kernel.render(
                &mut a,
                audio::Pass {
                    params: audio::settings(&c, set)?,
                    bpm: *bpm,
                    ..Default::default()
                },
            )?;
            ensure!(kernel.faults() == 0, "non-finite response");
            a.scale(1. / *amp)?;
            let mut bins = lab::response(channel(&a, ch)?, *rate, *fft)?;
            bins["amplitude"] = json!(amp);
            bins["bpm"] = json!(bpm);
            bins["latency_samples"] = json!(kernel.latency_samples());
            if kernel.latency_samples() > 0 {
                bins["summary"]["warnings"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!(if *fft <= kernel.latency_samples() {
                        "latency_outside_capture"
                    } else if c.fft_size > 0 {
                        "spectral_processor"
                    } else {
                        "oversampling_filter_latency"
                    }));
            }
            bins["note"] = json!(
                "Dual-mono impulse, finite window. Only LTI effects have a fixed transfer function."
            );
            with_plot(bins, hz, file, ch, plot.as_deref(), plots::response)?
        }
        Compare {
            a,
            b,
            hz,
            bands,
            fft,
            window,
            matched,
            difference,
            plot,
        } => {
            let x = Audio::read(a)?;
            let mut y = Audio::read(b)?;
            for p in [matched, difference].into_iter().flatten() {
                protect(a, p)?;
                protect(b, p)?;
            }
            if let Some(p) = matched {
                ensure!(
                    Some(p) != difference.as_ref(),
                    "use distinct --match and --difference outputs"
                );
            }
            if let Some(p) = plot {
                protect(a, p)?;
                protect(b, p)?;
                ensure!(
                    Some(p) != matched.as_ref() && Some(p) != difference.as_ref(),
                    "use distinct plot and audio paths"
                );
            }
            let local = (!window.is_empty() || !bands.is_empty())
                && matched.is_none()
                && hz.is_empty()
                && plot.is_none()
                && display.can_limit_to(&["windows", "bands", "sample_rate", "frames"]);
            let mut v = listening::comparison(
                &x,
                &y,
                listening::Comparison {
                    hz,
                    bands,
                    fft: *fft,
                    plot: plot.as_deref(),
                    dense: display.needs("detail"),
                    windows: window,
                    local,
                },
            )?;
            if matched.is_some() {
                ensure!(v["match_gain"].as_f64().is_some(), "cannot match silence");
            }
            if let Some(p) = plot {
                v["plot"] = json!(p);
            }
            if let Some(p) = difference {
                let mut d = y.clone();
                for (dst, orig) in d
                    .left
                    .iter_mut()
                    .chain(&mut d.right)
                    .zip(x.left.iter().chain(&x.right))
                {
                    *dst -= *orig;
                }
                d.write(p)?;
                v["difference"] = json!(p);
            }
            if let Some(p) = matched {
                y.scale(v["match_gain"].as_f64().context("cannot match silence")? as f32)?;
                y.write(p)?;
                v["matched"] = json!(p);
            }
            v
        }
        Listen(request) => request.write()?,
        Test {
            file,
            suite,
            case,
            replay,
            out,
        } => {
            if let Some(target) = out {
                protect(file, target)?;
                if let Some(p) = suite {
                    protect(p, target)?
                }
            }
            verify::test(
                file,
                suite.as_deref(),
                case.as_deref(),
                *replay,
                out.as_deref(),
                display,
            )?
        }
        Bench {
            file,
            bpm,
            rate,
            block,
            iterations,
            set,
            automate,
            matrix,
            realtime,
            unpaced,
        } => {
            display.protect_input(file)?;
            let test = verify::Benchmark {
                iterations: *iterations,
                sets: set,
                automate: *automate,
                bpm: *bpm,
                realtime: *realtime && !*unpaced,
            };
            if *matrix {
                test.matrix(file)?
            } else {
                test.bench(file, *rate, *block)?
            }
        }
        Doctor => {
            let tools = sdk::toolchain()?;
            let formats = match std::env::consts::OS {
                "macos" => vec!["AUv2", "VST3", "standalone", "WebAudio"],
                "linux" => vec!["VST3", "standalone", "WebAudio"],
                _ => vec!["VST3", "standalone"],
            };
            json!({"version":env!("CARGO_PKG_VERSION"),"build":env!("MUD_BUILD_VERSION"),"revision":env!("MUD_REVISION"),"arch":std::env::consts::ARCH,
                "optional_formats":if cfg!(any(windows,target_os="macos")) {vec!["CLAP","AAX"]} else {vec!["CLAP"]},
                "native":native::ready(),
                "sdk":tools, "cache":native::cache_dir()?,
                "plugin_deps":toolchain::ready(&tools),
                "lsp":true,"editor":"native MUDX, optional HTML (WebKit on macOS)","audio":"mono or stereo WAV, 8–192 kHz","formats":formats})
        }
        Serve | Lsp => bail!("a protocol cannot start another server"),
    };
    if let Analyze {
        window: Some(w), ..
    }
    | Spectrum {
        window: Some(w), ..
    }
    | Spectrogram {
        window: Some(w), ..
    }
    | Decay {
        window: Some(w), ..
    }
    | Harmonics {
        window: Some(w), ..
    } = action
    {
        v["region"] = json!({"start_s":w.start,"end_s":w.end});
    }
    v["ok"] = json!(true);
    Ok(v)
}

fn entry() -> Result<()> {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "__compile")
    {
        return package::launch();
    }
    let cli = match Cli::try_parse() {
        Ok(c) => c,
        Err(err) if err.use_stderr() => return Err(anyhow::anyhow!("{err}")),
        Err(e) => {
            e.print()?;
            return Ok(());
        }
    };
    cli.display.validate()?;
    match cli.action {
        Action::Serve => protocol::serve(),
        Action::Lsp => lsp::run(),
        _ => {
            let value = execute(&cli.action, &cli.display)?;
            use std::io::Write;
            let mut out = std::io::BufWriter::new(std::io::stdout().lock());
            cli.display.print(&cli.action, value, &mut out)?;
            out.flush()?;
            Ok(())
        }
    }
}

fn main() -> ExitCode {
    match entry() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e)
            if e.downcast_ref::<std::io::Error>()
                .is_some_and(|io| io.kind() == std::io::ErrorKind::BrokenPipe) =>
        {
            ExitCode::SUCCESS
        }
        Err(e) => {
            if std::env::args_os()
                .take_while(|s| s != "--")
                .any(|a| a == "--json")
            {
                eprintln!("{}", json!({"ok":false,"error":protocol::diagnostic(&e)}));
            } else if let Some(d) = e.downcast_ref::<compiler::Diagnostic>() {
                let file = Path::new(&d.file);
                let cwd = std::env::current_dir().unwrap_or_default();
                eprintln!(
                    "{}:{}:{} [{}] {}",
                    file.strip_prefix(cwd).unwrap_or(file).display(),
                    d.line,
                    d.column,
                    d.code,
                    d.message
                );
                if let Some(hint) = d.hint() {
                    eprintln!("Help  {hint}");
                }
            } else {
                eprintln!(
                    "{}",
                    text::fit(format!("{e:#}").trim_end().to_string(), 1024).trim_end()
                );
            }
            ExitCode::FAILURE
        }
    }
}
