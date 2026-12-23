use super::ast::*;
use super::ir::*;
use super::{Param, Result, Span};
use serde_json::json;
use std::collections::{BTreeSet, HashMap};

use Type::*;

mod primitives;

#[derive(Clone, Copy)]
enum Binding {
    Value(Value),
    Mutable(Value),
    Buffer(usize),
    Function(usize),
    Stage(usize),
    Model(usize, usize),
    Impulse(usize),
}
type Names = HashMap<String, Binding>;

pub(super) fn reserved(name: &Name, local_fn: bool) -> Result<()> {
    let text = name.text.split(['[', '@', '.']).next().unwrap();
    if matches!(
        text,
        "let"
            | "for"
            | "plugin"
            | "param"
            | "state"
            | "buffer"
            | "fn"
            | "observe"
            | "stem"
            | "return"
            | "output"
            | "process"
            | "spectral"
            | "oversample"
            | "view"
            | "include"
            | "tail"
            | "true"
            | "false"
            | "in"
            | "smooth"
            | "pi"
            | "tau"
            | "samplerate"
            | "Float"
            | "Bool"
            | "ms"
            | "dB"
            | "Hz"
    ) || (!local_fn && matches!(text, "input" | "other" | "channel"))
    {
        Err(name.span.error("RESERVED", format!("'{text}' is reserved")))
    } else {
        Ok(())
    }
}
fn ensure_free(names: &Names, name: &Name, local_fn: bool) -> Result<()> {
    reserved(name, local_fn)?;
    if names.contains_key(&name.text) {
        return Err(name
            .span
            .error("DUPLICATE", format!("duplicate name '{}'", name.text)));
    }
    Ok(())
}
fn expect_type(at: &Span, expected: Type, actual: Type) -> Result<()> {
    if expected == actual {
        Ok(())
    } else {
        Err(at.error(
            "UNIT_MISMATCH",
            format!("expected {}, got {}", expected.label(), actual.label()),
        ))
    }
}
fn numeric(at: &Span, t: Type) -> Result<Type> {
    if t == Bool {
        Err(at.error("NUMERIC", "expected a numeric value, got Bool"))
    } else {
        Ok(t)
    }
}
fn symbol(name: &Name, kind: &str, ty: &str, deps: &BTreeSet<String>) -> serde_json::Value {
    let span = &name.span;
    json!({"name":name.text,"kind":kind,"type":ty,"file":&*span.file,
        "line":span.line,"column":span.column,"end_line":span.line,
        "end_column":span.column+span.end-span.start,"byte_start":span.start,"byte_end":span.end,"deps":deps})
}
fn builtin(s: &str) -> Option<(&'static str, usize)> {
    let entry = crate::language::lookup(s)?;
    (entry.family == "builtin").then_some((entry.name, entry.parameters.len()))
}

/// JUCE's current AU and VST3 adapters use String::hashCode with the sign
/// bit cleared. Reject collisions before the host can silently alias controls.
/// All MUD identifiers are ASCII, so code points equal their UTF-8 bytes.
fn host_parameter_id(name: &Name) -> Result<u32> {
    let id = name
        .text
        .bytes()
        .fold(0_u32, |h, c| h.wrapping_mul(31).wrapping_add(u32::from(c)))
        & 0x7fff_ffff;
    // JuceAudioProcessor::paramBypass and ::paramPreset are literal FourCCs.
    // The wrapper also owns "byps" as a string in its parameter lookup map.
    if matches!(id, 0x6279_7073 | 0x7072_7374) || name.text == "byps" {
        return Err(name.span.error(
            "PARAM_ID",
            format!(
                "'{}' aliases a reserved host parameter, choose a different identifier",
                name.text
            ),
        ));
    }
    Ok(id)
}

// This is a display string, never a binding or a host parameter ID. Keep
// existing identifier length rules when a parameter has no explicit label.
fn check_label(label: &Name) -> Result<()> {
    let text = label.text.as_str();
    if !(1..=31).contains(&text.len()) || text.trim() != text {
        return Err(label.span.error(
            "PARAM_LABEL",
            "use 1–31 ASCII characters without leading or trailing spaces",
        ));
    }
    if !text
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || b" _+/-%.()#&".contains(&c))
    {
        return Err(label.span.error(
            "PARAM_LABEL",
            "use ASCII letters, numbers, spaces or _ + / - % . ( ) # & in parameter labels",
        ));
    }
    Ok(())
}

// These names are reserved only in spectral processors. Their C++ spelling
// is always selected here, never interpolated from user text.
fn bin_variable(s: &str) -> Option<(&'static str, Type)> {
    Some(match s {
        "bin" => ("float(k)", Float),
        "frequency" => ("float(k) * resolution", Hz),
        "resolution" => ("resolution", Hz),
        "hop" => ("hopMs", Ms),
        "fftSize" => ("float(sp.n)", Float),
        "hopSamples" => ("float(sp.hop)", Float),
        "peakBin" => ("sp.peak(k)", Float),
        "peakHz" => ("sp.peak(k) * resolution", Hz),
        "phaseAdvance" => ("sp.phaseStep(k,c)", Float),
        "phaseHz" => (
            "sp.phaseStep(k,c) * (sampleRate / (6.28318530718f * sp.hop))",
            Hz,
        ),
        "magnitude" => ("current.m", Float),
        "real" => ("current.r", Float),
        "imag" => ("current.i", Float),
        "otherMagnitude" => ("opposite.m", Float),
        "otherReal" => ("opposite.r", Float),
        "otherImag" => ("opposite.i", Float),
        _ => return None,
    })
}
fn bin_function(s: &str) -> Option<&'static str> {
    match s {
        "binMag" => Some("m"),
        "binReal" => Some("r"),
        "binImag" => Some("i"),
        "otherBinMag" => Some("other_m"),
        "otherBinReal" => Some("other_r"),
        "otherBinImag" => Some("other_i"),
        _ => None,
    }
}
// The three output families use disjoint bits. Bell frequency and Q
// are optional. A gain alone addresses a bell at the bin frequency.
fn bin_output(s: &str) -> Option<(u8, &'static str, Type)> {
    Some(match s {
        "mask" => (1, "mask", Float),
        "realOut" => (2, "r", Float),
        "imagOut" => (4, "i", Float),
        "bellGain" => (8, "db", Db),
        "bellHz" => (16, "hz", Hz),
        "bellQ" => (32, "q", Float),
        _ => return None,
    })
}
fn bin_name(n: &Name) -> Result<()> {
    let s = n.text.split(['[', '@', '.']).next().unwrap();
    if bin_variable(s).is_some() || bin_function(s).is_some() || bin_output(s).is_some() {
        Err(n
            .span
            .error("RESERVED", format!("'{s}' is reserved in spectral blocks")))
    } else {
        Ok(())
    }
}

