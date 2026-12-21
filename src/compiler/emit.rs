use super::ast::Type;
use super::ir::*;
use std::fmt::Write;

mod controls;
mod convolution;
mod idle;
mod inference;
mod linked;
pub(super) use linked::{eligible as linked_mask, sharing, whole_reduction};
mod primitives;
mod quality;
mod quiet;
mod stages;

const PRELUDE: &str = concat!(
    include_str!("kernel.inc"),
    include_str!("context.inc"),
    "\n",
    include_str!("sample.inc")
);

fn ctype(t: Type) -> &'static str {
    if t == Type::Bool { "bool" } else { "float" }
}
fn literal(ty: Type, x: f32) -> String {
    if ty == Type::Bool {
        (x != 0.0).to_string()
    } else {
        format!("{x:e}f")
    }
}
fn var(v: Value) -> String {
    match v.slot {
        Slot::Constant(x) => literal(v.ty, x),
        Slot::SampleRate => "sampleRate".into(),
        Slot::Tempo => "tempoBpm".into(),
        Slot::Beat => "(60000.0f / tempoBpm)".into(),
        Slot::HasTempo => "hasHostTempo".into(),
        Slot::Input => "in".into(),
        Slot::Other => "other".into(),
        Slot::Side(i, other) => format!("sideInput[{i}][{}]", if other { "1-c" } else { "c" }),
        Slot::Voice(i, field) => {
            let voice = format!("notes.slots[{i}]");
            let group = format!("NoteBank::channel({voice}.id)");
            match field {
                "midiVelocity" => format!("{voice}.velocity"),
                "midiKey" => format!("float(NoteBank::key({voice}.id))"),
                "midiChannel" => format!("float(1+{group})"),
                "midiBend" => format!("notes.channels[{group}].bend"),
                "midiSlide" => format!("notes.channels[{group}].slide"),
                "midiPressure" => format!("notes.channels[{group}].pressure"),
                "midiPolyPressure" => format!("notes.keys[{voice}.id].pressure"),
                _ => unreachable!(),
            }
        }
        Slot::Transport(expr) => format!("({expr})"),
        Slot::Midi(i) => format!("midi.merged[{i}]"),
        Slot::Channel => "float(c)".into(),
        Slot::Param(i) => format!("p{i}"),
        Slot::State(i) => format!("s{i}[c]"),
        Slot::Argument(i) => format!("a{i}"),
        Slot::Temp(i) => format!("t{i}"),
        Slot::Output => "out".into(),
        Slot::Spectral(raw) => format!("({raw})"),
    }
}
fn guarded(v: Value) -> String {
    if v.ty == Type::Bool {
        var(v)
    } else {
        format!("clean({})", var(v))
    }
}
fn expression(op: &Op, program: &Program) -> String {
    match op {
        Op::Stage(..) => unreachable!("stages consume a complete frame"),
        Op::Align(i, v) => format!("align{i}[c].step({})", guarded(*v)),
        Op::Copy(v) => var(*v),
        Op::Unary(op, v) => format!("{}({})", op, var(*v)),
        Op::Binary(op, a, b, scale) => {
            let (l, r) = (var(*a), var(*b));
            if *op == "%" {
                format!("std::fmod({l}, {r})")
            } else if *scale == 1.0 {
                format!("{l} {op} {r}")
            } else if *op == "*" {
                // Hz × ms (either order). Round once after unit conversion.
                // A float 0.001 multiplier turns 48 kHz × 1 ms into >48 samples.
                debug_assert_eq!(*scale, 0.001);
                format!("float((double({l}) * double({r})) / 1000.0)")
            } else {
                // Float / Hz -> ms or Float / ms -> Hz.
                debug_assert_eq!((*op, *scale), ("/", 1000.0));
                format!("float((double({l}) * 1000.0) / double({r}))")
            }
        }
        Op::Infer {
            model,
            offset,
            args,
        } => {
            let mut values = Vec::new();
            if program.models[*model].info.state != 0 {
                values.push(format!("hidden[c] + {offset}"));
            }
            values.extend(args.iter().copied().map(var));
            format!("infer{model}({})", values.join(", "))
        }
        Op::Call(i, args) => {
            let mut values = args.iter().copied().map(var).collect::<Vec<_>>();
            // A helper may read the transport several calls below the bin
            // loop, or run in both block and bin contexts. Pass the clock
            // in scope instead of consulting a later callback's transport.
            if program.spread {
                values.extend(["tempoBpm".into(), "hasHostTempo".into()]);
            }
            if program.functions[*i].uses_bins {
                values.extend([
                    "k".into(),
                    "c".into(),
                    "oppositeIndex".into(),
                    "shared".into(),
                ]);
            }
            format!("fn{i}({})", values.join(", "))
        }
        Op::BinRead(field, index, mode) => {
            let (component, which) = if let Some(f) = field.strip_prefix("other_") {
                (f, "oppositeIndex")
            } else {
                (*field, "c")
            };
            let whole = matches!(mode, BinIndex::Whole);
            format!(
                "sp.read<&Spectral::Bin::{component}, {whole}>({}, {which}, faults, shared)",
                var(*index)
            )
        }
        Op::Convolve(..) => unreachable!("convolution owns a call-site history"),
        Op::Read(i, delay) => format!(
            "b{i}[c].read(double({}) * (double(sampleRate) * 0.001))",
            guarded(*delay)
        ),
        Op::Phase(i, hz) => {
            let channel = if hz.rate == Rate::Channel { "c" } else { "0" };
            format!("phase(ph{i}[{channel}], {})", var(*hz))
        }
        Op::Math(op @ ("saw" | "square"), a) => format!(
            "blepOsc({}, {}, {})",
            var(a[0]),
            guarded(a[1]),
            *op == "square"
        ),
        Op::Math(op @ ("svfK" | "svfG" | "timeCoefficient"), a) => {
            format!("{op}({})", guarded(a[0]))
        }
        Op::Math("compressorGain", a) => format!(
            "compressorGain({}, {}, {})",
            var(a[0]),
            guarded(a[1]),
            guarded(a[2])
        ),
        Op::Math("pitchHz", a) => format!(
            "tracker[c].push({}, {}, {})",
            guarded(a[0]),
            guarded(a[1]),
            guarded(a[2])
        ),
        Op::Math("pitchConfidence", _) => "tracker[c].confidence".into(),
        Op::Math("zoneAt", a) => format!(
            "zoneAt(c, {}, {}, {})",
            guarded(a[0]),
            guarded(a[1]),
            guarded(a[2])
        ),
        Op::Math("sampleVoice", a) => {
            format!("sampleVoice(c, {}, {})", guarded(a[0]), guarded(a[1]))
        }
        Op::Math("sampleRoot", a) => format!("float(zone({}).root)", guarded(a[0])),
        Op::Math("zoneDuration", a) => format!("zone({}).duration()", guarded(a[0])),
        Op::Math("sampleDuration", _) => "sampleDurationMs".into(),
        Op::Math("sampleAt", _) => unreachable!("sample reads own a head"),
        Op::Math(name, args) => {
            let arg = args.iter().copied().map(var).collect::<Vec<_>>();
            let a = &arg[0];
            match *name {
                "nearestNote" => format!("nearestNote({})", arg.join(", ")),
                "fract" => format!("{a} - std::floor({a})"),
                // Outside the active band a spectral mask often has exactly
                // zero dB of cut. Both signs of zero map to unity.
                "gain" if program.fft_size != 0 => {
                    format!("{a} == 0.f ? 1.f : std::pow(10.0f, {a} * 0.05f)")
                }
                "gain" => format!("std::pow(10.0f, {a} * 0.05f)"),
                "select" => format!("{a} ? {} : {}", arg[1], arg[2]),
                "clamp" => format!("std::min(std::max({a}, {}), {})", arg[1], arg[2]),
                "lerp" => format!("{a} + ({} - {a}) * {}", arg[1], arg[2]),
                _ => format!("std::{name}({})", arg.join(", ")),
            }
        }
    }
}

