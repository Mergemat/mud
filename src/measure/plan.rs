//! Native offline execution. Only read CLI-supplied WAVs. Reports are data,
//! never commands or paths, and no plan operation enters a plugin callback.
mod check;
mod fit;
mod math;
mod signal;

use super::*;
use anyhow::bail;
use compiler::measurement::{self, Action, Step, Term};
use std::{
    collections::{BTreeMap, HashMap},
    f64::consts::{PI, TAU},
    io::Read,
    path::Path,
    rc::Rc,
};

const LIMIT: usize = 4_194_304;

// Computed times such as i*5ms + 20ms can fall a few ulps below an
// exact half sample. Restore those ties before applying the WAV reader's
// rounding rule. Leave explicit CLI time arguments at their original precision.
fn endpoint(seconds: f64, rate: u32) -> f64 {
    let hz = f64::from(rate);
    let midpoint = ((seconds * hz).floor() + 0.5) / hz;
    if (seconds - midpoint).abs() <= 4. * f64::EPSILON * seconds {
        midpoint
    } else {
        seconds
    }
}

fn interval(start: f64, end: f64, rate: u32) -> audio::Window {
    audio::Window {
        start: endpoint(start, rate),
        end: endpoint(end, rate),
    }
}

fn window_count(frames: usize, rate: u32, length: f64, hop: f64) -> Result<usize> {
    let sample = 1. / f64::from(rate);
    ensure!(
        length >= sample && hop >= sample,
        "window length and hop must each span at least one sample"
    );
    ensure!(
        length <= audio::MAX_FRAMES as f64 * sample,
        "window exceeds the buffered clip limit"
    );
    // Find the first end time outside the input. Rounding the hop to a
    // frame count up front would accumulate error on fractional-sample grids.
    let (mut lo, mut hi) = (0, frames);
    while lo < hi {
        let i = lo + (hi - lo) / 2;
        let end = endpoint(i as f64 * hop + length, rate);
        if audio::nearest_frame(end, rate) <= frames {
            lo = i + 1;
        } else {
            hi = i;
        }
    }
    Ok(lo)
}