fn resolve(ast: &Plugin, setting: &Setting, axis: Axis) -> Result<Selection> {
    let Setting::Select(name, offline) = setting else {
        let Setting::Fixed(default) = *setting else {
            unreachable!()
        };
        return Ok(Selection {
            index: None,
            default,
            offline: None,
            choices: vec![default],
        });
    };
    let found = ast
        .decls
        .iter()
        .filter(|d| matches!(d, Decl::Param { .. }))
        .enumerate()
        .find(|(_, d)| d.name().text == name.text);
    let Some((
        index,
        Decl::Param {
            choices, default, ..
        },
    )) = found.filter(|(_, d)| matches!(d,Decl::Param{choices,..} if !choices.is_empty()))
    else {
        return Err(name.span.error(
            axis.code(),
            "expected a Choice parameter for this quality setting",
        ));
    };
    let choices = choices
        .iter()
        .map(|c| axis.validate(c.value, &name.span))
        .collect::<Result<Vec<_>>>()?;
    let offline = match offline {
        Some(Offline::Fixed(value)) if choices.contains(value) => Some(Bounce::Fixed(*value)),
        Some(Offline::Fixed(_)) => {
            return Err(name
                .span
                .error(axis.code(), "offline value must be in the quality choices"));
        }
        Some(Offline::Param(id)) => {
            let found = ast
                .decls
                .iter()
                .filter(|d| matches!(d, Decl::Param { .. }))
                .enumerate()
                .find(|(_, d)| d.name().text == id.text);
            let Some((
                source,
                Decl::Param {
                    choices: options, ..
                },
            )) = found
            else {
                return Err(id.span.error(
                    axis.code(),
                    "expected a Choice parameter for offline rendering",
                ));
            };
            if options.is_empty()
                || options
                    .iter()
                    .any(|v| !choices.iter().any(|&c| v.value == c as f32))
            {
                return Err(id.span.error(
                    axis.code(),
                    "offline choices must be available in the live quality menu",
                ));
            }
            Some(Bounce::Param(source))
        }
        None => None,
    };
    Ok(Selection {
        index: Some(index),
        default: default.value as usize,
        choices,
        offline,
    })
}
pub(super) fn spectrum(ast: &Plugin, window: &Window) -> Result<Spectrum> {
    let size = resolve(ast, &window.size, Axis::Size)?;
    let overlap = resolve(ast, &window.overlap, Axis::Overlap)?;
    if window.spread && size.choices[0] / overlap.max() <= 8 {
        return Err(ast.name.span.error(
            "FFT_OVERLAP",
            "spread needs more than eight samples per hop. Use a larger FFT or lower overlap",
        ));
    }
    Ok(Spectrum {
        size,
        overlap,
        output: SpectralOutput::Mask,
    })
}
pub(super) fn lower(ast: &Plugin) -> Result<Program> {
    let spectrum = ast.window.as_ref().map(|w| spectrum(ast, w)).transpose()?;
    lower_body(ast, spectrum)
}

fn check_delay_storage(durations: &[f32], oversample: usize, at: &Span) -> Result<()> {
    let delay_ms: f64 = durations.iter().copied().map(f64::from).sum();
    if delay_ms * oversample as f64 > 120_000.0 {
        return Err(at.error(
            "BUFFER_LIMIT",
            "buffer duration times oversampling factor exceeds 120s per channel",
        ));
    }
    Ok(())
}