fn auto_readers(p: &Program) -> impl Iterator<Item = String> + '_ {
    p.body.iter().filter_map(|i| match i {
        Inst::Def(v, Op::Math("sampleAt", _)) => Some(var(*v)),
        _ => None,
    })
}

fn advance_head(out: &mut String, indent: &str, v: Value, args: &[Value]) {
    let speed = args
        .get(1)
        .map(|s| {
            format!(
                ", std::abs(double({}))*samplesPerMs*1000./sampleRate",
                guarded(*s)
            )
        })
        .unwrap_or_default();
    writeln!(
        out,
        "{indent}read{}[c].advance({}*samplesPerMs{speed});",
        var(v),
        guarded(args[0])
    )
    .unwrap();
}

fn instruction(out: &mut String, indent: &str, inst: &Inst, program: &Program) {
    let code = match inst {
        Inst::Def(v, Op::Convolve(_, x)) => format!(
            "[[maybe_unused]] const float {0} = clean(conv{0}[c].step({1}));",
            var(*v),
            guarded(*x)
        ),
        Inst::Def(v, Op::Math("sampleAt", args)) => {
            advance_head(out, indent, *v, args);
            format!(
                "[[maybe_unused]] const float {0} = interpolate(c,read{0}[c]);",
                var(*v)
            )
        }
        Inst::Def(v, Op::Math(op, args)) if primitives::site(op).is_some() => {
            primitives::instruction(*v, op, args)
        }
        Inst::Def(v, op) => format!(
            "[[maybe_unused]] const {} {} = {};",
            ctype(v.ty),
            var(*v),
            expression(op, program)
        ),
        Inst::State(i, v) => format!("s{i}[c] = {};", guarded(*v)),
        Inst::Write(i, v) => format!("b{i}[c].write({});", guarded(*v)),
        Inst::Send(i, note, args) => {
            let factor = if program.dynamic() {
                "factor".to_owned()
            } else {
                program.oversample.to_string()
            };
            format!(
                "if (c==0 && events && frame%{factor}==0) events->send(frame/{factor},{i},{note},{},{},{});",
                guarded(args[0]),
                guarded(args[1]),
                guarded(args[2])
            )
        }
        Inst::Observe(i, v) => {
            // Capture the last left-channel sample of the active voice.
            // Audio trace routing and scalar publication are independent.
            let mut code = format!(
                "if constexpr (Trace) {{ if (tap == {i} && taps[c]) taps[c][frame] = {}; }}",
                guarded(*v)
            );
            if let Some(bus) = program.stems.iter().position(|j| j == i) {
                write!(
                    code,
                    " if (stems[{bus}][c]) stems[{bus}][c][frame] = {};",
                    guarded(*v)
                )
                .unwrap();
            }
            if let Some(slot) = program.published.iter().position(|index| index == i) {
                write!(
                    code,
                    " if (c == 0 && frame == frames - 1) published[{slot}] = {};",
                    var(*v)
                )
                .unwrap();
            }
            code
        }
        Inst::Return(v) => format!("return {};", var(*v)),
        Inst::Output(v) => format!("const float out = {};", guarded(*v)),
        Inst::BinOutput("mask", v) => format!(
            "const float factor = {}; changed[c] = {{clean(current.r * factor), clean(current.i * factor)}};",
            guarded(*v)
        ),
        Inst::BinOutput(field, v) => format!("changed[c].{field} = {};", guarded(*v)),
    };
    writeln!(out, "{indent}{code}").unwrap();
}

