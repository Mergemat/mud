//! Defer private oscillator and sample work until its gain or selector is known.
//! History writes, address tracking and shared values stay in source order.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Demand {
    Unused,
    Always,
    Branch(usize, bool),
}

#[derive(Default)]
struct Branch {
    work: Vec<usize>,
    costly: bool,
}

pub(super) struct Plan {
    deferred: Vec<bool>,
    levels: Vec<bool>,
    branches: Vec<[Branch; 2]>,
}

fn movable(op: &Op) -> bool {
    // Advance sample addresses at the original instruction. The actual
    // interpolation uses the captured address and speed, never mutable slots.
    if matches!(op, Op::Math("sampleAt", _)) {
        return true;
    }
    if operands(op).any(|v| matches!(v.slot, Slot::State(_) | Slot::Output)) {
        return false;
    }
    matches!(
        op,
        Op::Copy(_)
            | Op::Unary(..)
            | Op::Binary("+" | "-" | "*", ..)
            | Op::Math(
                "abs"
                    | "min"
                    | "max"
                    | "clamp"
                    | "lerp"
                    | "fract"
                    | "sin"
                    | "cos"
                    | "tanh"
                    | "saw"
                    | "square"
                    | "sampleVoice"
                    | "zoneAt",
                _
            )
    )
}

fn gain(v: Value, levels: &[bool]) -> bool {
    match v.slot {
        Slot::Voice(_, "midiVelocity") | Slot::State(_) => true,
        Slot::Temp(i) => levels[i],
        _ => false,
    }
}

impl Plan {
    pub(super) fn new(p: &Program) -> Self {
        let mut plan = Self {
            deferred: vec![],
            levels: vec![],
            branches: vec![],
        };
        // A spectral barrier can export temporaries to the next stereo pair.
        if !p.stage_calls.is_empty() || (p.voices == 0 && !p.uses_sample() && !p.uses_bank()) {
            return plan;
        }
        let n = p.body.len();
        // A local alias for a level must produce the same schedule as an
        // inline gain. Scan once, including long chains of immutable copies.
        for inst in &p.body {
            let level = match inst {
                Inst::Def(_, Op::Math("envelope", _)) => true,
                Inst::Def(_, Op::Copy(v)) => gain(*v, &plan.levels),
                _ => false,
            };
            plan.levels.push(level);
        }
        let mut users = vec![Demand::Unused; n];
        plan.branches.resize_with(n, Default::default);
        plan.deferred.resize(n, false);
        for (i, inst) in p.body.iter().enumerate().rev() {
            let demand = users[i];
            let mut mark = |v: &Value, d: Demand| {
                if let Slot::Temp(t) = v.slot {
                    if users[t] == Demand::Unused {
                        users[t] = d;
                    } else if users[t] != d {
                        users[t] = Demand::Always;
                    }
                }
            };
            match inst {
                Inst::Def(v, op) if v.rate == Rate::Channel => {
                    if let Demand::Branch(parent, side) = demand
                        && movable(op)
                    {
                        let branch = &mut plan.branches[parent][side as usize];
                        branch.work.push(i);
                        branch.costly |= controls::costly(op);
                        let deps = if matches!(op, Op::Math("sampleAt", _)) {
                            Demand::Always
                        } else {
                            demand
                        };
                        for input in operands(op) {
                            mark(input, deps);
                        }
                    } else if let Op::Binary("*", a, b, _) = op
                        && (gain(*a, &plan.levels) || gain(*b, &plan.levels))
                    {
                        let (g, x) = if gain(*a, &plan.levels) {
                            (a, b)
                        } else {
                            (b, a)
                        };
                        mark(g, Demand::Always);
                        mark(x, Demand::Branch(i, true));
                    } else if let Op::Math("select", a) = op {
                        mark(&a[0], Demand::Always);
                        mark(&a[1], Demand::Branch(i, true));
                        mark(&a[2], Demand::Branch(i, false));
                    } else {
                        for input in operands(op) {
                            mark(input, Demand::Always);
                        }
                    }
                }
                Inst::Def(_, _) => (),
                Inst::Send(_, _, args) => {
                    for v in args {
                        mark(v, Demand::Always);
                    }
                }
                Inst::State(_, v) | Inst::Write(_, v) | Inst::Observe(_, v) | Inst::Output(v) => {
                    mark(v, Demand::Always)
                }
                _ => unreachable!(),
            }
        }
        for branch in plan.branches.iter().flatten().filter(|b| b.costly) {
            for &i in &branch.work {
                plan.deferred[i] = true;
            }
        }
        plan
    }

    pub(super) fn emit(&self, out: &mut String, i: usize, inst: &Inst, p: &Program) {
        const PAD: &str = "                ";
        let Inst::Def(v, op) = inst else {
            return instruction(out, PAD, inst, p);
        };
        let Some([off, on]) = self.branches.get(i) else {
            return instruction(out, PAD, inst, p);
        };
        if self.deferred[i] {
            if let Op::Math("sampleAt", args) = op {
                advance_head(out, PAD, *v, args);
            }
            return;
        }
        if !off.costly && !on.costly {
            return instruction(out, PAD, inst, p);
        }
        let (test, yes, no) = match op {
            Op::Binary("*", a, b, _) => {
                let g = if gain(*a, &self.levels) { a } else { b };
                (
                    format!("{} != 0.f", var(*g)),
                    expression(op, p),
                    "0.f".to_owned(),
                )
            }
            Op::Math("select", args) => (var(args[0]), var(args[1]), var(args[2])),
            _ => unreachable!(),
        };
        let ty = ctype(v.ty);
        writeln!(out,"{PAD}[[maybe_unused]] const {ty} {} = [&]() noexcept -> {ty} {{\n{PAD}    if ({test}) {{",var(*v)).unwrap();
        for (branch, result, indent, close) in [
            (on, yes, "                        ", true),
            (off, no, "                    ", false),
        ] {
            if branch.costly {
                for &j in branch.work.iter().rev() {
                    if let Inst::Def(t, Op::Math("sampleAt", _)) = &p.body[j] {
                        writeln!(
                            out,
                            "{indent}const float {0} = interpolate(c,read{0}[c]);",
                            var(*t)
                        )
                        .unwrap();
                    } else {
                        instruction(out, indent, &p.body[j], p);
                    }
                }
            }
            writeln!(out, "{indent}return {result};").unwrap();
            if close {
                writeln!(out, "{PAD}    }}").unwrap();
            }
        }
        writeln!(out, "{PAD}}}();").unwrap();
    }
}