pub(super) fn lower_body(ast: &Plugin, spectrum: Option<Spectrum>) -> Result<Program> {
    let spectral = spectrum.is_some();
    let mut program = Program {
        fft_size: spectrum.as_ref().map_or(0, |s| s.size.default),
        spread: ast.window.as_ref().is_some_and(|w| w.spread)
            || spectrum.as_ref().is_some_and(|s| s.size.max() >= 2048),
        spectrum,
        oversample: 1,
        declared_latency: ast.latency.unwrap_or_default(),
        ..Program::default()
    };
    if let Some(rate) = &ast.oversample {
        let axis = resolve(ast, rate, Axis::Rate)?;
        program.oversample = axis.default;
        program.selector = axis.index;
        if let Some(i) = axis.index {
            program.settings.insert(i, axis.offline);
        }
    }
    let mut globals = Names::new();
    let mut declarations = HashMap::new();
    let mut host_ids = HashMap::new();
    let mut labels = HashMap::new();
    let empty = BTreeSet::new();
    let mut functions = vec![];
    let mut stages = vec![];
    for decl in &ast.decls {
        let name = decl.name();
        ensure_free(&globals, name, false)?;
        let base = name.text.split(['[', '.']).next().unwrap();
        let location = (&name.span.file, name.span.start);
        if let Some(other) = declarations.insert(base, location)
            && other != location
        {
            return Err(name
                .span
                .error("DUPLICATE", format!("duplicate name '{base}'")));
        }
        if spectral {
            bin_name(name)?;
        }
        let (binding, kind, ty) = match decl {
            Decl::Param {
                mapping,
                label,
                ty,
                default,
                min,
                max,
                smooth,
                choices,
                ..
            } => {
                let index = program.params.len();
                if index >= 256 {
                    return Err(name
                        .span
                        .error("PARAM_LIMIT", "a plugin supports up to 256 parameters"));
                }
                if matches!(
                    name.text.as_str(),
                    "__proto__" | "constructor" | "prototype"
                ) {
                    return Err(name.span.error(
                        "PARAM_ID",
                        "parameter id collides with a JavaScript object property",
                    ));
                }
                let id = host_parameter_id(name)?;
                if let Some(prior) = host_ids.insert(id, name.text.as_str()) {
                    return Err(name.span.error(
                        "PARAM_COLLISION",
                        format!(
                            "parameter '{}' shares host ID {id} with '{prior}', rename one control",
                            name.text
                        ),
                    ));
                }
                if let Some(explicit) = label {
                    check_label(explicit)?;
                }
                let display = label.as_ref().unwrap_or(name);
                if let Some(prior) = labels.insert(display.text.as_str(), name.text.as_str()) {
                    return Err(display.span.error(
                        "DUPLICATE_LABEL",
                        format!(
                            "parameter label '{}' already used by '{prior}'",
                            display.text
                        ),
                    ));
                }
                program.params.push(Param {
                    mapping: mapping.clone(),
                    id: name.text.clone(),
                    label: label.as_ref().map(|s| s.text.clone()),
                    unit: ty.label().into(),
                    min: min.value,
                    max: max.value,
                    default: default.value,
                    smooth_ms: *smooth,
                    choices: choices.clone(),
                });
                let slot = Slot::Param(index);
                let rate = if *smooth == 0.0 {
                    Rate::Block
                } else {
                    Rate::Control
                };
                (
                    Binding::Value(Value {
                        ty: *ty,
                        slot,
                        rate,
                    }),
                    "param",
                    if choices.is_empty() {
                        ty.label()
                    } else {
                        "Choice"
                    },
                )
            }
            Decl::State { initial, .. } => {
                if spectral && program.states.len() >= 64 {
                    return Err(name
                        .span
                        .error("STATE_LIMIT", "spectral supports 64 states per bin"));
                }
                let slot = Slot::State(program.states.len());
                program.states.push(*initial);
                (
                    Binding::Value(Value {
                        ty: initial.ty,
                        slot,
                        rate: Rate::Channel,
                    }),
                    "state",
                    initial.ty.label(),
                )
            }
            Decl::Buffer { ms, .. } => {
                if spectral {
                    return Err(name.span.error(
                        "SPECTRAL",
                        "time-domain buffers require process; use state for per-bin history",
                    ));
                }
                if program.selector.is_some() {
                    return Err(name.span.error(
                        "OVERSAMPLE_BUFFER",
                        "delay buffers need a fixed sample rate. Use a fixed oversample factor",
                    ));
                }
                let idx = program.buffers.len();
                program.buffers.push(*ms);
                (Binding::Buffer(idx), "buffer", "Buffer")
            }
            Decl::Impulse { ir, .. } => {
                if builtin(&name.text).is_some() {
                    return Err(name
                        .span
                        .error("RESERVED", "cannot redefine a builtin function"));
                }
                let idx = program.impulses.len();
                program.impulses.push(ir.clone());
                (Binding::Impulse(idx), "impulse", "Float")
            }
            Decl::Model { model, .. } => {
                if spectral {
                    return Err(name.span.error(
                        "SPECTRAL",
                        "sample-by-sample models require a process block",
                    ));
                }
                if builtin(&name.text).is_some() {
                    return Err(name
                        .span
                        .error("RESERVED", "cannot redefine a builtin function"));
                }
                let idx = program.models.len();
                program.models.push(model.clone());
                (Binding::Model(idx, model.info.inputs), "model", "Float")
            }
            Decl::Stage { window, body, .. } => {
                if spectral {
                    return Err(name
                        .span
                        .error("SPECTRAL", "call named spectral stages from process"));
                }
                if builtin(&name.text).is_some() {
                    return Err(name
                        .span
                        .error("RESERVED", "cannot redefine a builtin function"));
                }
                if stages.len() >= 16 {
                    return Err(name
                        .span
                        .error("WORK_LIMIT", "at most 16 named spectral stages"));
                }
                let idx = stages.len();
                stages.push((name, window, body, super::stages::dependencies(ast, body)));
                (Binding::Stage(idx), "spectral", "Float")
            }
            Decl::Function {
                args, result, body, ..
            } => {
                if builtin(&name.text).is_some() {
                    return Err(name
                        .span
                        .error("RESERVED", "cannot redefine a builtin function"));
                }
                let idx = functions.len();
                functions.push((name, args, body));
                program.functions.push(Function {
                    stateful: false,
                    cells: Vec::new(),
                    buffers: Vec::new(),
                    uses_bins: false,
                    reads_other: false,
                    args: args.iter().map(|a| a.1).collect(),
                    result: *result,
                    body: vec![],
                });
                (Binding::Function(idx), "fn", result.label())
            }
        };
        globals.insert(name.text.clone(), binding);
        program.symbols.push(symbol(name, kind, ty, &empty));
    }
    let shared_buffers = program.buffers.len();
    check_delay_storage(&program.buffers, program.oversample, &ast.name.span)?;
    for (index, (name, args, body)) in functions.iter().enumerate() {
        let mut context = Body::new(&globals, &program.functions, true);
        // A named stage imports its helpers transitively. Check those helpers
        // in bin scope here too, even when the entry point is a sample loop.
        context.spectral = spectral
            || stages
                .iter()
                .any(|(_, _, _, used)| used.contains(name.text.as_str()));
        for (i, (arg, ty)) in args.iter().enumerate() {
            ensure_free(&context.locals, arg, true)?;
            context.locals.insert(
                arg.text.clone(),
                Binding::Value(Value {
                    ty: *ty,
                    slot: Slot::Argument(i),
                    rate: Rate::Channel,
                }),
            );
        }
        let mut deps = BTreeSet::new();
        let mut cells = Vec::new();
        let mut buffers = Vec::new();
        let mut written = Vec::new();
        let mut returned = false;
        for stmt in body.iter() {
            if returned {
                return Err(stmt
                    .name
                    .span
                    .error("UNREACHABLE", "return must be the final statement"));
            }
            let value = context.expr(&stmt.expr)?;
            match stmt.kind {
                Statement::Let(ann) | Statement::Mutable(ann) => {
                    let snapshot = context.bind(&stmt.name, value, ann)?;
                    if matches!(stmt.kind, Statement::Mutable(_)) {
                        context
                            .locals
                            .insert(stmt.name.text.clone(), Binding::Mutable(snapshot));
                    }
                }
                Statement::Assign if context.rebind(&stmt.name, value)? => {}
                Statement::Buffer(ms) => {
                    if context.spectral {
                        return Err(stmt
                            .name
                            .span
                            .error("SPECTRAL", "delay buffers require a sample function"));
                    }
                    context.free(&stmt.name)?;
                    context
                        .locals
                        .insert(stmt.name.text.clone(), Binding::Buffer(buffers.len()));
                    buffers.push(ms);
                    written.push(false);
                }
                Statement::Write => context.write_buffer(stmt, value, &mut written)?,
                Statement::State(initial) => {
                    context.free(&stmt.name)?;
                    context.locals.insert(
                        stmt.name.text.clone(),
                        Binding::Value(Value {
                            ty: initial.ty,
                            slot: Slot::State(cells.len()),
                            rate: Rate::Channel,
                        }),
                    );
                    cells.push(initial);
                }
                Statement::Assign => {
                    let Some(Binding::Value(Value {
                        slot: Slot::State(i),
                        ty,
                        ..
                    })) = context.locals.get(&stmt.name.text)
                    else {
                        return Err(stmt.name.span.error(
                            "EFFECT",
                            "assign only a state declared inside this function",
                        ));
                    };
                    expect_type(&stmt.expr.span, *ty, value.ty)?;
                    context.ops.push(Inst::State(*i, value));
                }
                Statement::Return => {
                    expect_type(&stmt.expr.span, program.functions[index].result, value.ty)?;
                    context.ops.push(Inst::Return(value));
                    returned = true;
                }
                _ => {
                    return Err(stmt.name.span.error(
                        "EFFECT",
                        "functions allow private state and buffers, let and return",
                    ));
                }
            }
            deps.append(&mut context.deps);
        }
        for stmt in body
            .iter()
            .filter(|s| matches!(s.kind, Statement::Buffer(_)))
        {
            if !written[context.buffer(&stmt.name.text, &stmt.name.span)?] {
                return Err(stmt.name.span.error(
                    "WRITE_COUNT",
                    format!("buffer '{}' is never written", stmt.name.text),
                ));
            }
        }
        if !returned {
            return Err(name
                .span
                .error("MISSING_RETURN", "function must return a value"));
        }
        let row = program
            .symbols
            .iter_mut()
            .find(|row| row["name"] == name.text)
            .unwrap();
        let uses_bins = context.spectral
            && deps
                .iter()
                .any(|n| bin_variable(n).is_some() || bin_function(n).is_some() || n == "channel");
        row["deps"] = json!(deps);
        row["args"] = json!(
            args.iter()
                .map(|(name, ty)| json!({"name":name.text,"type":ty.label()}))
                .collect::<Vec<_>>()
        );
        let reads_other = context.reads_other;
        let ops = context.ops;
        // Models and transforms also own per-call storage. Expand their
        // callers before assigning offsets or scheduling channel pairs.
        program.functions[index].stateful = !cells.is_empty()
            || !buffers.is_empty()
            || ops.iter().any(|op| {
                matches!(
                    op,
                    Inst::Def(
                        _,
                        Op::Infer { .. }
                            | Op::Stage(..)
                            | Op::Math(
                                "sampleAt"
                                    | "sampleDuration"
                                    | "zoneAt"
                                    | "sampleRoot"
                                    | "zoneDuration"
                                    | "sampleVoice",
                                _
                            )
                    )
                )
            });
        program.functions[index].cells = cells;
        program.functions[index].buffers = buffers;
        program.functions[index].uses_bins = uses_bins;
        program.functions[index].reads_other = reads_other;
        program.functions[index].body = ops;
    }
    if program.functions.iter().any(|f| f.uses_bins || f.stateful) {
        // Function declarations may be out of dependency order. Propagate
        // bin scope and channel access to callers before lowering the block.
        let mut users = vec![Vec::new(); program.functions.len()];
        let mut active = Vec::new();
        for (i, f) in program.functions.iter().enumerate() {
            if f.uses_bins || f.stateful {
                active.push(i);
            }
            for op in &f.body {
                if let Inst::Def(_, Op::Call(callee, _)) = op {
                    users[*callee].push(i);
                }
            }
        }
        while let Some(id) = active.pop() {
            let reads_other = program.functions[id].reads_other;
            let bins = program.functions[id].uses_bins;
            let stateful = program.functions[id].stateful;
            for &user in &users[id] {
                let caller = &mut program.functions[user];
                // A caller may already read its own bins but only gain
                // access to the opposite channel through a nested helper.
                if (bins && !caller.uses_bins)
                    || (stateful && !caller.stateful)
                    || (reads_other && !caller.reads_other)
                {
                    caller.uses_bins |= bins;
                    caller.stateful |= stateful;
                    caller.reads_other |= reads_other;
                    active.push(user);
                }
            }
        }
    }
    for (row, f) in program
        .symbols
        .iter_mut()
        .filter(|s| s["kind"] == "fn")
        .zip(&program.functions)
    {
        if f.uses_bins {
            row["uses_bins"] = json!(true);
        }
    }
    let mut context = Body::new(&globals, &program.functions, false);
    context.spectral = spectral;
    let mut bin_targets = 0u8;
    let mut written = vec![false; program.buffers.len()];
    let mut has_output = false;
    for stmt in ast.process.as_deref().unwrap_or_default() {
        let name = &stmt.name;
        let at = &name.span;
        if matches!(stmt.kind, Statement::Send) {
            if spectral || program.sends >= 128 {
                return Err(at.error(
                    "MIDI",
                    "up to 128 MIDI output statements are allowed in process",
                ));
            }
            let ExprKind::Call(operation, args) = &stmt.expr.kind else {
                return Err(at.error(
                    "MIDI",
                    "expected sendNote(channel,key,velocity) or sendCC(channel,controller,value)",
                ));
            };
            if operation != &name.text || args.len() != 3 {
                return Err(at.error(
                    "MIDI",
                    "expected sendNote(channel,key,velocity) or sendCC(channel,controller,value)",
                ));
            }
            let mut values = [Value::constant(Literal {
                value: 0.,
                ty: Float,
            }); 3];
            for (arg, slot) in args.iter().zip(&mut values) {
                *slot = context.expr(arg)?;
                expect_type(&arg.span, Float, slot.ty)?;
            }
            context
                .ops
                .push(Inst::Send(program.sends, name.text == "sendNote", values));
            program.sends += 1;
            context.deps.clear();
            continue;
        }
        let value = context.expr(&stmt.expr)?;
        let mut kind = None;
        match stmt.kind {
            Statement::Let(ann) | Statement::Mutable(ann) => {
                if spectral {
                    bin_name(name)?;
                }
                let snapshot = context.bind(name, value, ann)?;
                if matches!(stmt.kind, Statement::Mutable(_)) {
                    context
                        .locals
                        .insert(name.text.clone(), Binding::Mutable(snapshot));
                }
                kind = Some("let");
            }
            Statement::Assign if context.rebind(name, value)? => {}
            Statement::State(_) => {
                return Err(at.error("STATE", "declare state at plugin scope or inside fn"));
            }
            Statement::Buffer(_) => {
                return Err(at.error(
                    "BUFFER",
                    "declare a buffer at plugin scope or inside a sample fn",
                ));
            }
            Statement::Observe | Statement::Stem => {
                if spectral {
                    return Err(at.error(
                        "SPECTRAL",
                        "sample taps require process; use the spectrum analyzer on spectral output",
                    ));
                }
                if program.observations.len() >= 128 {
                    return Err(
                        at.error("OBSERVE_LIMIT", "a plugin supports up to 128 observations")
                    );
                }
                if matches!(stmt.kind, Statement::Stem) {
                    expect_type(at, Float, value.ty)?;
                    if program.stems.len() >= 8 || name.text.len() > 31 {
                        return Err(at.error(
                            "STEM",
                            "use up to eight stems with names of 1 to 31 characters",
                        ));
                    }
                    program.stems.push(program.observations.len());
                }
                numeric(at, value.ty)?;
                let snapshot = context.bind(name, value, None)?;
                context
                    .ops
                    .push(Inst::Observe(program.observations.len(), snapshot));
                program.observations.push(name.text.clone());
                kind = Some("observe");
            }
            Statement::Assign if spectral && bin_output(&name.text).is_some() => {
                let (bit, target, ty) = bin_output(&name.text).unwrap();
                expect_type(&stmt.expr.span, ty, value.ty)?;
                let family = match bit {
                    1 => 1,
                    2 | 4 => 6,
                    _ => 56,
                };
                if bin_targets & bit != 0 || bin_targets & !family != 0 {
                    return Err(at.error(
                        "DUPLICATE_OUTPUT",
                        "choose one spectral output: mask, realOut and imagOut, or bellGain with optional bellHz and bellQ",
                    ));
                }
                bin_targets |= bit;
                context.ops.push(Inst::BinOutput(target, value));
                kind = Some("output");
            }
            Statement::Assign if name.text == "output" => {
                if spectral {
                    return Err(at.error(
                        "SPECTRAL",
                        "assign mask, bellGain, or both realOut and imagOut",
                    ));
                }
                if has_output {
                    return Err(
                        at.error("DUPLICATE_OUTPUT", "output must be assigned exactly once")
                    );
                }
                expect_type(&stmt.expr.span, Float, value.ty)?;
                context.ops.push(Inst::Output(value));
                context.locals.insert(
                    "output".into(),
                    Binding::Value(Value {
                        ty: Float,
                        slot: Slot::Output,
                        rate: Rate::Channel,
                    }),
                );
                has_output = true;
                kind = Some("output");
            }
            Statement::Assign => {
                let Some(Binding::Value(Value {
                    slot: Slot::State(idx),
                    ty,
                    ..
                })) = globals.get(&name.text)
                else {
                    return Err(at.error(
                        "ASSIGN_TARGET",
                        format!("'{}' is not mutable state", name.text),
                    ));
                };
                expect_type(&stmt.expr.span, *ty, value.ty)?;
                context.ops.push(Inst::State(*idx, value));
            }
            Statement::Send => unreachable!(),
            Statement::Write => context.write_buffer(stmt, value, &mut written)?,
            Statement::Return => {
                return Err(at.error(
                    "EFFECT",
                    "assign output in process instead of returning a value",
                ));
            }
        }
        if let Some(k) = kind {
            let mut row = symbol(name, k, value.ty.label(), &context.deps);
            row["expr_start"] = json!(stmt.expr_start);
            row["expr_end"] = json!(stmt.expr_end);
            program
                .symbol_rates
                .insert(program.symbols.len(), value.rate);
            program.symbols.push(row);
        } else {
            let row = program
                .symbols
                .iter_mut()
                .find(|row| row["name"] == name.text)
                .unwrap();
            for dep in row["deps"].as_array().unwrap() {
                context.deps.insert(dep.as_str().unwrap().to_string());
            }
            row["deps"] = json!(context.deps);
        }
        context.deps.clear();
    }
    if let Some(window) = &mut program.spectrum {
        window.output = match bin_targets {
            1 => SpectralOutput::Mask,
            6 => SpectralOutput::Complex,
            bits if bits & 8 != 0 => SpectralOutput::Bells,
            _ => {
                return Err(ast.name.span.error(
                    "MISSING_OUTPUT",
                    "spectral needs mask, bellGain, or both realOut and imagOut",
                ));
            }
        };
    }
    if !has_output && !spectral {
        return Err(ast
            .name
            .span
            .error("MISSING_OUTPUT", "process must assign output exactly once"));
    }
    for decl in &ast.decls {
        if let Decl::Buffer { name, .. } = decl
            && !written[context.buffer(&name.text, &name.span)?]
        {
            return Err(name.span.error(
                "WRITE_COUNT",
                format!("buffer '{}' is never written", name.text),
            ));
        }
    }
    program.sidechains = context.sidechains;
    program.midi = context.midi;
    program.voices = context.voices;
    program.phases = context.phases;
    program.reads_other = context.reads_other;
    program.body = context.ops;
    program.work = verify_work(
        &program,
        ast,
        &functions.iter().map(|f| f.0).collect::<Vec<_>>(),
    )?;
    super::instances::expand(&mut program, &ast.name.span)?;
    // Count each instantiated private ring as well as plugin-level storage.
    if program.buffers.len() != shared_buffers {
        check_delay_storage(&program.buffers, program.oversample, &ast.name.span)?;
    }
    if spectral {
        specialize_bin_reads(&mut program);
    }
    for inst in &mut program.body {
        if let Inst::Def(_, Op::Infer { model, offset, .. }) = inst {
            *offset = program.hidden;
            program.hidden += program.models[*model].info.state;
            if program.states.len() + program.hidden > 2048 {
                return Err(ast.name.span.error(
                    "STATE_LIMIT",
                    "expanded program including models exceeds 2048 states per channel",
                ));
            }
        }
    }
    for (name, window, body, used) in stages {
        let stage = super::stages::lower_stage(ast, name, window, body, &used)?;
        let symbol = program
            .symbols
            .iter_mut()
            .find(|s| s["name"] == name.text)
            .unwrap();
        let mut deps: BTreeSet<_> = stage
            .kernel
            .symbols
            .iter()
            .filter(|s| matches!(s["kind"].as_str(), Some("state" | "let" | "output")))
            .flat_map(|s| s["deps"].as_array().unwrap())
            .filter_map(|v| v.as_str())
            .filter(|s| {
                globals.contains_key(*s) || bin_variable(s).is_some() || bin_function(s).is_some()
            })
            .collect();
        for setting in [&window.size, &window.overlap] {
            if let Setting::Select(param, _) = setting {
                deps.insert(param.text.as_str());
            }
        }
        symbol["deps"] = json!(deps);
        symbol["fft_size"] = json!(stage.kernel.fft_size);
        symbol["latency_samples"] = json!(stage.kernel.latency_samples());
        program.stages.push(stage);
    }
    if !program.stages.is_empty() {
        super::stages::plan(&mut program, &ast.name.span)?;
    }
    let max_rate = *program.factors().last().unwrap();
    let mut memory = 0usize;
    let mut settings = std::mem::take(&mut program.settings);
    for stage in std::iter::once(&program).chain(
        program
            .stage_calls
            .iter()
            .map(|&i| &program.stages[i].kernel),
    ) {
        let Some(config) = &stage.spectrum else {
            continue;
        };
        let n = config.size.max() * max_rate;
        if n > 65536 {
            return Err(ast.name.span.error(
                "FFT_SIZE",
                "FFT size times oversampling exceeds 65536. Lower either maximum",
            ));
        }
        // Include host-rate expansion, dual windows and optional phase history.
        let points = (n * 4).min(65536);
        memory += points * (144 + 4 * stage.states.len());
        if super::emit::linked_mask(stage) && super::emit::whole_reduction(stage) != 0 {
            memory += (points / 2 + 1) * size_of::<f32>();
        }
        for axis in [&config.size, &config.overlap] {
            if let Some(i) = axis.index
                && let Some(previous) = settings.insert(i, axis.offline)
                && previous != axis.offline
            {
                return Err(ast.name.span.error(
                    "QUALITY",
                    "use a consistent offline override for each quality parameter",
                ));
            }
        }
    }
    program.settings = settings;
    if program.work.saturating_mul(program.peak_factor()) > 65536 {
        return Err(ast.name.span.error(
            "WORK_LIMIT",
            "quality settings exceed 65536 expanded instructions per host sample",
        ));
    }
    if memory > 64 * 1024 * 1024 {
        return Err(ast.name.span.error(
            "WORK_LIMIT",
            "spectral storage exceeds 64 MiB per voice. Reduce the maximum sizes or share results",
        ));
    }
    if (!program.stems.is_empty() || program.sidechains > 1) && (program.dynamic() || max_rate != 1)
    {
        return Err(ast.name.span.error(
            "ROUTING",
            "multiple auxiliary buses and stems need fixed 1x processing",
        ));
    }
    if program.dynamic() && !program.buffers.is_empty() {
        return Err(ast.name.span.error(
            "OVERSAMPLE_BUFFER",
            "delay buffers require fixed quality settings",
        ));
    }
    let mut duration = 0.;
    let mut convolvers = 0;
    for inst in &program.body {
        if let Inst::Def(_, Op::Convolve(index, _)) = inst {
            duration += program.impulses[*index].duration();
            convolvers += 1;
        }
    }
    if convolvers > 0 && (program.dynamic() || max_rate != 1 || duration > 2.0 || convolvers > 8) {
        return Err(ast.name.span.error(
            "IMPULSE",
            "use fixed quality at 1x with at most eight convolution calls totaling two seconds",
        ));
    }
    if program.latency_samples() > 135247 {
        return Err(ast.name.span.error(
            "LATENCY_RANGE",
            "declared latency plus engine delay exceeds 135247 host samples",
        ));
    }
    Ok(program)
}