// Capture the exact input-hop values. Parameter ramps and tempo can change
// between slices. Capturing control-rate temporaries also avoids recomputing
// the user's expressions in each slice. Per-bin state is private to a bin.
fn hop_values(p: &Program) -> Vec<(&'static str, String)> {
    let mut values = vec![
        ("bool", "stereo".into()),
        ("float", "tempoBpm".into()),
        ("bool", "hasHostTempo".into()),
    ];
    values.extend((0..p.params.len()).map(|i| ("float", format!("p{i}"))));
    for inst in &p.body {
        if let Inst::Def(v, _) = inst
            && v.rate != Rate::Channel
        {
            values.push((ctype(v.ty), var(*v)));
        }
    }
    values
}

fn spread_stage(out: &mut String, p: &Program, linked: bool, hop: &str) -> Vec<String> {
    let mut names = hop_values(p)
        .into_iter()
        .map(|(_, name)| name)
        .collect::<Vec<_>>();
    names[0] = "Stereo".into();
    // The overlap ring keeps running as usual. Adding at the cursor of the
    // final slice shifts every contribution by the same number of samples.
    out.push_str(
        r#"            const int spacing = sp.spacing;
            const int position = sp.cursor & (sp.hop - 1);
            if (position & (spacing - 1)) continue;
            const int stage = spacing ? position / spacing : 0;
            if (stage == 0) {
"#,
    );
    out.push_str(hop);
    writeln!(out, "                pending = {{{}}};", names.join(", ")).unwrap();
    out.push_str(
        r#"                active = true;
            }
            if (!active) continue;
            if (stage < sp.firstBinStage) {
                sp.forwardSlice(stage);
"#,
    );
    if linked {
        out.push_str("                if (!spacing || stage + 1 == sp.firstBinStage) forwardMask(pending.stereo);\n");
    }
    out.push_str("                if (spacing) continue;\n            }\n");
    if !p.bells() {
        out.push_str(
            r#"            if (spacing && stage >= sp.inverseStage) {
                sp.inverseSlice(stage);
                if (stage == sp.slices) active = false;
                continue;
            }
"#,
        );
    }
    out.push_str(
        r#"            const int binStages = sp.inverseStage - sp.firstBinStage;
            const int slice = stage - sp.firstBinStage;
            const int firstBin = spacing ? slice * sp.bins / binStages : 0;
            const int endBin = spacing ? (slice + 1) * sp.bins / binStages : sp.bins;
"#,
    );
    names[0] = "stereo".into();
    names
}

