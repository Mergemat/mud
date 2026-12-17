//! Schedule independent smoothing ramps without recomputing every coefficient
//! whenever a single, unrelated control changes.
use super::{ctype, expression, var};
use crate::compiler::ir::*;
use std::fmt::Write;

// Extra branches outweighed the saved math in small saturator kernels.
// Keep one inexpensive group and bound the number of coefficient groups.
const MIN_COSTLY_OPS: usize = 4;
const COEFFICIENT_GROUPS: usize = 3;

#[derive(Default)]
struct Group<'a> {
    ramps: Vec<usize>,
    defs: Vec<(Value, &'a Op)>,
}

pub(super) fn operands(op: &Op) -> impl Iterator<Item = &Value> {
    let (args, extra) = match op {
        Op::Binary(_, x, y, _) => (std::slice::from_ref(x), Some(y)),
        Op::Infer { args, .. } | Op::Math(_, args) | Op::Call(_, args) => (args.as_slice(), None),
        Op::Copy(x) | Op::Unary(_, x) | Op::Read(_, x) | Op::BinRead(_, x) | Op::Phase(_, x) => {
            (std::slice::from_ref(x), None)
        }
    };
    args.iter().chain(extra)
}

// Branches cost more than skipping a few copies, adds, or clamps. Separate
// components that can run transcendental functions or a user-defined helper.
pub(super) fn costly(op: &Op) -> bool {
    match op {
        Op::Call(..) | Op::Binary("%", ..) => true,
        Op::Math(name, _) => !matches!(
            *name,
            "lerp"
                | "select"
                | "clamp"
                | "min"
                | "max"
                | "abs"
                | "fract"
                | "round"
                | "ceil"
                | "floor"
                | "sqrt"
        ),
        _ => false,
    }
}

fn partition<'a>(p: &Program, all: Group<'a>) -> Vec<Group<'a>> {
    // A control expression is pure and has at least one smoothed operand.
    // Keep all ramps meeting in any such expression together. Each temporary
    // records one originating parameter. Relabel at most 255 times (256 params).
    let mut label: Vec<_> = (0..p.params.len()).collect();
    let mut origin = vec![0; p.body.len()];
    for &(v, op) in &all.defs {
        let mut inputs = operands(op)
            .filter(|x| x.rate == Rate::Control)
            .map(|x| match x.slot {
                Slot::Param(i) => i,
                Slot::Temp(i) => origin[i],
                _ => unreachable!("control operand"),
            });
        let first = inputs.next().expect("control expression has a ramp");
        for other in inputs {
            let (a, b) = (label[first], label[other]);
            if a != b {
                for id in &mut label {
                    if *id == b {
                        *id = a;
                    }
                }
            }
        }
        let Slot::Temp(i) = v.slot else {
            unreachable!()
        };
        origin[i] = first;
    }

    // Bound generated branches even with hundreds of controls. Reserve one
    // group for direct and inexpensive ramps, balancing the costly ones.
    let mut weights = vec![0; p.params.len()];
    let component = |v: Value| {
        let Slot::Temp(i) = v.slot else {
            unreachable!()
        };
        label[origin[i]]
    };
    for &(v, op) in &all.defs {
        weights[component(v)] += usize::from(costly(op));
    }
    let mut loads = [0usize; COEFFICIENT_GROUPS];
    let mut bucket = vec![0; p.params.len()];
    for (i, &weight) in weights.iter().enumerate().filter(|(_, w)| **w != 0) {
        let (index, load) = loads
            .iter_mut()
            .enumerate()
            .min_by_key(|(_, n)| **n)
            .unwrap();
        bucket[i] = index + 1;
        *load += weight;
    }
    let mut result: [Group; COEFFICIENT_GROUPS + 1] = Default::default();
    for i in all.ramps {
        result[bucket[label[i]]].ramps.push(i);
    }
    for (v, op) in all.defs {
        result[bucket[component(v)]].defs.push((v, op));
    }
    result.into_iter().filter(|g| !g.ramps.is_empty()).collect()
}

/// Declare block-local controls and return their update code. Spectral
/// processors run it after advancing the input history and before the FFT.
pub(super) fn schedule(out: &mut String, p: &Program) -> String {
    let mut all = Group::default();
    for (i, param) in p.params.iter().enumerate() {
        if param.smooth_ms > 0.0 {
            all.ramps.push(i);
        }
    }
    for inst in &p.body {
        if let Inst::Def(v, op) = inst
            && v.rate == Rate::Control
        {
            all.defs.push((*v, op));
        }
    }
    let heavy = all
        .defs
        .iter()
        .filter(|(_, op)| costly(op))
        .take(MIN_COSTLY_OPS)
        .count()
        == MIN_COSTLY_OPS;
    let at_hops = p.fft_size != 0;
    let groups = if all.ramps.is_empty() {
        vec![]
    } else if heavy && !at_hops && all.ramps.len() > 1 {
        partition(p, all)
    } else {
        vec![all]
    };
    let counter = |i| {
        if i == 0 {
            "controlFrames".to_owned()
        } else {
            format!("controlFrames{i}")
        }
    };
    for (index, group) in groups.iter().enumerate() {
        let frames = counter(index);
        writeln!(out, "        int {frames} = 1;").unwrap();
        for i in &group.ramps {
            writeln!(
                out,
                "        {frames} = std::max({frames}, ramp{i}.remaining);"
            )
            .unwrap();
            writeln!(out, "        [[maybe_unused]] float p{i}{{}};").unwrap();
        }
        for &(v, _) in &group.defs {
            writeln!(
                out,
                "        [[maybe_unused]] {} {}{{}};",
                ctype(v.ty),
                var(v)
            )
            .unwrap();
        }
    }
    let mut update = String::new();
    for (index, group) in groups.iter().enumerate() {
        let (count, indent) = if at_hops {
            // The first hop in a callback always refreshes its snapshot,
            // including changes to plain parameters and tempo. Consume a
            // final partial hop as well, so the next callback can retarget
            // from its true starting point. Only complete hops need math.
            out.push_str("        int controlsAt = 0;\n");
            update.push_str(r#"            if (controlsAt < controlFrames && (frame + 1 == frames || sp.due())) {
                const int count = frame + 1 - controlsAt;
                controlsAt = frame + 1;
"#);
            ("count", "                    ")
        } else {
            writeln!(update, "            if (frame < {}) {{", counter(index)).unwrap();
            ("", "                ")
        };
        for i in &group.ramps {
            writeln!(update, "                p{i} = ramp{i}.advance({count});").unwrap();
        }
        let guard = at_hops && !group.defs.is_empty();
        if guard {
            update.push_str("                if (sp.due()) {\n");
        }
        for &(v, op) in &group.defs {
            writeln!(update, "{indent}{} = {};", var(v), expression(op, p)).unwrap();
        }
        if guard {
            update.push_str("                }\n");
        }
        update.push_str("            }\n");
    }
    update
}