// A shared helper may receive both fractional and whole indices. Specialize
// an argument only if every call passes a bounded integer. Look through one
// bin offset, never arbitrary arithmetic, casts, state or user parameters.
fn specialize_bin_reads(program: &mut Program) {
    fn whole(index: Slot, body: &[Inst]) -> bool {
        let bounded = |s| match s {
            Slot::Spectral("float(k)") => true,
            Slot::Constant(x) => x.abs() <= 65536. && x.fract() == 0.,
            _ => false,
        };
        match index {
            Slot::Temp(i) => matches!(&body[i],
                Inst::Def(_, Op::Binary("+" | "-", a, b, 1.0))
                    if bounded(a.slot) && bounded(b.slot)),
            _ => bounded(index),
        }
    }
    let mut args: Vec<_> = program
        .functions
        .iter()
        .map(|f| vec![true; f.args.len()])
        .collect();
    for body in std::iter::once(&program.body).chain(program.functions.iter().map(|f| &f.body)) {
        for inst in body {
            if let Inst::Def(_, Op::Call(id, values)) = inst {
                for (flag, value) in args[*id].iter_mut().zip(values) {
                    *flag &= whole(value.slot, body);
                }
            }
        }
    }
    fn mark(body: &mut [Inst], args: &[bool]) {
        for i in 0..body.len() {
            let (previous, rest) = body.split_at_mut(i);
            if let Inst::Def(_, Op::BinRead(_, index, mode)) = &mut rest[0] {
                let known = match index.slot {
                    Slot::Argument(arg) => args[arg],
                    _ => whole(index.slot, previous),
                };
                if known {
                    *mode = BinIndex::Whole;
                }
            }
        }
    }
    mark(&mut program.body, &[]);
    for (f, flags) in program.functions.iter_mut().zip(args) {
        mark(&mut f.body, &flags);
    }
}