fn spectral_storage(out: &mut String, p: &Program, linked: bool, rates: &[usize]) {
    out.push_str("    struct BinState {\n");
    for (i, state) in p.states.iter().enumerate() {
        let initial = literal(state.ty, state.value);
        writeln!(
            out,
            "        {} s{i}[2]{{{initial},{initial}}};",
            ctype(state.ty)
        )
        .unwrap();
    }
    out.push_str("    };\n");
    let window = p.spectrum.as_ref().unwrap();
    let sizes = window
        .size
        .choices
        .iter()
        .flat_map(|n| rates.iter().map(move |f| n * f))
        .collect::<std::collections::BTreeSet<_>>();
    let uses_phase =
        |v: &Value| matches!(v.slot,Slot::Spectral(s) if s.starts_with("sp.phaseStep("));
    let phase = p
        .body
        .iter()
        .chain(p.functions.iter().flat_map(|f| &f.body))
        .any(|i| match i {
            Inst::Def(_, op) => operands(op).any(uses_phase),
            Inst::State(_, v) | Inst::Return(v) | Inst::BinOutput(_, v) => uses_phase(v),
            _ => false,
        });
    let reduction = if linked {
        linked::whole_reduction(p)
    } else {
        0
    };
    out.push_str(include_str!("spectral.inc"));
    write!(
        out,
        "    using Bank = TransformBank<{phase}, {reduction}, {}",
        p.window_delay() * rates.last().unwrap()
    )
    .unwrap();
    for n in sizes {
        write!(out, ", {n}").unwrap();
    }
    out.push_str(">;\n");
    if p.bells() {
        out.push_str(include_str!("bells.inc"));
    } else {
        out.push_str("    using Spectral = Bank;\n");
    }
    out.push_str("    Spectral sp;\n");
    if linked {
        out.push_str(linked::GUARD);
    }
    if p.spread {
        out.push_str("    bool active = false;\n    struct Hop {\n");
        for (ty, name) in hop_values(p) {
            writeln!(out, "        {ty} {name};").unwrap();
        }
        out.push_str("    } pending{};\n");
    }
}

fn functions(out: &mut String, p: &Program) {
    for (i, f) in p.functions.iter().enumerate() {
        if f.stateful || (f.uses_bins && p.spectrum.is_none()) {
            continue;
        }
        let mut args = f
            .args
            .iter()
            .enumerate()
            .map(|(j, ty)| format!("[[maybe_unused]] {} a{j}", ctype(*ty)))
            .collect::<Vec<_>>();
        if p.spread {
            args.extend([
                "[[maybe_unused]] float tempoBpm".into(),
                "[[maybe_unused]] bool hasHostTempo".into(),
            ]);
        }
        if f.uses_bins {
            args.extend(["int k".into(), "int c".into(), "int oppositeIndex".into()]);
            args.push("[[maybe_unused]] bool shared".into());
        }
        let qualifier = if f.uses_bins { "" } else { "const " };
        writeln!(
            out,
            "    inline {} fn{i}({}) {qualifier}noexcept {{",
            ctype(f.result),
            args.join(", ")
        )
        .unwrap();
        if f.uses_bins {
            spectral_grid(out);
            out.push_str(
                r#"        [[maybe_unused]] const auto& current = sp.source[k].channel[c];
        [[maybe_unused]] const auto& opposite = sp.source[k].channel[oppositeIndex];
"#,
            );
        }
        for inst in &f.body {
            instruction(out, "        ", inst, p);
        }
        out.push_str("    }\n");
    }
}

