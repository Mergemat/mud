//! Check every branch, including empty input loops, before opening audio or
//! compiling a plugin. Only numeric expressions may run in the fitting loop.
use super::{Action, Context, HashMap, Result, Step, Term, bail, ensure};
use std::collections::BTreeSet;

#[derive(Debug, Copy, Clone, PartialEq)]
enum Kind {
    Number,
    Time,
    Series,
    Audio,
    Stats,
    Periodic,
    Spectrum,
    Partials,
    Decay,
    Room,
    Fit,
}
use Kind::*;

impl Kind {
    fn field(self, name: &str) -> Result<Self> {
        Ok(match (self, name) {
            (
                Stats,
                "peak" | "peak_frame" | "min" | "max" | "mean" | "sum" | "rms" | "rms_dbfs"
                | "last" | "frames" | "sample_rate" | "step" | "third",
            )
            | (
                Periodic,
                "off_harmonic_db"
                | "off_harmonic_fraction"
                | "level_range_db"
                | "residual_db"
                | "residual_fraction"
                | "silent_cycles"
                | "cycles"
                | "guard_hz",
            )
            | (Spectrum, "bin_hz")
            | (
                Decay,
                "regular_spacing_ms" | "event_count" | "onset_s" | "last_active_s" | "peak_frame"
                | "total_energy",
            )
            | (Room, "t20_seconds" | "t30_seconds" | "t20_r_squared" | "t30_r_squared")
            | (Fit, "rms" | "iterations") => Number,
            (Spectrum, "hz" | "magnitude" | "phase" | "real" | "imag")
            | (Partials, "hz" | "db")
            | (Fit, "params") => Series,
            _ => bail!("unknown {self:?} field '{name}'"),
        })
    }
}

fn signature(name: &str, args: &[Kind], fitting: bool) -> Result<Kind> {
    let numeric = args.iter().all(|k| matches!(k, Number | Series));
    let arithmetic = if args.contains(&Series) {
        Series
    } else {
        Number
    };
    match (name, args) {
        (
            "+" | "-" | "!" | "sin" | "cos" | "abs" | "sqrt" | "floor" | "ceil" | "round" | "log2"
            | "log10" | "exp" | "db" | "amp" | "center",
            [_],
        ) if numeric => Ok(arithmetic),
        (
            "+" | "-" | "*" | "/" | "%" | "pow" | "atan2" | "hypot" | "==" | "!=" | ">" | "<"
            | ">=" | "<=" | "&&" | "||" | "min" | "max",
            [_, _],
        ) if numeric => Ok(arithmetic),
        ("select", [_, _, _]) if numeric => Ok(arithmetic),
        ("+" | "-", [Time, Time]) | ("*" | "/", [Time, Number]) | ("*", [Number, Time]) => Ok(Time),
        ("/", [Time, Time]) => Ok(Number),
        ("list", [Number, ..]) if args.iter().all(|&k| k == Number) => Ok(Series),
        ("range", [Number])
        | ("diff" | "cumsum", [Series])
        | ("mask", [Series, Series])
        | ("rollingMax", [Series, Number])
        | ("slice", [Series, Number, Number] | [Series, Number, Number, Number]) => Ok(Series),
        (
            "sum" | "mean" | "min" | "max" | "length" | "median" | "rms" | "sd" | "argmax",
            [Series],
        )
        | ("at" | "quantile", [Series, Number])
        | ("corr", [Series, Series]) => Ok(Number),
        _ if fitting => bail!("fit residuals allow only numeric operations, got {name}{args:?}"),
        ("fit", [Series, Series, Series, Series]) => Ok(Fit),
        ("sines", [Series, Series, Series, Time, Number]) => Ok(Series),
        ("windows", [Number, Time] | [Number, Time, Time]) => Ok(Number),
        ("read", [Number] | [Number, Time, Time])
        | ("slice", [Audio, Time, Time])
        | ("render", [Audio] | [Audio, Number] | [Audio, Number, Audio])
        | ("signal", [Series, Number] | [Series, Series, Number])
        | ("sine", [Number, Time] | [Number, Time, Number] | [Number, Time, Number, Number])
        | (
            "noise" | "impulse" | "silence" | "sweep",
            [Time] | [Time, Number] | [Time, Number, Number],
        )
        | ("band", [Audio, Number, Number] | [Audio, Number, Number, Number]) => Ok(Audio),
        ("samples" | "left" | "right", [Audio])
        | ("instantHz", [Audio, Number, Number] | [Audio, Number, Number, Number]) => Ok(Series),
        ("rate" | "frames", [Audio]) => Ok(Number),
        ("stats", [Audio]) => Ok(Stats),
        ("periodic", [Audio, Number] | [Audio, Number, Number]) => Ok(Periodic),
        ("spectrum", [Audio] | [Audio, Number]) => Ok(Spectrum),
        ("partials", [Audio, Number, Number] | [Audio, Number, Number, Number]) => Ok(Partials),
        ("decay", [Audio]) => Ok(Decay),
        ("room", [Audio]) => Ok(Room),
        _ => {
            use mud::language::{MEASUREMENTS, suggestion};
            if let Some(op) = MEASUREMENTS.get(name).filter(|op| op.callable()) {
                bail!(
                    "got {name}{args:?}. Expected {}. Try {}",
                    op.signature,
                    op.example
                );
            }
            if name.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
                let calls = MEASUREMENTS
                    .values()
                    .filter(|e| e.callable())
                    .map(|e| e.name);
                if let Some(found) = suggestion(name, calls) {
                    bail!(
                        "unknown measurement function '{name}'. Did you mean {}?",
                        MEASUREMENTS[found].signature
                    );
                }
                bail!("unknown measurement function '{name}'. Use mud lang list --context measure");
            }
            bail!(
                "invalid operands for {name}{args:?}. Use mud search --docs \"Measurement functions\""
            )
        }
    }
}