/// Acyclic graphs can still expand exponentially. Bound the effective number
/// of instructions per sample as well as call depth, without traversing by recursion.
fn verify_work(program: &Program, ast: &Plugin, names: &[&Name]) -> Result<usize> {
    let n = program.functions.len();
    let mut costs = vec![None; n];
    let count =
        |instructions: &[Inst], costs: &[Option<(usize, usize)>]| -> Option<(usize, usize)> {
            let mut cost = instructions.len();
            let mut depth = 1;
            for op in instructions {
                if let Inst::Def(_, Op::Infer { model, .. }) = op {
                    cost = cost.saturating_add(program.models[*model].cost);
                }
                if let Inst::Def(_, Op::Call(index, _)) = op {
                    let (extra, d) = costs[*index]?;
                    cost = cost.saturating_add(extra);
                    depth = depth.max(1 + d);
                }
            }
            Some((cost, depth))
        };
    let bounded = |name: &Name, (cost, depth): (usize, usize)| -> Result<()> {
        if cost > 65_536 || depth > 64 {
            Err(name.span.error(
                "WORK_LIMIT",
                "DSP exceeds 65536 expanded instructions per host sample or 64 nested calls",
            ))
        } else {
            Ok(())
        }
    };
    while let Some(pending) = costs.iter().position(Option::is_none) {
        let mut advanced = false;
        for (i, f) in program.functions.iter().enumerate() {
            if costs[i].is_none()
                && let Some(pair) = count(&f.body, &costs)
            {
                bounded(names[i], pair)?;
                costs[i] = Some(pair);
                advanced = true;
            }
        }
        if !advanced {
            return Err(names[pending].span.error(
                "RECURSION",
                "recursive function dependencies are forbidden in DSP",
            ));
        }
    }
    let (instructions, depth) = count(&program.body, &costs).unwrap();
    // Normalize per-bin instructions to one internal sample. The parent
    // counts each call and applies rate and transition costs once.
    let work = if let Some(spectrum) = &program.spectrum {
        let n = spectrum.size.choices[0];
        let hop = n / spectrum.overlap.max();
        instructions.saturating_mul(n / 2 + 1).div_ceil(hop)
    } else {
        instructions
    };
    bounded(&ast.name, (work, depth))?;
    Ok(work)
}