fn spectral_grid(out: &mut String) {
    out.push_str(
        r#"        [[maybe_unused]] const float resolution = sampleRate / float(sp.n);
        [[maybe_unused]] const float hopMs = float(sp.hop) * 1000.0f / sampleRate;
"#,
    );
}

fn spectral_frame(out: &mut String, p: &Program, linked: bool, controls: &str, hop: &str) {
    out.push_str(
        r#"            const float dryL = clean(left[frame]);
            const auto result = sp.advance(dryL, Stereo ? clean(right[frame]) : dryL);
            audio[0][frame] = clean(result.r);
            if constexpr (Stereo) audio[1][frame] = clean(result.i);
"#,
    );
    out.push_str(controls);
    let forward = if linked {
        "sp.forward(); forwardMask(Stereo);"
    } else {
        "sp.forward();"
    };
    let captured = if p.spread {
        Some(spread_stage(out, p, linked, hop))
    } else {
        writeln!(
            out,
            "            if (!sp.due()) continue;\n{hop}            sp.beginForward(); {forward}"
        )
        .unwrap();
        out.push_str(
            r#"            constexpr bool stereo = Stereo;
            const int firstBin = 0, endBin = sp.bins;
"#,
        );
        None
    };
    // The guard applies to the entire slice. Specialize the shared loop
    // so the inner detector has one fixed channel and no per-bin dispatch.
    if linked {
        out.push_str(
            "            const auto runBins = [&](auto mode) {\n                constexpr bool shared = decltype(mode)::value;\n",
        );
    } else {
        out.push_str("            [[maybe_unused]] constexpr bool shared = false;\n");
    }
    // Snapshot once per slice, inside the lambda. C++17 lambdas cannot
    // capture structured bindings from the surrounding function.
    if let Some(names) = captured {
        writeln!(
            out,
            "            [[maybe_unused]] const auto [{}] = pending;",
            names.join(", ")
        )
        .unwrap();
    }
    out.push_str("            for (int k = firstBin; k < endBin; ++k) {\n");
    if linked && let Some(guard) = quiet::guard(p) {
        out.push_str(&guard);
    }
    if p.bells() {
        out.push_str("                Spectral::Bell changed[2] {};\n                changed[0].hz = changed[1].hz = float(k)*resolution;\n");
    } else {
        out.push_str("                Spectral::Pair changed[2] {};\n");
    }
    if linked {
        out.push_str(
            r#"                bool silent = false;
                for (int c = 0; c < (stereo && !shared ? 2 : 1); ++c) {
                    const auto before = faults;
"#,
        );
    } else {
        out.push_str("                for (int c = 0; c < (stereo ? 2 : 1); ++c) {\n");
    }
    out.push_str(
        r#"                    const int oppositeIndex = stereo ? 1 - c : 0;
                    [[maybe_unused]] const auto& current = sp.source[k].channel[c];
                    [[maybe_unused]] const auto& opposite = sp.source[k].channel[oppositeIndex];
"#,
    );
    for i in 0..p.states.len() {
        writeln!(
            out,
            "                    [[maybe_unused]] auto& s{i} = sp.states[k].s{i};"
        )
        .unwrap();
    }
    for inst in &p.body {
        match inst {
            Inst::Def(v, _) if v.rate != Rate::Channel => continue,
            Inst::BinOutput("mask", v) if linked => linked::mask(out, *v, p.states.len()),
            _ => instruction(out, "                    ", inst, p),
        }
    }
    out.push_str("                }\n");
    if p.bells() {
        out.push_str("                sp.offer(changed, stereo, resolution);\n            }\n");
        if p.spread {
            out.push_str(
                "            if (endBin == sp.bins) { sp.commit(sampleRate); active = false; }\n",
            );
        } else {
            out.push_str("            sp.commit(sampleRate);\n");
        }
        return;
    }
    if linked {
        out.push_str("                if (silent) continue;\n");
    }
    out.push_str("                sp.pack(k, changed[0], changed[1]);\n            }\n");
    if linked {
        out.push_str(
            "            };\n            if (sp.linkedMask) runBins(std::true_type{}); else runBins(std::false_type{});\n",
        );
    }
    if p.spread {
        out.push_str(
            "            if (!spacing) { sp.beginInverse(); sp.inverse(); active = false; }\n",
        );
    } else {
        out.push_str("            sp.beginInverse(); sp.inverse();\n");
    }
}
pub(super) fn kernel(p: &Program) -> String {
    let linked = linked::eligible(p);
    let mut out = String::with_capacity(PRELUDE.len() + 4000 + p.body.len() * 100);
    let dynamic = p.dynamic();
    let has_sample = p.uses_sample();
    if has_sample {
        out.push_str("#define MUD_SAMPLE_INPUT 1\n");
    }
    if p.sidechains > 0 {
        writeln!(out, "#define MUD_AUX_INPUT {}", p.sidechains).unwrap();
    }
    if p.midi {
        out.push_str("#define MUD_MIDI_INPUT 1\n");
    }
    if dynamic {
        out.push_str(&PRELUDE.replace("struct Kernel final", "struct Voice final"));
    } else {
        out.push_str(PRELUDE);
    }
    writeln!(
        out,
        "public:\n    static constexpr int latencySamples = {};
    static constexpr int expansionAt(double hz) noexcept {{
        return std::min({}, hz > 100000 ? 4 : hz > 50000 ? 2 : 1);
    }}
    static constexpr int latencyAt(double hz) noexcept {{
        return {} + {} * expansionAt(hz);
    }}
private:
    int expansion = 1;",
        p.latency_samples(),
        p.expansion_limit(),
        p.fixed_latency(),
        p.window_delay() + p.path_latency
    )
    .unwrap();
    if !p.published.is_empty() {
        writeln!(out,"    float published[{}] {{}};\npublic:\n    float observation(int i) const noexcept {{ return published[i]; }}\nprivate:",p.published.len()).unwrap();
    }
    let pitch = p
        .body
        .iter()
        .any(|i| matches!(i, Inst::Def(_, Op::Math("pitchHz", _))));
    if pitch {
        out.push_str(include_str!("pitch.inc"));
    }
    if p.body
        .iter()
        .chain(p.functions.iter().flat_map(|f| &f.body))
        .any(|i| matches!(i, Inst::Def(_, Op::Math("nearestNote", _))))
    {
        out.push_str(include_str!("notes.inc"));
    }
    convolution::members(&mut out, p);
    primitives::members(&mut out, p);
    inference::emit(&mut out, p);
    if p.sends > 0 {
        writeln!(out, "#define MUD_MIDI_SENDS {}\npublic:", p.sends).unwrap();
        out.push_str(include_str!("midi_output.inc"));
        out.push_str("    MidiOutput* events=nullptr;\nprivate:\n");
    }
    if p.voices > 0 {
        writeln!(out, "#define MUD_VOICE_COUNT {}\npublic:", p.voices).unwrap();
        out.push_str(include_str!("voices.inc"));
    }
    if p.midi || p.sidechains > 0 || has_sample || p.uses_bank() {
        out.push_str(include_str!("inputs.inc"));
    }
    if has_sample || p.uses_bank() {
        // Generate once at compile time, including a guard point for interpolation.
        out.push_str("    inline static constexpr float sincTable[] = {1.f,");
        for i in 1..=16 * 128 {
            let angle = std::f64::consts::PI * f64::from(i) / 128.0;
            let window = 0.42 + 0.5 * (angle / 16.).cos() + 0.08 * (angle / 8.).cos();
            write!(out, "{:e}f,", (window * angle.sin() / angle) as f32).unwrap();
        }
        out.push_str("0.f};\n");
        for reader in auto_readers(p) {
            writeln!(out, "    SampleHead read{reader}[2];").unwrap();
        }
    }
    for (i, param) in p.params.iter().enumerate() {
        if param.smooth_ms > 0.0 {
            writeln!(out, "    Ramp ramp{i};").unwrap();
        }
    }
    if p.fft_size != 0 {
        spectral_storage(&mut out, p, linked, &p.factors());
    } else {
        for (i, state) in p.states.iter().enumerate() {
            writeln!(out, "    {} s{i}[2]{{}};", ctype(state.ty)).unwrap();
        }
    }
    for i in 0..p.buffers.len() {
        writeln!(out, "    Delay b{i}[2];").unwrap();
    }
    for i in 0..p.phases {
        writeln!(out, "    double ph{i}[2]{{}};").unwrap();
    }
    functions(&mut out, p);
    stages::members(&mut out, p);
    out.push_str(
        r#"
    template<bool Stereo, bool Trace>
    void render(float* left, float* right, int frames, [[maybe_unused]] const float* params,
                float* tapL, float* tapR, [[maybe_unused]] int tap) noexcept {
        float* const audio[2] = {left, right};
        [[maybe_unused]] float* const taps[2] = {tapL, tapR};
"#,
    );
    for (i, param) in p.params.iter().enumerate() {
        let target = format!(
            "parameter(params ? params[{i}] : {0:e}f, {1:e}f, {2:e}f, {0:e}f)",
            param.default, param.min, param.max
        );
        let target = if p.settings.contains_key(&i) {
            format!("float(mode.q{i})")
        } else {
            quality::snapped(param, target)
        };
        if param.smooth_ms == 0.0 {
            writeln!(out, "        [[maybe_unused]] const float p{i} = {target};").unwrap();
        } else {
            writeln!(out, "        ramp{i}.target({target});").unwrap();
        }
    }
    if p.spectrum.is_some() {
        spectral_grid(&mut out);
    }
    for inst in &p.body {
        if matches!(inst,Inst::Def(v,_) if v.rate == Rate::Block) {
            instruction(&mut out, "        ", inst, p);
        }
    }
    stages::begin(&mut out, p);
    let controls = controls::schedule(&mut out, p);
    out.push_str("        for (int frame = 0; frame < frames; ++frame) {\n");
    if p.fft_size > 0 {
        spectral_frame(&mut out, p, linked, &controls, "");
    } else {
        out.push_str(&controls);
        for inst in &p.body {
            if matches!(inst,Inst::Def(v,_) if v.rate == Rate::Frame) {
                instruction(&mut out, "            ", inst, p);
            }
        }
        stages::frame(&mut out, p);
    }
    out.push_str("        }\n");
    stages::finish(&mut out, p);
    if p.sends > 0 {
        let factor = if dynamic {
            "factor".to_owned()
        } else {
            p.oversample.to_string()
        };
        writeln!(out, "        if (events) events->cursor+=frames/{factor};").unwrap();
    }
    if p.fft_size == 0 {
        out.push_str("        transport.elapsed+=frames;\n");
    }
    out.push_str("    }\n\n");
    let maximum = *p.factors().last().unwrap();
    if maximum > 1 {
        writeln!(out, "    static constexpr int osFactor = {maximum};").unwrap();
        out.push_str(include_str!("oversample.inc"));
    }
    out.push_str("public:\n");
    if !p.stems.is_empty() {
        writeln!(out, "    float* stems[{}][2] {{}};", p.stems.len()).unwrap();
    }
    out.push_str("    void allocate(double hz) {\n        expansion = expansionAt(hz);\n");
    if p.fft_size > 0 {
        out.push_str("        sp.prepare(expansion);\n");
    }
    stages::prepare(&mut out, p);
    out.push_str("    }\n");
    if dynamic {
        quality::voice(&mut out, p);
        let factor = p
            .selector
            .map(|i| format!("mode.q{i}"))
            .unwrap_or_else(|| p.oversample.to_string());
        writeln!(out,"    void start(double rate, Quality selected) noexcept {{\n        mode = selected; factor = {factor};").unwrap();
    } else {
        out.push_str("    void prepare(double rate) {\n        allocate(rate);");
    }
    out.push_str(r#"
        ready = false;
        sampleRate = static_cast<float>(std::isfinite(rate) && rate >= 1.0 && rate <= 768000.0 ? rate : 48000.0);
"#);
    if dynamic {
        out.push_str("        sampleRate *= factor;\n");
    } else if p.oversample > 1 {
        out.push_str("        sampleRate *= osFactor;\n");
    }
    stages::configure(&mut out, p);
    convolution::prepare(&mut out, p);
    for (i, duration) in p.buffers.iter().enumerate() {
        writeln!(
            out,
            "        for (auto& line : b{i}) line.prepare({duration:e}f, sampleRate);"
        )
        .unwrap();
    }
    out.push_str("        reset();\n        ready = true;\n    }\n    void reset() noexcept {\n        transport = {};\n        faults = 0;\n");
    if pitch {
        out.push_str("        for (auto& t:tracker) t.reset(sampleRate);\n");
    }
    for (i, param) in p.params.iter().enumerate() {
        if param.smooth_ms > 0.0 {
            writeln!(
                out,
                "        ramp{i}.reset({:e}f, sampleRate);",
                param.smooth_ms
            )
            .unwrap();
        }
    }
    if p.hidden > 0 {
        out.push_str("        std::memset(hidden, 0, sizeof(hidden));\n");
    }
    if p.voices > 0 {
        out.push_str("        notes.reset();\n");
    }
    if p.midi {
        out.push_str("        midi = {};\n");
    }
    if p.sidechains > 0 {
        out.push_str("        for (auto& channel : side) channel=nullptr;\n");
    }
    if !p.stems.is_empty() {
        out.push_str("        for (auto& bus : stems) bus[0] = bus[1] = nullptr;\n");
    }
    if maximum > 1 {
        out.push_str("        resetResampling();\n");
    }
    if p.fft_size > 0 {
        out.push_str("        sp.reset();\n");
        if p.spread {
            out.push_str("        active = false;\n");
        }
    } else {
        for (i, state) in p.states.iter().enumerate() {
            writeln!(
                out,
                "        s{i}[0] = s{i}[1] = {};",
                literal(state.ty, state.value)
            )
            .unwrap();
        }
    }
    for reader in auto_readers(p) {
        writeln!(out, "        read{reader}[0] = read{reader}[1] = {{}};").unwrap();
    }
    for (_, id) in primitives::sites(p) {
        writeln!(out, "        hist{id}[0] = hist{id}[1] = {{}};").unwrap();
    }
    stages::reset(&mut out, p);
    convolution::reset(&mut out, p);
    for i in 0..p.buffers.len() {
        writeln!(out, "        for (auto& line : b{i}) line.reset();").unwrap();
    }
    for i in 0..p.phases {
        writeln!(out, "        ph{i}[0] = ph{i}[1] = 0.0;").unwrap();
    }
    out.push_str(
        r#"    }
    void process(float* left, float* right, int frames, const float* params,
                 float* tapL = nullptr, float* tapR = nullptr, int tap = -1) noexcept {
        if (!ready || !left || frames <= 0) return;
"#,
    );
    let render = if dynamic {
        "dispatch"
    } else if p.oversample > 1 {
        "oversampled"
    } else {
        "render"
    };
    if !p.observations.is_empty() {
        writeln!(
            out,
            "        if (tap >= 0 && tap < {} && (tapL || tapR)) {{",
            p.observations.len()
        )
        .unwrap();
        writeln!(out, r#"            if (right) {render}<true, true>(left, right, frames, params, tapL, tapR, tap);
            else {render}<false, true>(left, nullptr, frames, params, tapL, nullptr, tap);
            return;
        }}"#).unwrap();
    }
    writeln!(
        out,
        r#"        if (right) {render}<true, false>(left, right, frames, params, tapL, tapR, tap);
        else {render}<false, false>(left, nullptr, frames, params, tapL, nullptr, tap);
    }}
}};"#,
    )
    .unwrap();
    if dynamic {
        quality::wrapper(&mut out, p);
    }
    if p.sends > 0 {
        out.push_str("#undef MUD_MIDI_SENDS\n#define MUD_HAS_MIDI_OUTPUT 1\n");
    }
    out.push_str("} // namespace mud\n");
    if !p.published.is_empty() {
        writeln!(out, "#define MUD_OBSERVATIONS {}", p.published.len()).unwrap();
    }
    if p.sidechains > 0 {
        out.push_str("#undef MUD_AUX_INPUT\n");
        if p.sidechains > 1 {
            writeln!(out, "#define MUD_MULTI_AUX {}", p.sidechains).unwrap();
        }
    }
    if has_sample {
        out.push_str("#undef MUD_SAMPLE_INPUT\n");
    }
    if p.voices > 0 {
        out.push_str("#undef MUD_VOICE_COUNT\n");
        let expression = |v: &Value| {
            matches!(
                v.slot,
                Slot::Voice(_, "midiBend" | "midiSlide" | "midiPressure")
            )
        };
        if p.body.iter().any(|inst| match inst {
            Inst::Def(_, op) => operands(op).any(expression),
            Inst::Send(_, _, args) => args.iter().any(expression),
            Inst::Observe(_, v) | Inst::State(_, v) | Inst::Write(_, v) | Inst::Output(v) => {
                expression(v)
            }
            _ => false,
        }) {
            out.push_str("#define MUD_MPE 1\n");
        }
    }
    if p.midi {
        out.push_str("#undef MUD_MIDI_INPUT\n");
    }
    out
}
