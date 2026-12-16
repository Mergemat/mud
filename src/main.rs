//! Small-by-default CLI. Pass --full for array data or --save to retain it locally.
mod audio;
mod demo;
mod native;
mod product;
mod protocol;
mod query;
mod text;
mod verify;

use anyhow::{Context, Result, bail, ensure};
use audio::Audio;
use clap::{Args, Parser, Subcommand};
use native::Engine;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::ExitCode,
    time::Instant,
};
use wave::{compiler, lab};

#[derive(Parser)]
#[command(
    name = "wave",
    version,
    about = "Compile, audition and measure Wave effects. Start with: wave skill",
    override_help = "Wave 0.1   wave <command> [options]

Start     skill [syntax|dsp|audio|ui|agent]   new Name.wave   doctor
Source    check   inspect   symbols   graph   affected   references   edit
Audio     generate   render   listen   analyze   spectrum   spectrogram
          response   harmonics   compare   test   bench
Product   ui   snapshot   emit   web   build
Tools     serve   mcp   lsp

wave new Name.wave   →   wave render Name.wave --signal demo   →   wave build Name.wave
wave COMMAND --help   for options
--fields a,b   --save out/result.json   --budget 1024   --json   --full   -q"
)]
struct Cli {
    #[command(subcommand)]
    action: Action,
    #[command(flatten)]
    display: protocol::Display,
}

