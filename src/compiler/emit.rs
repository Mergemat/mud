use super::ast::Type;
use super::ir::*;
use std::fmt::Write;

const PRELUDE: &str = include_str!("kernel.inc");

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
        Slot::Input => "in".into(),
        Slot::Other => "other".into(),
        Slot::Channel => "float(c)".into(),
        Slot::Param(i) => format!("p{i}"),
        Slot::State(i) => format!("s{i}[c]"),
        Slot::Argument(i) => format!("a{i}"),
        Slot::Temp(i) => format!("t{i}"),
        Slot::Output => "out".into(),
    }
}
fn guarded(v: Value) -> String {
    if v.ty == Type::Bool {
        var(v)
    } else {
        format!("clean({})", var(v))
    }
}
fn expression(op: &Op) -> String {
    match op {
        Op::Copy(v) => var(*v),
        Op::Unary(op, v) => format!("{}({})", op, var(*v)),
        Op::Binary(op, a, b, scale) => {
            let (l, r) = (var(*a), var(*b));
            if *op == "%" {
                format!("std::fmod({l}, {r})")
            } else if *scale == 1.0 {
                format!("{l} {op} {r}")
            } else {
                format!("({l} {op} {r}) * {scale:e}f")
            }
        }
        Op::Call(i, args) => format!(
            "fn{i}({})",
            args.iter().copied().map(var).collect::<Vec<_>>().join(", ")
        ),
        Op::Read(i, delay) => format!(
            "b{i}[c].read(double({}) * (double(sampleRate) * 0.001))",
            guarded(*delay)
        ),
        Op::Phase(i, hz) => {
            let channel = if hz.rate == Rate::Channel { "c" } else { "0" };
            format!("phase(ph{i}[{channel}], {})", var(*hz))
        }
        Op::Math(name, args) => {
            let arg = args.iter().copied().map(var).collect::<Vec<_>>();
            let a = &arg[0];
            match *name {
                "fract" => format!("{a} - std::floor({a})"),
                "gain" => format!("std::pow(10.0f, {a} * 0.05f)"),
                "select" => format!("{a} ? {} : {}", arg[1], arg[2]),
                "clamp" => format!("std::min(std::max({a}, {}), {})", arg[1], arg[2]),
                "lerp" => format!("{a} + ({} - {a}) * {}", arg[1], arg[2]),
                _ => format!("std::{name}({})", arg.join(", ")),
            }
        }
    }
}

fn instruction(out: &mut String, indent: &str, inst: &Inst) {
    let code = match inst {
        Inst::Def(v, op) => format!(
            "[[maybe_unused]] const {} {} = {};",
            ctype(v.ty),
            var(*v),
            expression(op)
        ),
        Inst::State(i, v) => format!("s{i}[c] = {};", guarded(*v)),
        Inst::Write(i, v) => format!("b{i}[c].write({});", guarded(*v)),
        Inst::Observe(i, v) => format!(
            "if constexpr (Trace) {{ if (tap == {i} && taps[c]) taps[c][frame] = {}; }}",
            guarded(*v)
        ),
        Inst::Return(v) => format!("return {};", var(*v)),
        Inst::Output(v) => format!("const float out = {};", guarded(*v)),
    };
    writeln!(out, "{indent}{code}").unwrap();
}