type Scope = HashMap<String, Kind>;
fn infer(x: &Term, scope: &Scope, fit: bool) -> Result<Kind> {
    match x {
        Term::Time(_) => Ok(Time),
        Term::Number(_) => Ok(Number),
        Term::Name(n) => {
            let (var, field) = n
                .split_once('.')
                .map_or((n.as_str(), None), |(v, f)| (v, Some(f)));
            let k = if var == "coeff" && fit {
                Series
            } else {
                *scope
                    .get(var)
                    .with_context(|| format!("unknown measurement variable '{var}'"))?
            };
            field.map_or(Ok(k), |f| k.field(f))
        }
        Term::Call(n, args) => {
            let kinds = args
                .iter()
                .enumerate()
                .map(|(i, a)| infer(a, scope, fit || n == "fit" && i == 3))
                .collect::<Result<Vec<_>>>()?;
            signature(n, &kinds, fit)
        }
    }
}

fn block(
    steps: &[Step],
    mut scope: Scope,
    reports: &mut BTreeSet<String>,
    line: &mut usize,
) -> Result<()> {
    for step in steps {
        *line = step.line;
        let name = &step.name;
        let mut check = || -> Result<()> {
            match &step.action {
                Action::Report(x) => {
                    ensure!(
                        matches!(infer(x, &scope, false)?, Number | Time | Series),
                        "report a number or series"
                    );
                    ensure!(reports.insert(name.clone()), "duplicate report '{name}'");
                }
                Action::Let(x) => {
                    let kind = infer(x, &scope, false)?;
                    ensure!(
                        name != "coeff" && scope.insert(name.clone(), kind).is_none(),
                        "duplicate or reserved binding '{name}'"
                    );
                }
                Action::For(a, b, body) => {
                    ensure!(
                        infer(a, &scope, false)? == Number && infer(b, &scope, false)? == Number,
                        "loop bounds need counts"
                    );
                    let mut child = scope.clone();
                    ensure!(
                        name != "coeff" && child.insert(name.clone(), Number).is_none(),
                        "duplicate or reserved loop index '{name}'"
                    );
                    block(body, child, reports, line)?;
                }
            }
            Ok(())
        };
        check().with_context(|| format!("line {} ({name})", step.line))?;
    }
    Ok(())
}

pub(super) fn validate(path: &std::path::Path, steps: &[Step]) -> Result<BTreeSet<String>> {
    let mut line = 1;
    validate_body(steps, &mut line).map_err(|e| {
        super::compiler::Diagnostic {
            file: path.display().to_string(),
            line,
            column: 1,
            end_column: None,
            advice: None,
            code: "MEASUREMENT".into(),
            message: format!("{e:#}"),
        }
        .into()
    })
}

fn validate_body(steps: &[Step], line: &mut usize) -> Result<BTreeSet<String>> {
    let mut reports = BTreeSet::new();
    block(
        steps,
        ["inputCount", "pi", "tau"]
            .map(|n| (n.to_owned(), Number))
            .into(),
        &mut reports,
        line,
    )?;
    ensure!(
        !reports.is_empty(),
        "add at least one report NAME = expression;"
    );
    Ok(reports)
}