#[derive(Subcommand)]
enum Action {
    /// Create a typed effect from a filename
    New {
        file: PathBuf,
        #[arg(long)]
        code: Option<String>,
    },
    /// Short language and tool reference
    Skill { topic: Option<String> },
    /// Type and real-time checks
    Check { file: PathBuf },
    /// Model and signal metadata or one definition
    Inspect {
        file: PathBuf,
        symbol: Option<String>,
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
    /// Emit native source, model and editor document
    Emit {
        file: PathBuf,
        #[arg(long, default_value = "out/generated")]
        out: PathBuf,
    },
    /// Package VST3, Audio Unit and standalone app on macOS
    Build {
        file: PathBuf,
        #[arg(long, default_value = "dist")]
        out: PathBuf,
    },
    /// Emit a standalone editor preview
    Ui {
        file: PathBuf,
        #[arg(long, default_value = "out/editor.html")]
        out: PathBuf,
    },
    /// Bundle a playable WebAssembly audio preview
    Web {
        file: PathBuf,
        #[arg(long, default_value = "out/play.html")]
        out: PathBuf,
        #[arg(long)]
        input: Option<PathBuf>,
    },
    /// Run the editor in WebKit and capture a PNG
    Snapshot {
        file: PathBuf,
        #[arg(long, default_value = "out/editor.png")]
        out: PathBuf,
        #[arg(long, default_value_t = 900)]
        width: u32,
        #[arg(long, default_value_t = 560)]
        height: u32,
        #[arg(long)]
        set: Vec<String>,
        #[arg(long)]
        script: Option<PathBuf>,
    },
    /// Generate a stereo float WAV from a named source
    Generate {
        signal: String,
        #[arg(long)]
        out: PathBuf,
        #[command(flatten)]
        source: Source,
    },
    /// Run the native kernel with a source, tap or automation
    Render(Render),
    /// Loudness, true peak, spectrum summary and stereo statistics
    Analyze { file: PathBuf },
    /// Hann-window spectrum, with optional frequency lookup
    Spectrum {
        file: PathBuf,
        #[arg(long, default_value_t = 4096)]
        fft: usize,
        #[arg(long)]
        hz: Option<f64>,
        #[arg(long, default_value = "left")]
        channel: String,
    },
    /// Time versus frequency bins
    Spectrogram {
        file: PathBuf,
        #[arg(long, default_value_t = 1024)]
        fft: usize,
        #[arg(long, default_value_t = 256)]
        hop: usize,
        #[arg(long, default_value = "left")]
        channel: String,
    },
    /// Impulse-response magnitude, phase and group delay
    Response {
        file: PathBuf,
        #[arg(long, default_value_t = 8192)]
        fft: usize,
        #[arg(long)]
        hz: Option<f64>,
        #[arg(long, default_value_t = 48000)]
        rate: u32,
        #[arg(long)]
        set: Vec<String>,
        #[arg(long, default_value_t = 1.0)]
        amp: f32,
        #[arg(long, default_value = "left")]
        channel: String,
    },
    /// THD, THD+N and partials of a steady sinusoid
    Harmonics {
        file: PathBuf,
        #[arg(long, default_value_t = 1000.)]
        freq: f64,
        #[arg(long, default_value = "left")]
        channel: String,
    },
    /// Compare aligned audio and optionally write matched B or raw B minus A
    Compare {
        a: PathBuf,
        b: PathBuf,
        #[arg(long = "match")]
        matched: Option<PathBuf>,
        #[arg(long)]
        difference: Option<PathBuf>,
    },
    /// Extract a short WAV for listening
    Listen {
        file: PathBuf,
        #[arg(long, default_value_t = 0.)]
        offset: f64,
        #[arg(long, default_value_t = 4.)]
        seconds: f64,
        #[arg(long, default_value = "out/clip.wav")]
        out: PathBuf,
    },
    /// Verify reset, block boundaries, parameters and optional test suite
    Test {
        file: PathBuf,
        #[arg(long)]
        suite: Option<PathBuf>,
    },
    /// Measure callback distribution and compile time
    Bench {
        file: PathBuf,
        #[arg(long, default_value_t = 48000)]
        rate: u32,
        #[arg(long, default_value_t = 128)]
        block: usize,
        #[arg(long, default_value_t = 20000)]
        iterations: usize,
        #[arg(long)]
        set: Vec<String>,
        #[arg(long)]
        automate: bool,
    },
    /// JSON-RPC 2.0 on stdin and stdout
    Serve,
    /// Model Context Protocol server over stdio
    Mcp,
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
    /// Input WAV determines the rate when supplied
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
    fn generate(&self, signal: &str) -> Result<Audio> {
        Audio::generate(
            signal,
            self.seconds.unwrap_or(2.),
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
    #[arg(long, conflicts_with = "signal")]
    input: Option<PathBuf>,
    /// sine, impulse, demo, sweep, noise, pink, two-tone, square or silence
    #[arg(long)]
    signal: Option<String>,
    #[command(flatten)]
    source: Source,
    #[arg(long, default_value_t = 128)]
    block: usize,
    /// Repeat for each id=value, in physical units
    #[arg(long)]
    set: Vec<String>,
    /// Repeat for each seconds:id=value transition
    #[arg(long)]
    at: Vec<String>,
    /// Capture a declared observation in place of output
    #[arg(long)]
    tap: Option<String>,
    /// Append seconds of silence
    #[arg(long, default_value_t = 0.)]
    tail: f64,
    /// Start of input in seconds
    #[arg(long, default_value_t = 0., requires = "input")]
    offset: f64,
    #[arg(long, default_value = "out/render.wav")]
    out: PathBuf,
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
    if let Some(view) = &c.view {
        protect(view, out)?;
    }
    Ok(())
}

fn render(r: &Render) -> Result<Value> {
    audio::check_block(r.block)?;
    let c = compiler::compile(&r.file)?;
    let params = audio::settings(&c, &r.set)?;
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
    let mut audio = if let Some(path) = &r.input {
        protect(path, &r.out)?;
        let mut a = Audio::read(path)?;
        ensure!(
            r.source.rate.is_none_or(|sr| a.rate == sr),
            "--rate must match input sample rate"
        );
        ensure!(
            r.source.amp == 0.5 && r.source.freq == 1000. && r.source.seed == 1,
            "--amp, --seed and --freq apply to generated sources"
        );
        a.slice(r.offset, r.source.seconds)?;
        a
    } else {
        r.source.generate(r.signal.as_deref().unwrap_or("sine"))?
    };
    audio.tail(r.tail)?;
    let events = audio::events(&c, &r.at, &audio)?;
    protect(&r.file, &r.out)?;
    let engine = Engine::load(&c)?;
    let mut k = engine.prepare(audio.rate)?;
    let t = Instant::now();
    audio::run(&mut k, &mut audio, params, r.block, &events, tap)?;
    let ms = t.elapsed().as_secs_f64() * 1000.;
    let metrics = lab::analyze(&audio.left, &audio.right, audio.rate)?;
    audio.write(&r.out)?;
    Ok(
        json!({"name":c.name,"frames":audio.frames(),"rate":audio.rate,"output":r.out,"block":r.block,"tap":r.tap,
        "faults":k.faults(),"metrics":metrics,"process_ms":ms,"cache_hit":engine.cached,"native_load_ms":engine.load_ms,"kernel_hash":engine.hash}),
    )
}

fn channel<'a>(a: &'a Audio, ch: &str) -> Result<&'a [f32]> {
    match ch {
        "left" => Ok(&a.left),
        "right" => Ok(&a.right),
        _ => bail!("channel must be left or right"),
    }
}

fn lookup(mut bins: Value, hz: Option<f64>) -> Result<Value> {
    if let Some(freq) = hz {
        let step = bins["bin_hz"].as_f64().context("missing bin width")?;
        let count = bins["hz"].as_array().context("no spectral data")?.len();
        ensure!(
            freq.is_finite() && freq >= 0. && freq <= step * (count - 1) as f64,
            "frequency must be within the measured band"
        );
        let i = (freq / step).round() as usize;
        bins["requested_hz"] = json!(freq);
        bins["bin"] = json!(i);
        for val in bins.as_object_mut().unwrap().values_mut() {
            if val.as_array().is_some_and(|v| v.len() == count) {
                *val = val[i].take();
            }
        }
    }
    Ok(bins)
}

fn checked(c: &compiler::Compiled) -> Value {
    json!({"name":c.name,"params":c.params.len(),"observations":c.observations,"symbols":c.symbols.as_array().unwrap().len()})
}

fn execute(action: &Action) -> Result<Value> {
    use Action::*;
    let mut v = match action {
        New { file, code } => query::init(file, code.as_deref())?,
        Skill { topic } => query::skill(topic.as_deref())?,
        Check { file } => checked(&compiler::compile(file)?),
        Inspect { file, symbol } => {
            let c = compiler::compile(file)?;
            match symbol {
                Some(name) => query::definition(&c, name)?,
                None => query::metadata(&c)?,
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
            product::emit(&c, out)?;
            json!({"name":c.name,"dir":out,"files":["kernel.hpp","metadata.json","plugin.hpp","editor.html"]})
        }
        Build { file, out } => product::build(&compiler::compile(file)?, out)?,
        Ui { file, out } => {
            let c = compiler::compile(file)?;
            protect_editor(&c, out)?;
            audio::write_file(out, product::editor(&c)?)?;
            json!({"name":c.name,"output":out})
        }
        Web { file, out, input } => {
            let c = compiler::compile(file)?;
            protect_editor(&c, out)?;
            if let Some(p) = input {
                protect(p, out)?;
            }
            product::web(&c, out, input.as_deref())?
        }
        Snapshot {
            file,
            out,
            width,
            height,
            set,
            script,
        } => product::snapshot(
            &compiler::compile(file)?,
            out,
            *width,
            *height,
            set,
            script.as_deref(),
        )?,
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
        Render(r) => render(r)?,
        Analyze { file } => {
            let a = Audio::read(file)?;
            lab::analyze(&a.left, &a.right, a.rate)?
        }
        Spectrum {
            file,
            fft,
            hz,
            channel: ch,
        } => {
            let a = Audio::read(file)?;
            lookup(lab::spectrum(channel(&a, ch)?, a.rate, *fft)?, *hz)?
        }
        Spectrogram {
            file,
            fft,
            hop,
            channel: ch,
        } => {
            let a = Audio::read(file)?;
            lab::spectrogram(channel(&a, ch)?, a.rate, *fft, *hop)?
        }
        Harmonics {
            file,
            freq,
            channel: ch,
        } => {
            let a = Audio::read(file)?;
            lab::harmonics(channel(&a, ch)?, a.rate, *freq)?
        }
        Response {
            file,
            fft,
            hz,
            rate,
            set,
            amp,
            channel: ch,
        } => {
            audio::check_fft(*fft)?;
            audio::check_rate(*rate)?;
            ensure!(*amp > 0., "impulse must have positive amplitude");
            let mut a = Audio::generate("impulse", *fft as f64 / *rate as f64, *rate, 0., *amp, 0)?;
            let c = compiler::compile(file)?;
            let engine = Engine::load(&c)?;
            let mut kernel = engine.prepare(*rate)?;
            audio::run(
                &mut kernel,
                &mut a,
                audio::settings(&c, set)?,
                128,
                &[],
                None,
            )?;
            ensure!(kernel.faults() == 0, "non-finite response");
            a.scale(1. / *amp)?;
            let mut bins = lookup(lab::response(channel(&a, ch)?, *rate, *fft)?, *hz)?;
            bins["amplitude"] = json!(amp);
            bins["note"] = json!(
                "Dual-mono impulse, finite window. Only LTI effects have a fixed transfer function."
            );
            bins
        }
        Compare {
            a,
            b,
            matched,
            difference,
        } => {
            let x = Audio::read(a)?;
            let mut y = Audio::read(b)?;
            ensure!(x.rate == y.rate, "sample rates differ");
            let mut v = lab::compare((&x.left, &x.right), (&y.left, &y.right), x.rate)?;
            for p in [matched, difference].into_iter().flatten() {
                protect(a, p)?;
                protect(b, p)?;
            }
            if let Some(p) = matched {
                ensure!(
                    Some(p) != difference.as_ref(),
                    "use distinct --match and --difference outputs"
                );
                ensure!(v["match_gain"].as_f64().is_some(), "cannot match silence");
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
        Listen {
            file,
            offset,
            seconds,
            out,
        } => {
            protect(file, out)?;
            let mut a = Audio::read(file)?;
            a.slice(*offset, Some(*seconds))?;
            a.write(out)?;
            let mut v = a.summary();
            v["output"] = json!(out);
            v
        }
        Test { file, suite } => verify::test(file, suite.as_deref())?,
        Bench {
            file,
            rate,
            block,
            iterations,
            set,
            automate,
        } => verify::bench(file, *rate, *block, *iterations, set, *automate)?,
        Doctor => {
            let root = product::root();
            let tools = root.join(".tools");
            json!({"version":env!("CARGO_PKG_VERSION"),"arch":std::env::consts::ARCH,"root":root,"cache":native::cache_dir()?,
                "native":std::process::Command::new("clang++").arg("--version").output().is_ok_and(|o|o.status.success()),
                "plugin_deps":tools.join("JUCE/CMakeLists.txt").is_file()&&tools.join("py/bin/cmake").exists()&&tools.join("py/bin/ninja").exists(),
                "mcp":root.join("agents/mcp.py").exists(),"lsp":root.join("editors/lsp.py").exists()})
        }
        Serve | Mcp | Lsp => bail!("a protocol cannot start another server"),
    };
    v["ok"] = json!(true);
    Ok(v)
}

fn entry() -> Result<()> {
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
        Action::Mcp | Action::Lsp => {
            let script = if matches!(cli.action, Action::Mcp) {
                "agents/mcp.py"
            } else {
                "editors/lsp.py"
            };
            let result = std::process::Command::new("python3")
                .arg(product::root().join(script))
                .env("WAVE_BIN", std::env::current_exe()?)
                .status()?;
            ensure!(result.success(), "{script} exited with {result}");
            Ok(())
        }
        _ => {
            let value = execute(&cli.action)?;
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