struct Body<'a> {
    pitch_tracker: bool,
    globals: &'a Names,
    functions: &'a [Function],
    locals: Names,
    pure: bool,
    sidechains: usize,
    midi: bool,
    voices: usize,
    spectral: bool,
    reads_other: bool,
    ops: Vec<Inst>,
    deps: BTreeSet<String>,
    phases: usize,
}
impl<'a> Body<'a> {
    fn new(globals: &'a Names, functions: &'a [Function], pure: bool) -> Self {
        Self {
            globals,
            functions,
            locals: Names::new(),
            pure,
            sidechains: 0,
            midi: false,
            voices: 0,
            spectral: false,
            reads_other: false,
            ops: vec![],
            deps: BTreeSet::new(),
            phases: 0,
            pitch_tracker: false,
        }
    }
    fn free(&self, name: &Name) -> Result<()> {
        ensure_free(&self.locals, name, self.pure)?;
        if !self.pure {
            ensure_free(self.globals, name, false)?;
        }
        Ok(())
    }
    fn bind(&mut self, name: &Name, value: Value, ann: Option<Type>) -> Result<Value> {
        self.free(name)?;
        if let Some(ty) = ann {
            expect_type(&name.span, ty, value.ty)?;
        }
        // Both let and observe snapshot the value at their source position.
        // Later writes to a state cell cannot affect that binding.
        let temp = self.def(value.ty, value.rate, Op::Copy(value));
        self.locals.insert(name.text.clone(), Binding::Value(temp));
        Ok(temp)
    }
    // Reassignment changes the next read, never the value of a previous
    // snapshot. A mutable local doesn't consume persistent state.
    fn rebind(&mut self, name: &Name, value: Value) -> Result<bool> {
        let Some(Binding::Mutable(previous)) = self.locals.get(&name.text) else {
            return Ok(false);
        };
        expect_type(&name.span, previous.ty, value.ty)?;
        let temp = self.def(value.ty, value.rate, Op::Copy(value));
        self.locals
            .insert(name.text.clone(), Binding::Mutable(temp));
        Ok(true)
    }
    fn def(&mut self, ty: Type, rate: Rate, op: Op) -> Value {
        let value = Value {
            ty,
            rate,
            slot: Slot::Temp(self.ops.len()),
        };
        self.ops.push(Inst::Def(value, op));
        value
    }
    fn buffer(&self, name: &str, at: &Span) -> Result<usize> {
        let scope = if self.pure {
            &self.locals
        } else {
            self.globals
        };
        if let Some(Binding::Buffer(idx)) = scope.get(name) {
            Ok(*idx)
        } else if self.pure && matches!(self.globals.get(name), Some(Binding::Buffer(_))) {
            Err(at.error(
                "EFFECT",
                format!("declare '{name}' inside this function for a private delay line"),
            ))
        } else {
            Err(at.error("BUFFER", format!("'{name}' is not a delay buffer")))
        }
    }
    fn write_buffer(&mut self, stmt: &Stmt, value: Value, written: &mut [bool]) -> Result<()> {
        let name = &stmt.name;
        let id = self.buffer(&name.text, &name.span)?;
        if written[id] {
            return Err(name.span.error(
                "WRITE_COUNT",
                "a delay buffer must be written exactly once per sample",
            ));
        }
        written[id] = true;
        expect_type(&stmt.expr.span, Float, value.ty)?;
        // The write advances the ring immediately. Earlier lets retain their snapshots.
        self.ops.push(Inst::Write(id, value));
        Ok(())
    }
    fn unknown(&self, name: &str, at: &Span, call: bool) -> super::Diagnostic {
        use crate::language;
        let (code, kind) = if call {
            ("UNKNOWN_FUNCTION", "function")
        } else {
            ("UNKNOWN_NAME", "value")
        };
        let context = match (self.spectral, self.pure) {
            (true, true) => "spectral-fn",
            (true, false) => "spectral",
            (false, true) => "fn",
            (false, false) => "process",
        };
        let mut err = at.error(code, format!("unknown {kind} '{name}'"));
        err.end_column = Some(at.column + at.end.saturating_sub(at.start));
        if let Some(e) = language::lookup(name) {
            let hint = if !e.available(context) {
                err.message = format!("'{name}' is unavailable in {context}");
                if e.bin_only() {
                    format!(
                        "Use {name} inside a spectral block{}. Run mud lang describe {name}.",
                        if e.available("spectral-fn") {
                            " or a helper called from one"
                        } else {
                            ""
                        }
                    )
                } else {
                    format!(
                        "Use {name} in {}. Run mud lang describe {name}.",
                        e.contexts.join(" or ")
                    )
                }
            } else {
                format!("Use {}. Example: {}", e.signature, e.example)
            };
            return err.advise(hint, None);
        }
        let local = self
            .locals
            .iter()
            .chain(self.globals)
            .filter(|(_, b)| match b {
                Binding::Value(_) | Binding::Mutable(_) => !call,
                Binding::Buffer(_) => false,
                _ => call,
            })
            .map(|(k, _)| k.as_str())
            .filter(|k| !self.pure || self.locals.contains_key(*k) || call);
        let builtins = language::ENTRIES
            .values()
            .filter(|e| {
                e.available(context)
                    && if call {
                        e.callable()
                    } else {
                        matches!(e.family, "value" | "bin-value")
                    }
            })
            .map(|e| e.name);
        if name.len() >= 3
            && let Some(found) = language::suggestion(name, local.chain(builtins))
        {
            let hint = format!("Did you mean '{found}'?");
            return err.advise(hint, Some(found));
        }
        err
    }
    fn variable(&mut self, name: &str, at: &Span) -> Result<Value> {
        if let Some(Binding::Value(value) | Binding::Mutable(value)) = self.locals.get(name) {
            if !self.pure {
                self.deps.insert(name.to_owned());
            }
            return Ok(*value);
        }
        if self.spectral {
            if let Some((raw, ty)) = bin_variable(name) {
                self.reads_other |=
                    name.starts_with("other") || matches!(name, "peakHz" | "peakBin");
                self.deps.insert(name.to_owned());
                return Ok(Value {
                    ty,
                    slot: Slot::Spectral(raw),
                    // The grid is constant for this quality path. Coefficients
                    // derived from it and controls can run outside the bin loop.
                    rate: match name {
                        "resolution" | "hop" | "fftSize" | "hopSamples" => Rate::Block,
                        _ => Rate::Channel,
                    },
                });
            }
            if matches!(name, "input" | "other") {
                return Err(at.error(
                    "SPECTRAL",
                    "use magnitude, real, imag or otherMagnitude for spectral input",
                ));
            }
        }
        let constant = |value| Value::constant(Literal { value, ty: Float });
        let slot = match name {
            "pi" => return Ok(constant(std::f32::consts::PI)),
            "tau" => return Ok(constant(std::f32::consts::TAU)),
            "samplerate" => {
                self.deps.insert(name.to_owned());
                return Ok(Value {
                    ty: Hz,
                    slot: Slot::SampleRate,
                    rate: Rate::Block,
                });
            }
            // Older plugins may call a local variable or control bpm or beat.
            // Keep that binding if it exists, otherwise read the host clock.
            "bpm" | "beat" | "hasTempo" if !self.globals.contains_key(name) => {
                self.deps.insert(name.to_owned());
                let (ty, slot) = match name {
                    "bpm" => (Float, Slot::Tempo),
                    "beat" => (Ms, Slot::Beat),
                    _ => (Bool, Slot::HasTempo),
                };
                return Ok(Value {
                    ty,
                    slot,
                    rate: Rate::Block,
                });
            }
            "ppq" | "barStart" | "playing" | "looping" | "loopStart" | "loopEnd" | "meterTop"
            | "meterBottom" | "hasPosition"
                if !self.globals.contains_key(name) =>
            {
                if self.pure || self.spectral {
                    return Err(at.error(
                        "TRANSPORT",
                        "read transport in process and pass it into helpers",
                    ));
                }
                self.deps.insert(name.to_owned());
                let (ty, expr, rate) = match name {
                    "ppq" => (
                        Float,
                        "float(transport.beatAt(frame,tempoBpm,sampleRate))",
                        Rate::Frame,
                    ),
                    "barStart" => (
                        Float,
                        "float(transport.barAt(frame,tempoBpm,sampleRate))",
                        Rate::Frame,
                    ),
                    "playing" => (Bool, "transport.playing", Rate::Block),
                    "looping" => (Bool, "transport.looping", Rate::Block),
                    "hasPosition" => (Bool, "transport.valid", Rate::Block),
                    "loopStart" => (Float, "float(transport.start)", Rate::Block),
                    "loopEnd" => (Float, "float(transport.end)", Rate::Block),
                    "meterTop" => (Float, "float(transport.top)", Rate::Block),
                    _ => (Float, "float(transport.bottom)", Rate::Block),
                };
                return Ok(Value {
                    ty,
                    slot: Slot::Transport(expr),
                    rate,
                });
            }
            "sidechain" | "otherSidechain" if !self.globals.contains_key(name) => {
                if self.spectral {
                    return Err(at.error("SPECTRAL", "sidechain samples require process"));
                }
                self.sidechains = self.sidechains.max(1);
                Slot::Side(0, name == "otherSidechain")
            }
            "input" => Slot::Input,
            "other" => {
                self.reads_other = true;
                Slot::Other
            }
            "channel" => Slot::Channel,
            _ => match self.globals.get(name) {
                Some(Binding::Value(value)) if !self.pure => {
                    self.deps.insert(name.to_owned());
                    return Ok(*value);
                }
                Some(Binding::Value(_)) => {
                    return Err(at.error(
                        "EFFECT",
                        format!("pure function cannot capture '{name}', pass it as an argument"),
                    ));
                }
                Some(_) => return Err(at.error("VALUE", format!("'{name}' is not a scalar value"))),
                None => return Err(self.unknown(name, at, false)),
            },
        };
        if self.pure && !(self.spectral && name == "channel") {
            return Err(at.error(
                "EFFECT",
                format!("pass '{name}' explicitly to pure functions"),
            ));
        }
        self.deps.insert(name.to_owned());
        Ok(Value {
            ty: Float,
            slot,
            rate: Rate::Channel,
        })
    }
    fn expr(&mut self, expr: &Expr) -> Result<Value> {
        let at = &expr.span;
        match &expr.kind {
            ExprKind::Literal(l) => Ok(Value::constant(*l)),
            ExprKind::Var(name) => self.variable(name, at),
            ExprKind::Unary(op, e) => {
                let v = self.expr(e)?;
                if *op == "!" {
                    expect_type(at, Bool, v.ty)?;
                } else {
                    numeric(at, v.ty)?;
                }
                Ok(self.def(v.ty, v.rate, Op::Unary(op, v)))
            }
            ExprKind::Binary(op, a, b) => {
                let a = self.expr(a)?;
                let b = self.expr(b)?;
                let (ty, scale) = binary(at, op, a.ty, b.ty)?;
                Ok(self.def(ty, a.rate.max(b.rate), Op::Binary(op, a, b, scale)))
            }
            ExprKind::Call(name, args) => self.call(name, args, at).map_err(|mut err| {
                if err.advice.is_none()
                    && matches!(err.code.as_str(), "UNIT_MISMATCH" | "ARITY")
                    && !self.globals.get(name).is_some_and(|b| {
                        matches!(
                            b,
                            Binding::Function(_)
                                | Binding::Stage(_)
                                | Binding::Model(..)
                                | Binding::Impulse(_)
                        )
                    })
                    && let Some(entry) = crate::language::lookup(name)
                {
                    if let Some(span) = std::iter::once(at)
                        .chain(args.iter().map(|arg| &arg.span))
                        .find(|s| {
                            s.line == err.line
                                && s.column == err.column
                                && s.file.as_ref() == err.file
                        })
                    {
                        err.end_column = Some(span.column + span.end.saturating_sub(span.start));
                    }
                    err = err.advise(
                        format!("{}  Example: {}", entry.signature, entry.example),
                        None,
                    );
                }
                err
            }),
        }
    }
    fn call(&mut self, name: &str, args: &[Expr], at: &Span) -> Result<Value> {
        let arity = |expected: usize| -> Result<()> {
            if args.len() == expected {
                Ok(())
            } else {
                Err(at.error(
                    "ARITY",
                    format!("{name} expects {expected} arguments, got {}", args.len()),
                ))
            }
        };
        if self.spectral {
            if let Some(field) = bin_function(name) {
                self.reads_other |= name.starts_with("other");
                arity(1)?;
                let index = self.expr(&args[0])?;
                expect_type(&args[0].span, Float, index.ty)?;
                self.deps.insert(name.to_owned());
                return Ok(self.def(
                    Float,
                    Rate::Channel,
                    Op::BinRead(field, index, BinIndex::Interpolated),
                ));
            }
            if matches!(name, "read" | "write" | "phasor") {
                return Err(at.error(
                    "SPECTRAL",
                    "use per-bin state for history in a spectral processor",
                ));
            }
        }
        if matches!(name, "sidechain" | "otherSidechain") && !self.globals.contains_key(name) {
            if self.pure || self.spectral {
                return Err(at.error("SIDECHAIN", "read sidechains in process"));
            }
            arity(1)?;
            if let ExprKind::Literal(Literal { value, ty: Float }) = args[0].kind
                && (1.0..=4.0).contains(&value)
                && value.fract() == 0.0
            {
                self.sidechains = self.sidechains.max(value as usize);
                self.deps.insert(name.to_owned());
                return Ok(Value {
                    ty: Float,
                    slot: Slot::Side(value as usize - 1, name == "otherSidechain"),
                    rate: Rate::Channel,
                });
            }
            return Err(at.error(
                "SIDECHAIN",
                "use a literal sidechain bus number from 1 to 4",
            ));
        }
        if !self.globals.contains_key(name)
            && let Some(value) = self.primitive(name, args, at)?
        {
            return Ok(value);
        }
        if name == "nearestNote" && !self.globals.contains_key(name) {
            if !(3..=13).contains(&args.len()) {
                return Err(at.error(
                    "ARITY",
                    "nearestNote expects pitch, first note and 1–11 octave masks",
                ));
            }
            let mut values = Vec::with_capacity(args.len());
            let mut rate = Rate::Block;
            for arg in args {
                let v = self.expr(arg)?;
                expect_type(&arg.span, Float, v.ty)?;
                rate = rate.max(v.rate);
                values.push(v);
            }
            self.deps.insert(name.to_owned());
            return Ok(self.def(Float, rate, Op::Math("nearestNote", values)));
        }
        if matches!(name, "pitchHz" | "pitchConfidence") && !self.globals.contains_key(name) {
            if self.pure || self.spectral {
                return Err(at.error("PITCH", "track pitch in process"));
            }
            self.deps.insert(name.to_owned());
            if name == "pitchConfidence" {
                arity(0)?;
                if !self.pitch_tracker {
                    return Err(at.error("PITCH", "call pitchHz before pitchConfidence"));
                }
                return Ok(self.def(Float, Rate::Channel, Op::Math("pitchConfidence", vec![])));
            }
            arity(3)?;
            let mut values = Vec::new();
            for (arg, ty) in args.iter().zip([Float, Hz, Hz]) {
                let v = self.expr(arg)?;
                expect_type(&arg.span, ty, v.ty)?;
                values.push(v);
            }
            if std::mem::replace(&mut self.pitch_tracker, true) {
                return Err(at.error(
                    "PITCH",
                    "use one pitchHz per processor and reuse its result",
                ));
            }
            return Ok(self.def(Hz, Rate::Channel, Op::Math("pitchHz", values)));
        }
        if matches!(
            name,
            "sampleAt" | "sampleDuration" | "sampleVoice" | "sampleRoot"
        ) && !self.globals.contains_key(name)
        {
            if self.spectral {
                return Err(at.error("SAMPLE", "read samples in a time-domain processor"));
            }
            self.deps.insert(name.to_owned());
            let (op, types, ty): (_, &[Type], _) = match (name, args.len()) {
                ("sampleDuration", 0) => {
                    return Ok(self.def(Ms, Rate::Block, Op::Math("sampleDuration", vec![])));
                }
                ("sampleDuration", _) => ("zoneDuration", &[Float], Ms),
                ("sampleRoot", _) => ("sampleRoot", &[Float], Float),
                ("sampleVoice", _) => ("sampleVoice", &[Float, Ms], Float),
                ("sampleAt", 3) => ("zoneAt", &[Ms, Float, Float], Float),
                ("sampleAt", 2) => ("sampleAt", &[Ms, Float], Float),
                _ => ("sampleAt", &[Ms], Float),
            };
            arity(types.len())?;
            let mut values = Vec::new();
            for (arg, ty) in args.iter().zip(types) {
                let value = self.expr(arg)?;
                expect_type(&arg.span, *ty, value.ty)?;
                values.push(value);
            }
            return Ok(self.def(ty, Rate::Channel, Op::Math(op, values)));
        }
        let voice = match name {
            "midiKey" => Some("midiKey"),
            "midiVelocity" => Some("midiVelocity"),
            "midiChannel" => Some("midiChannel"),
            "midiBend" => Some("midiBend"),
            "midiPressure" => Some("midiPressure"),
            "midiPolyPressure" => Some("midiPolyPressure"),
            "midiSlide" => Some("midiSlide"),
            _ => None,
        };
        if (matches!(name, "midiNote" | "midiCC") || voice.is_some())
            && !self.globals.contains_key(name)
        {
            if self.pure || self.spectral {
                return Err(at.error("MIDI", "read MIDI in process and pass it into helpers"));
            }
            arity(1)?;
            if let ExprKind::Literal(Literal { value, ty: Float }) = args[0].kind
                && (0.0..=127.0).contains(&value)
                && value.fract() == 0.0
            {
                self.midi = true;
                if let Some(field) = voice {
                    self.voices = self.voices.max(value as usize + 1);
                    self.deps.insert(name.to_owned());
                    return Ok(Value {
                        ty: Float,
                        rate: Rate::Block,
                        slot: Slot::Voice(value as usize, field),
                    });
                }
                self.deps.insert(name.to_owned());
                return Ok(Value {
                    ty: Float,
                    rate: Rate::Block,
                    slot: Slot::Midi(value as usize + if name == "midiCC" { 128 } else { 0 }),
                });
            }
            return Err(at.error(
                "MIDI",
                "use a literal MIDI key, voice or controller number from 0 to 127",
            ));
        }
        if let Some(Binding::Stage(idx)) = self.globals.get(name).copied() {
            if self.spectral {
                return Err(at.error("SPECTRAL", "call spectral stages from process"));
            }
            arity(1)?;
            let signal = self.expr(&args[0])?;
            expect_type(&args[0].span, Float, signal.ty)?;
            self.deps.insert(name.to_owned());
            return Ok(self.def(Float, Rate::Channel, Op::Stage(idx, signal)));
        }
        if let Some(Binding::Impulse(index)) = self.globals.get(name).copied() {
            if self.pure || self.spectral {
                return Err(at.error("IMPULSE", "call an impulse response in process"));
            }
            arity(1)?;
            let x = self.expr(&args[0])?;
            expect_type(&args[0].span, Float, x.ty)?;
            self.deps.insert(name.to_owned());
            return Ok(self.def(Float, Rate::Channel, Op::Convolve(index, x)));
        }
        if let Some(Binding::Model(model, inputs)) = self.globals.get(name).copied() {
            arity(inputs)?;
            self.deps.insert(name.to_owned());
            let mut values = Vec::with_capacity(inputs);
            for arg in args {
                let value = self.expr(arg)?;
                expect_type(&arg.span, Float, value.ty)?;
                values.push(value);
            }
            return Ok(self.def(
                Float,
                Rate::Channel,
                Op::Infer {
                    model,
                    offset: 0,
                    args: values,
                },
            ));
        }
        let Some((op, n)) = builtin(name) else {
            let Some(Binding::Function(idx)) = self.globals.get(name).copied() else {
                return Err(self.unknown(name, at, true));
            };
            arity(self.functions[idx].args.len())?;
            if !self.spectral && !self.pure && self.functions[idx].uses_bins {
                return Err(at.error(
                    "SPECTRAL",
                    format!("'{name}' reads bins. Call it inside a spectral block."),
                ));
            }
            self.reads_other |= self.functions[idx].reads_other;
            self.deps.insert(name.to_owned());
            let mut values = Vec::with_capacity(args.len());
            let mut rate = if self.functions[idx].uses_bins || self.functions[idx].stateful {
                Rate::Channel
            } else {
                Rate::Block
            };
            for (i, arg) in args.iter().enumerate() {
                let v = self.expr(arg)?;
                expect_type(&arg.span, self.functions[idx].args[i], v.ty)?;
                rate = rate.max(v.rate);
                values.push(v);
            }
            return Ok(self.def(self.functions[idx].result, rate, Op::Call(idx, values)));
        };
        arity(n)?;
        if self.pure && op == "phasor" {
            return Err(at.error(
                "EFFECT",
                "'phasor' uses per-channel state and is unavailable in pure functions",
            ));
        }
        if op == "read" {
            let ExprKind::Var(buffer) = &args[0].kind else {
                return Err(args[0]
                    .span
                    .error("BUFFER", "expected a buffer name as the first argument"));
            };
            let id = self.buffer(buffer, &args[0].span)?;
            if !self.pure {
                self.deps.insert(buffer.clone());
            }
            let delay = self.expr(&args[1])?;
            expect_type(&args[1].span, Ms, delay.ty)?;
            return Ok(self.def(Float, Rate::Channel, Op::Read(id, delay)));
        }
        if op == "write" {
            return Err(at.error("EFFECT", "write is a statement, not a value"));
        }
        let values = args
            .iter()
            .map(|expr| self.expr(expr))
            .collect::<Result<Vec<_>>>()?;
        let rate = values.iter().map(|v| v.rate).max().unwrap_or(Rate::Block);
        let x = values[0].ty;
        let ty = match op {
            "phasor" => {
                expect_type(&args[0].span, Hz, x)?;
                let index = self.phases;
                self.phases += 1;
                // An oscillator whose frequency cannot depend on a channel
                // advances once per frame. Audio-rate FM still owns a distinct
                // accumulator per channel.
                let oscillator_rate = Rate::Frame.max(values[0].rate);
                return Ok(self.def(Float, oscillator_rate, Op::Phase(index, values[0])));
            }
            "gain" => {
                expect_type(&args[0].span, Db, x)?;
                Float
            }
            "abs" => numeric(at, x)?,
            "min" | "max" | "clamp" | "lerp" => {
                numeric(at, x)?;
                expect_type(&args[1].span, x, values[1].ty)?;
                if op == "clamp" {
                    expect_type(&args[2].span, x, values[2].ty)?;
                }
                if op == "lerp" {
                    expect_type(&args[2].span, Float, values[2].ty)?;
                }
                x
            }
            "select" => {
                expect_type(&args[0].span, Bool, x)?;
                expect_type(&args[2].span, values[1].ty, values[2].ty)?;
                values[1].ty
            }
            _ => {
                for (arg, v) in args.iter().zip(&values) {
                    expect_type(&arg.span, Float, v.ty)?;
                }
                Float
            }
        };
        Ok(self.def(ty, rate, Op::Math(op, values)))
    }
}
fn binary(at: &Span, op: &str, a: Type, b: Type) -> Result<(Type, f32)> {
    let raw = |ty| Ok((ty, 1.0));
    match op {
        "&&" | "||" => {
            expect_type(at, Bool, a)?;
            expect_type(at, Bool, b)?;
            raw(Bool)
        }
        "==" | "!=" => {
            expect_type(at, a, b)?;
            raw(Bool)
        }
        "<" | ">" | "<=" | ">=" => {
            numeric(at, a)?;
            expect_type(at, a, b)?;
            raw(Bool)
        }
        "+" | "-" | "%" => {
            numeric(at, a)?;
            expect_type(at, a, b)?;
            raw(a)
        }
        "*" | "/" => {
            numeric(at, a)?;
            numeric(at, b)?;
            match (op, a, b) {
                (_, _, Float) => raw(a),
                ("*", Float, _) => raw(b),
                ("*", Hz, Ms) | ("*", Ms, Hz) => Ok((Float, 0.001)),
                ("/", _, _) if a == b => raw(Float),
                ("/", Float, Hz) => Ok((Ms, 1000.0)),
                ("/", Float, Ms) => Ok((Hz, 1000.0)),
                _ => Err(at.error(
                    "UNIT_MISMATCH",
                    format!("unsupported operation {} {op} {}", a.label(), b.label()),
                )),
            }
        }
        _ => unreachable!("closed parser operator set"),
    }
}