#[derive(Clone)]
enum Data {
    Scalar(f64),
    Series(Rc<Vec<f64>>),
    Audio(Rc<Audio>),
    Record(Rc<HashMap<&'static str, Data>>),
    Json(Rc<Value>),
}

impl Data {
    fn fields<const N: usize>(fields: [(&'static str, Self); N]) -> Result<Self> {
        Ok(Self::Record(Rc::new(fields.into())))
    }
    fn scalar(x: f64) -> Result<Self> {
        ensure!(
            x.is_finite(),
            "non-finite result, check for silence, zero divisors or invalid domains"
        );
        Ok(Self::Scalar(x))
    }
    fn series(v: Vec<f64>) -> Result<Self> {
        ensure!(
            (1..=LIMIT).contains(&v.len()),
            "expected a series of 1..{LIMIT} elements"
        );
        ensure!(
            v.iter().all(|x| x.is_finite()),
            "non-finite result in series"
        );
        Ok(Self::Series(Rc::new(v)))
    }
    fn number(&self) -> Result<f64> {
        if let Self::Scalar(x) = self {
            Ok(*x)
        } else {
            bail!("expected a number")
        }
    }
    fn index(&self) -> Result<usize> {
        let n = self.number()?;
        ensure!(
            n >= 0. && n.fract() == 0. && n <= u32::MAX as f64,
            "expected a non-negative whole number, got {n}"
        );
        Ok(n as usize)
    }
    fn numbers(&self) -> Result<&[f64]> {
        match self {
            Self::Scalar(x) => Ok(std::slice::from_ref(x)),
            Self::Series(v) => Ok(v),
            _ => bail!("expected numeric data"),
        }
    }
    fn audio(&self) -> Result<&Audio> {
        if let Self::Audio(a) = self {
            Ok(a)
        } else {
            bail!("expected audio")
        }
    }
    fn field(&self, k: &str) -> Result<Self> {
        match self {
            Self::Record(fields) => fields.get(k).cloned().context("unknown field"),
            Self::Json(v) => {
                let value = match k {
                    "step" => &v["max_step"]["delta"],
                    "third" => &v["max_third_difference"]["delta"],
                    _ => &v[k],
                };
                Self::scalar(
                    value
                        .as_f64()
                        .with_context(|| format!("'{k}' is undefined for this signal"))?,
                )
            }
            _ => bail!("expected a record"),
        }
    }
    fn size(&self) -> usize {
        match self {
            Self::Series(x) => x.len(),
            Self::Audio(a) => a.frames(),
            Self::Record(r) => r.values().map(Self::size).sum(),
            _ => 1,
        }
    }
}

fn data_audio(left: Vec<f32>, right: Vec<f32>, rate: u32) -> Result<Data> {
    audio::check_rate(rate)?;
    ensure!(
        left.len() == right.len() && left.iter().chain(&right).all(|x| x.is_finite()),
        "invalid audio or unequal channel lengths"
    );
    Ok(Data::Audio(Rc::new(Audio { left, right, rate })))
}

struct Run<'a> {
    inputs: Vec<audio::Input>,
    fft: signal::Workspace,
    processor: Option<(Engine, Vec<f32>, usize)>,
    channel: &'a str,
    vars: HashMap<String, Data>,
    results: BTreeMap<String, Vec<f64>>,
    observations: usize,
    renders: usize,
    remaining: usize,
    retained: usize,
}

impl Run<'_> {
    fn charge(&mut self, units: usize) -> Result<()> {
        self.remaining = self
            .remaining
            .checked_sub(units)
            .context("measurement work limit exceeded, split the batch")?;
        Ok(())
    }
    fn steps(&mut self, steps: &[Step]) -> Result<()> {
        let base = self.retained;
        for step in steps {
            self.charge(1)?;
            self.step(step)
                .with_context(|| format!("line {} ({})", step.line, step.name))?;
        }
        for step in steps {
            if matches!(step.action, Action::Let(_)) {
                self.vars.remove(&step.name);
            }
        }
        self.retained = base;
        Ok(())
    }
    fn step(&mut self, step: &Step) -> Result<()> {
        let name = &step.name;
        match &step.action {
            Action::Let(x) => {
                let v = self.eval(x)?;
                self.retained += v.size();
                ensure!(
                    self.retained <= 40_000_000,
                    "reduce the size of live audio buffers"
                );
                self.vars.insert(name.clone(), v);
            }
            Action::Report(x) => {
                let v = self.eval(x)?;
                let series = v.numbers()?;
                self.observations += series.len();
                ensure!(
                    self.observations <= LIMIT,
                    "reduce the number of observations, limit {LIMIT}"
                );
                self.results
                    .entry(name.clone())
                    .or_default()
                    .extend_from_slice(series);
            }
            Action::For(first, last, body) => {
                let start = self.eval(first)?.index()?;
                let end = self.eval(last)?.index()?;
                ensure!(
                    start < end && end - start <= 1_000_000,
                    "expected 1..1000000 iterations, got {start}..{end}"
                );
                for i in start..end {
                    self.charge(1)?;
                    self.vars.insert(name.clone(), Data::Scalar(i as f64));
                    self.steps(body).with_context(|| format!("{name}={i}"))?;
                }
                self.vars.remove(name);
            }
        }
        Ok(())
    }
    fn eval(&mut self, x: &Term) -> Result<Data> {
        self.charge(1)?;
        match x {
            Term::Time(v) | Term::Number(v) => Data::scalar(*v),
            Term::Name(n) => {
                if let Some((var, key)) = n.split_once('.') {
                    self.vars[var].field(key)
                } else {
                    Ok(self.vars[n].clone())
                }
            }
            Term::Call(n, args) if n == "fit" => {
                let a = self.eval(&args[0])?;
                let lo = self.eval(&args[1])?;
                let hi = self.eval(&args[2])?;
                let result = fit::solve(a.numbers()?, lo.numbers()?, hi.numbers()?, |p| {
                    self.vars.insert("coeff".into(), Data::series(p)?);
                    self.eval(&args[3])
                });
                self.vars.remove("coeff");
                result
            }
            Term::Call(n, args) => {
                let mut values = vec![];
                let mut live = 0;
                for arg in args {
                    let v = self.eval(arg)?;
                    live += v.size();
                    ensure!(live <= 64_000_000, "too many data elements in one call");
                    values.push(v);
                }
                self.charge(live)?;
                // A small input may request a large allocation or a padded FFT.
                match n.as_str() {
                    "range" => self.charge(values[0].index()?)?,
                    "spectrum" if values.len() == 2 => self.charge(values[1].index()?)?,
                    _ => {}
                }
                self.call(n, &values).with_context(|| n.clone())
            }
        }
    }
    fn call(&mut self, n: &str, a: &[Data]) -> Result<Data> {
        let num = |i: usize| a[i].number();
        let idx = |i: usize| a[i].index();
        let opt = |i: usize, d| a.get(i).map_or(Ok(d), Data::number);
        match n {
            "read" | "windows" => {
                let i = idx(0)?;
                let input = self
                    .inputs
                    .get_mut(i)
                    .with_context(|| format!("missing input {i}, pass --input FILE.wav"))?;
                let rate = input.rate();
                if n == "windows" {
                    let length = num(1)?;
                    let count = window_count(input.frames(), rate, length, opt(2, length)?)?;
                    return Ok(Data::Scalar(count as f64));
                }
                let region = if a.len() == 3 {
                    Some(interval(num(1)?, num(2)?, rate))
                } else {
                    None
                };
                let range = input.range(region)?;
                ensure!(
                    range.len() <= audio::MAX_FRAMES,
                    "use windows() and read(index,start,end) for long WAVs"
                );
                let mut audio = Audio {
                    left: vec![],
                    right: vec![],
                    rate,
                };
                input.read(range, &mut audio)?;
                self.charge(audio.frames())?;
                return Ok(Data::Audio(Rc::new(audio)));
            }
            "sines" => {
                let (freq, amp, phase) = (a[0].numbers()?, a[1].numbers()?, a[2].numbers()?);
                let rate = idx(4)? as u32;
                let len = audio::num_frames(num(3)?, rate)?;
                ensure!(
                    len <= LIMIT && freq.len() == amp.len() && freq.len() == phase.len(),
                    "sines requires matching frequency, amplitude and phase lists and at most {LIMIT} frames"
                );
                self.charge(len.saturating_mul(freq.len()))?;
                let mut output = vec![0.; len];
                for ((&hz, &level), &angle) in freq.iter().zip(amp).zip(phase) {
                    ensure!(
                        hz > 0. && hz < rate as f64 / 2.,
                        "sine frequency must be above DC and below Nyquist"
                    );
                    let step = TAU * hz / rate as f64;
                    for (i, sample) in output.iter_mut().enumerate() {
                        *sample += level * (angle + step * i as f64).sin();
                    }
                }
                return Data::series(output);
            }
            "signal" => {
                let convert = |x: &Data| -> Result<Vec<f32>> {
                    Ok(x.numbers()?.iter().map(|v| *v as f32).collect())
                };
                return data_audio(
                    convert(&a[0])?,
                    convert(&a[a.len() - 2])?,
                    idx(a.len() - 1)? as u32,
                );
            }
            "sine" | "noise" | "impulse" | "silence" | "sweep" => {
                let i = usize::from(n == "sine");
                let rate = a.get(i + 2).map_or(Ok(48000), Data::index)? as u32;
                self.charge(audio::num_frames(num(i)?, rate)?)?;
                return Ok(Data::Audio(Rc::new(Audio::generate(
                    n,
                    num(i)?,
                    rate,
                    if i == 1 { num(0)? } else { 440. },
                    opt(i + 1, 0.5)? as f32,
                    1,
                )?)));
            }
            _ => {}
        }
        let Data::Audio(x) = &a[0] else {
            return math::apply(n, a);
        };
        let samples = channel(x, self.channel)?;
        let fields = |v| Ok(Data::Json(Rc::new(v)));
        match n {
            "frames" => Data::scalar(x.frames() as f64),
            "rate" => Data::scalar(x.rate as f64),
            "render" => {
                let (engine, params, buses) = self
                    .processor
                    .as_ref()
                    .context("render needs --plugin FILE.mud")?;
                ensure!(
                    *buses == usize::from(a.len() == 3),
                    "processor expects {buses} sidechain buses"
                );
                let side = if let Some(key) = a.get(2) {
                    vec![key.audio()?.clone()]
                } else {
                    vec![]
                };
                let mut instance = engine.prepare(x.rate)?;
                let mut y = (**x).clone();
                instance.render_with_side(
                    &mut y,
                    audio::Pass {
                        block: a.get(1).map_or(Ok(128), Data::index)?,
                        params: params.clone(),
                        timing: audio::Timing::align(true),
                        ..Default::default()
                    },
                    side,
                )?;
                ensure!(instance.faults() == 0, "processor produced invalid samples");
                self.renders += 1;
                Ok(Data::Audio(Rc::new(y)))
            }
            "slice" => {
                let r = interval(num(1)?, num(2)?, x.rate).frames(x.rate)?;
                ensure!(r.end <= x.frames(), "slice exceeds audio duration");
                data_audio(x.left[r.clone()].to_vec(), x.right[r].to_vec(), x.rate)
            }
            "samples" | "left" | "right" => {
                let src = if n == "samples" {
                    samples
                } else {
                    channel(x, n)?
                };
                ensure!(
                    src.len() <= LIMIT,
                    "slice audio before extracting more than {LIMIT} samples"
                );
                Data::series(src.iter().map(|&x| f64::from(x)).collect())
            }
            "stats" => fields(lab::measure(samples, None, x.rate, None, None, &[])?),
            "periodic" => fields(
                lab::measure(
                    samples,
                    None,
                    x.rate,
                    Some(num(1)?),
                    a.get(2).map(Data::number).transpose()?,
                    &[],
                )?["periodic"]
                    .take(),
            ),
            "decay" => fields(crate::decay::measure(x)?),
            "room" => fields(lab::room_decay(&x.left, &x.right, x.rate)?["broadband"].take()),
            "spectrum" => self.fft.spectrum(
                samples,
                x.rate,
                a.get(1).map_or(Ok(x.frames()), Data::index)?,
            ),
            "partials" => self.fft.partials(
                samples,
                x.rate,
                num(1)?,
                idx(2)?,
                opt(3, (num(1)? / 3.).min(15.))?,
            ),
            "band" | "instantHz" => self.fft.filter(
                x,
                self.channel,
                n == "instantHz",
                num(1)?,
                num(2)?,
                opt(3, 0.)?,
            ),
            _ => bail!("unknown audio operation '{n}'"),
        }
    }
}

fn read(path: &Path) -> Result<String> {
    let mut src = String::new();
    std::fs::File::open(path)
        .with_context(|| format!("opening measurement {}", path.display()))?
        .take(1_048_577)
        .read_to_string(&mut src)?;
    Ok(src)
}
pub(crate) fn check_file(path: &Path) -> Result<Value> {
    check_source(path, &read(path)?)
}
pub(crate) fn check_source(path: &Path, src: &str) -> Result<Value> {
    let steps = measurement::parse(path, src)?;
    Ok(json!({"kind":"measurement","reports":check::validate(path,&steps)?,"ok":true}))
}

pub(super) fn run(opt: &Options, include_values: bool) -> Result<Value> {
    let steps = measurement::parse(&opt.file, &read(&opt.file)?)?;
    check::validate(&opt.file, &steps)?;
    let inputs = opt
        .input
        .iter()
        .map(|p| audio::Input::open(p))
        .collect::<Result<Vec<_>>>()?;
    let processor = if let Some(path) = &opt.plugin {
        let c = compiler::compile(path)?;
        Some((
            Engine::load(&c)?,
            audio::settings(&c, &opt.set)?,
            c.sidechains,
        ))
    } else {
        None
    };
    let mut run = Run {
        vars: [
            ("inputCount".into(), Data::Scalar(inputs.len() as f64)),
            ("pi".into(), Data::Scalar(PI)),
            ("tau".into(), Data::Scalar(TAU)),
        ]
        .into(),
        inputs,
        fft: signal::Workspace::default(),
        processor,
        channel: opt.channel.as_deref().unwrap_or("left"),
        results: BTreeMap::new(),
        observations: 0,
        renders: 0,
        remaining: 4_000_000_000,
        retained: 0,
    };
    run.steps(&steps)
        .with_context(|| opt.file.display().to_string())?;
    ensure!(
        opt.plugin.is_none() || run.renders != 0,
        "--plugin supplied but no render() ran"
    );
    let mut metrics = json!({});
    for (key, values) in &run.results {
        metrics[key] = math::describe(values)?;
    }
    let mut report =
        json!({"metrics":metrics,"renders":run.renders,"observations":run.observations});
    if include_values {
        report["values"] = json!(run.results);
    }
    Ok(report)
}