pub(super) fn kernel(p: &Program) -> String {
    let mut out = String::with_capacity(PRELUDE.len() + 4000 + p.body.len() * 100);
    out.push_str(PRELUDE);
    for (i, param) in p.params.iter().enumerate() {
        if param.smooth_ms > 0.0 {
            writeln!(out, "    Ramp ramp{i};").unwrap();
        }
    }
    for (i, state) in p.states.iter().enumerate() {
        writeln!(out, "    {} s{i}[2]{{}};", ctype(state.ty)).unwrap();
    }
    for i in 0..p.buffers.len() {
        writeln!(out, "    Delay b{i}[2];").unwrap();
    }
    for i in 0..p.phases {
        writeln!(out, "    double ph{i}[2]{{}};").unwrap();
    }
    for (i, f) in p.functions.iter().enumerate() {
        let args = f
            .args
            .iter()
            .enumerate()
            .map(|(j, ty)| format!("[[maybe_unused]] {} a{j}", ctype(*ty)))
            .collect::<Vec<_>>()
            .join(", ");
        writeln!(
            out,
            "    inline {} fn{i}({args}) const noexcept {{",
            ctype(f.result)
        )
        .unwrap();
        for inst in &f.body {
            instruction(&mut out, "        ", inst);
        }
        out.push_str("    }\n");
    }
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
        if param.smooth_ms == 0.0 {
            writeln!(out, "        [[maybe_unused]] const float p{i} = {target};").unwrap();
        } else {
            writeln!(out, "        ramp{i}.target({target});").unwrap();
        }
    }
    for inst in &p.body {
        if matches!(inst,Inst::Def(v,_) if v.rate == Rate::Block) {
            instruction(&mut out, "        ", inst);
        }
    }
    // A smoothed value changes only for the duration of a ramp. Calculate
    // control-only math once on stationary blocks, and once per changing
    // frame while moving. Keep the last result until the next target arrives.
    let ramps = p
        .params
        .iter()
        .enumerate()
        .filter(|(_, p)| p.smooth_ms > 0.0)
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    if !ramps.is_empty() {
        out.push_str("        int controlFrames = 1;\n");
        for i in &ramps {
            writeln!(
                out,
                "        controlFrames = std::max(controlFrames, ramp{i}.remaining);"
            )
            .unwrap();
            writeln!(out, "        [[maybe_unused]] float p{i}{{}};").unwrap();
        }
        for inst in &p.body {
            if let Inst::Def(v, _) = inst
                && v.rate == Rate::Control
            {
                writeln!(
                    out,
                    "        [[maybe_unused]] {} {}{{}};",
                    ctype(v.ty),
                    var(*v)
                )
                .unwrap();
            }
        }
    }
    out.push_str("        for (int frame = 0; frame < frames; ++frame) {\n");
    if !ramps.is_empty() {
        out.push_str("            if (frame < controlFrames) {\n");
        for i in &ramps {
            writeln!(out, "                p{i} = ramp{i}.advance();").unwrap();
        }
        for inst in &p.body {
            if let Inst::Def(v, op) = inst
                && v.rate == Rate::Control
            {
                writeln!(out, "                {} = {};", var(*v), expression(op)).unwrap();
            }
        }
        out.push_str("            }\n");
    }
    for inst in &p.body {
        if matches!(inst,Inst::Def(v,_) if v.rate == Rate::Frame) {
            instruction(&mut out, "            ", inst);
        }
    }
    out.push_str(
        r#"            const float x[2] = {left[frame], Stereo ? right[frame] : left[frame]};
            for (int c = 0; c < (Stereo ? 2 : 1); ++c) {
                [[maybe_unused]] const float in = x[c], other = x[1-c];
"#,
    );
    for inst in &p.body {
        match inst {
            Inst::Def(v, _) if v.rate != Rate::Channel => continue,
            _ => instruction(&mut out, "                ", inst),
        }
    }
    out.push_str(r#"                audio[c][frame] = out;
            }
        }
    }

public:
    void prepare(double rate) {
        ready = false;
        sampleRate = static_cast<float>(std::isfinite(rate) && rate >= 1.0 && rate <= 768000.0 ? rate : 48000.0);
"#);
    for (i, duration) in p.buffers.iter().enumerate() {
        writeln!(
            out,
            "        for (auto& line : b{i}) line.prepare({duration:e}f, sampleRate);"
        )
        .unwrap();
    }
    out.push_str("        reset();\n        ready = true;\n    }\n    void reset() noexcept {\n        faults = 0;\n");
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
    for (i, state) in p.states.iter().enumerate() {
        writeln!(
            out,
            "        s{i}[0] = s{i}[1] = {};",
            literal(state.ty, state.value)
        )
        .unwrap();
    }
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
    if !p.observations.is_empty() {
        writeln!(
            out,
            "        if (tap >= 0 && tap < {} && (tapL || tapR)) {{",
            p.observations.len()
        )
        .unwrap();
        out.push_str(r#"            if (right) render<true, true>(left, right, frames, params, tapL, tapR, tap);
            else render<false, true>(left, nullptr, frames, params, tapL, nullptr, tap);
            return;
        }
"#);
    }
    out.push_str(
        r#"        if (right) render<true, false>(left, right, frames, params, tapL, tapR, tap);
        else render<false, false>(left, nullptr, frames, params, tapL, nullptr, tap);
    }
};
} // namespace wave
"#,
    );
    out
}
