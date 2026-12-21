//! A spectral call is a stereo barrier. Finish the upstream expression on
//! both channels, step one streaming transform, then resume sample code.
//! Only values used across a barrier need a pair of temporary slots.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn members(out: &mut String, p: &Program) {
    for (id, transform) in p.stages.iter().enumerate() {
        let stage = &transform.kernel;
        if !p.stage_calls.contains(&id) {
            continue;
        }
        let linked = linked::eligible(stage);
        writeln!(out, "    struct Transform{id} {{").unwrap();
        out.push_str(include_str!("../context.inc"));
        out.push('\n');
        writeln!(
            out,
            "    static constexpr int latencySamples = {};",
            stage.latency_samples()
        )
        .unwrap();
        spectral_storage(out, stage, linked, &p.factors());
        functions(out, stage);
        writeln!(
            out,
            r#"public:
    int window() const noexcept {{ return sp.hostSize; }}
    void allocate(int multiplier) {{ sp.prepare(multiplier); }}
    void configure(float rate, int size, int density, int scale, bool spread) noexcept {{
        sampleRate=rate;
        sp.configure(size,density,scale,latencySamples,spread);
    }}
    void inherit(const Transform{id}& old) noexcept {{ sp.inherit(old.sp); }}
    void reset() noexcept {{sp.reset(); faults = 0;"#
        )
        .unwrap();
        if linked {
            out.push_str(" linkedMask = true;");
        }
        if stage.spread {
            out.push_str(" active = false;");
        }
        out.push_str("}\n    template<bool Stereo> void step(float* pair");
        for i in 0..stage.params.len() {
            write!(out, ", [[maybe_unused]] float p{i}").unwrap();
        }
        out.push_str(
            r#") noexcept {
        float* const left = pair;
        float* const right = pair+1;
        float* const audio[2] = {left,right};
        constexpr int frame = 0;
        do {
"#,
        );
        // Captured parameters have already been smoothed by the caller.
        // Evaluate their derived coefficients once per input hop.
        let mut controls = String::new();
        for inst in &stage.body {
            if matches!(inst,Inst::Def(v,_) if v.rate != Rate::Channel) {
                instruction(&mut controls, "            ", inst, stage);
            }
        }
        spectral_frame(out, stage, linked, "", &controls);
        out.push_str("        } while (false);\n    }\n    };\n");
    }
    for (i, id) in p.stage_calls.iter().enumerate() {
        writeln!(out, "    Transform{id} fx{i};").unwrap();
    }
    if !p.align.is_empty() {
        out.push_str(
            r#"    struct Compensation {
        std::vector<float> ring;
        std::size_t position = 0, length = 0;
        void reset() noexcept { position = 0; std::fill(ring.begin(), ring.end(), 0.f); }
        float step(float x) noexcept {
            const auto prior = ring[position];
            ring[position] = x;
            if (++position == length) position = 0;
            return prior;
        }
    };
"#,
        );
        for i in 0..p.align.len() {
            writeln!(out, "    Compensation align{i}[2];").unwrap();
        }
    }
}
pub(super) fn prepare(out: &mut String, p: &Program) {
    for i in 0..p.stage_calls.len() {
        writeln!(out, "        fx{i}.allocate(expansion);").unwrap();
    }
    for (i, d) in p.align.iter().enumerate() {
        let d = d * p.factors().last().unwrap();
        writeln!(
            out,
            "        for(auto& line:align{i}) line.ring.resize({d}*expansion);"
        )
        .unwrap();
    }
}
pub(super) fn configure(out: &mut String, p: &Program) {
    let rate = if p.dynamic() {
        "factor".to_owned()
    } else {
        p.oversample.to_string()
    };
    let value = |axis: &Selection| {
        axis.index
            .map(|i| format!("mode.q{i}"))
            .unwrap_or_else(|| axis.default.to_string())
    };
    if let Some(w) = &p.spectrum {
        writeln!(
            out,
            "        sp.configure({}, {}, {rate}, {}, {});",
            value(&w.size),
            value(&w.overlap),
            p.window_delay(),
            p.spread
        )
        .unwrap();
    }
    for (i, &id) in p.stage_calls.iter().enumerate() {
        let stage = &p.stages[id].kernel;
        let w = stage.spectrum.as_ref().unwrap();
        writeln!(
            out,
            "        fx{i}.configure(sampleRate, {}, {}, {rate}, {});",
            value(&w.size),
            value(&w.overlap),
            stage.spread
        )
        .unwrap();
    }
    for (i, d) in p.align.iter().enumerate() {
        writeln!(
            out,
            "        for(auto& line:align{i}) line.length={d}*{rate}*expansion;"
        )
        .unwrap();
    }
}
pub(super) fn reset(out: &mut String, p: &Program) {
    for i in 0..p.stage_calls.len() {
        writeln!(out, "        fx{i}.reset();").unwrap();
    }
    for i in 0..p.align.len() {
        writeln!(out, "        for(auto& line:align{i}) line.reset();").unwrap();
    }
}
pub(super) fn begin(out: &mut String, p: &Program) {
    for i in 0..p.stage_calls.len() {
        writeln!(out, "        fx{i}.setTempo(tempoBpm, hasHostTempo);").unwrap();
    }
}
pub(super) fn finish(out: &mut String, p: &Program) {
    for i in 0..p.stage_calls.len() {
        writeln!(out, "        faults += fx{i}.faults; fx{i}.faults = 0;").unwrap();
    }
}

#[derive(Default)]
struct Segment {
    load: BTreeSet<usize>,
    save: BTreeMap<usize, Type>,
    result: bool,
}

fn segments(p: &Program) -> Vec<Segment> {
    let mut plan: Vec<_> = (0..=p.stage_calls.len())
        .map(|_| Segment::default())
        .collect();
    if p.stage_calls.is_empty() {
        return plan;
    }
    let mut current = 0;
    let mut producer = vec![0; p.body.len()];
    for inst in &p.body {
        let mut use_value = |v: &Value| {
            if let Slot::Temp(t) = v.slot
                && v.rate == Rate::Channel
                && producer[t] != current
            {
                plan[current].load.insert(t);
                plan[producer[t]].save.insert(t, v.ty);
            }
        };
        match inst {
            Inst::Def(v, op) => {
                operands(op).for_each(&mut use_value);
                if let Slot::Temp(t) = v.slot {
                    producer[t] = current;
                }
                if matches!(op, Op::Stage(..)) {
                    current += 1;
                }
            }
            Inst::Output(v) => {
                use_value(v);
                plan[current].result = true;
            }
            Inst::Send(_, _, args) => args.iter().for_each(use_value),
            Inst::Observe(_, v) | Inst::State(_, v) | Inst::Write(_, v) => use_value(v),
            _ => unreachable!(),
        }
    }
    plan
}

pub(super) fn frame(out: &mut String, p: &Program) {
    let plan = segments(p);
    out.push_str(
        "            const float x[2] = {left[frame], Stereo ? right[frame] : left[frame]};\n",
    );
    // Input and output buses may share a JUCE buffer. Snapshot both channels
    // before writing any stem, even when a later expression reads the key.
    if p.sidechains > 0 {
        out.push_str("            const float sideInput[][2] = {");
        for i in 0..p.sidechains {
            write!(out, "{{aux(0,frame,{i}),aux(1,frame,{i})}},").unwrap();
        }
        out.push_str("};\n");
    }
    let idle = idle::Plan::new(p);
    let mut body = p.body.iter().enumerate();
    let mut has_output = false;
    for (index, segment) in plan.iter().enumerate() {
        let call = p.stage_calls.get(index);
        for (t, ty) in &segment.save {
            writeln!(out, "            {} carry{t}[2];", ctype(*ty)).unwrap();
        }
        if call.is_some() {
            writeln!(out, "            float pair{index}[2];").unwrap();
        }
        out.push_str("            for (int c = 0; c < (Stereo ? 2 : 1); ++c) {\n                [[maybe_unused]] const float in = x[c], other = x[1-c];\n");
        if has_output {
            out.push_str("                [[maybe_unused]] const float out = audio[c][frame];\n");
        }
        for t in &segment.load {
            writeln!(
                out,
                "                [[maybe_unused]] const auto t{t} = carry{t}[c];"
            )
            .unwrap();
        }
        let mut result = None;
        for (i, inst) in body.by_ref() {
            match inst {
                Inst::Def(v, Op::Stage(_, signal)) => {
                    writeln!(out, "                pair{index}[c] = {};", var(*signal)).unwrap();
                    let Slot::Temp(t) = v.slot else {
                        unreachable!()
                    };
                    result = Some(t);
                    break;
                }
                Inst::Def(v, _) if v.rate != Rate::Channel => continue,
                _ => idle.emit(out, i, inst, p),
            }
        }
        for &t in segment.save.keys() {
            if result != Some(t) {
                writeln!(out, "                carry{t}[c] = t{t};").unwrap();
            }
        }
        if segment.result || p.stage_calls.is_empty() {
            out.push_str("                audio[c][frame] = out;\n");
            has_output = true;
        }
        out.push_str("            }\n");
        if let Some(&id) = call {
            write!(out, "            fx{index}.step<Stereo>(pair{index}").unwrap();
            for capture in &p.stages[id].captures {
                write!(out, ", p{capture}").unwrap();
            }
            out.push_str(");\n");
            if let Some(t) = result
                && segment.save.contains_key(&t)
            {
                writeln!(out,"            carry{t}[0] = pair{index}[0]; if constexpr (Stereo) carry{t}[1] = pair{index}[1];").unwrap();
            }
        }
    }
}
