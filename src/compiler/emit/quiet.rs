//! A band-limited residual often spends most of its time multiplying a
//! detector by zero. Only skip a linked bin if zero state is a fixed point
//! and the resulting mask is zero. The detector must also be fault-free:
//! multiplying infinity by zero, for example, is observable via faults.
use super::*;
use std::collections::BTreeSet;

// Lower bound and absolute upper bound. Keep generous headroom for f32
// rounding. Losing a bound just leaves the ordinary bin loop in place.
#[derive(Clone, Copy, PartialEq)]
struct Bound {
    lower: f64,
    max_abs: f64,
}

const ZERO: Bound = Bound::new(0., 0.);
const ONE: Bound = Bound::new(1., 1.);
const FINITE: Bound = Bound::new(-(f32::MAX as f64), f32::MAX as f64);
// forwardMask checks both magnitudes against 2^64 before enabling sharing.
const MAG: Bound = Bound::new(0., (1u128 << 64) as f64);

impl Bound {
    const fn new(lower: f64, max_abs: f64) -> Self {
        Self { lower, max_abs }
    }

    fn arithmetic(min: f64, max_abs: f64) -> Option<Self> {
        if max_abs == 0. {
            return Some(ZERO);
        }
        let upper = (2. * max_abs).max(f32::MIN_POSITIVE as f64);
        (upper < f32::MAX as f64).then_some(Self::new(min.max(-upper), upper))
    }

    fn binary(self, op: &str, b: Self) -> Option<Self> {
        let nonnegative = self.lower >= 0. && b.lower >= 0.;
        let any = f64::NEG_INFINITY;
        match op {
            "+" => Self::arithmetic(
                if nonnegative {
                    self.lower.max(b.lower)
                } else {
                    any
                },
                self.max_abs + b.max_abs,
            ),
            "-" if self == ONE && b == ONE => Some(ZERO),
            "-" => Self::arithmetic(any, self.max_abs + b.max_abs),
            "*" => Self::arithmetic(if nonnegative { 0. } else { any }, self.max_abs * b.max_abs),
            "/" if b.lower >= f32::MIN_POSITIVE as f64 => {
                Self::arithmetic(if nonnegative { 0. } else { any }, self.max_abs / b.lower)
            }
            _ => None,
        }
    }
}

// A whole-index read cannot fault. The index proof already covers every
// invocation of a helper, including calls at the edges of the spectrum.
fn magnitude_helper(f: &Function) -> bool {
    f.body.iter().all(|inst| {
        let temporary = |v: &Value| matches!(v.slot, Slot::Temp(_));
        match inst {
            Inst::Def(_, Op::BinRead("m" | "other_m", _, BinIndex::Whole)) => true,
            Inst::Def(_, Op::Math("min" | "max", args)) => args.iter().all(temporary),
            Inst::Def(_, Op::Copy(v)) | Inst::Return(v) => temporary(v),
            _ => false,
        }
    })
}

// Look for a clamp computed from the frequency grid and immutable controls.
// Mark just its dependencies for the cheap test before the detector runs.
fn band(p: &Program) -> Option<(usize, Vec<bool>)> {
    let mut grid = vec![false; p.body.len()];
    let mut gate = None;
    for (i, inst) in p.body.iter().enumerate() {
        let Inst::Def(v, op) = inst else { continue };
        if v.rate != Rate::Channel {
            continue;
        }
        grid[i] = matches!(
            op,
            Op::Copy(_)
                | Op::Unary("-", _)
                | Op::Binary("+" | "-" | "*" | "/", ..)
                | Op::Math("min" | "max" | "clamp", _)
        ) && operands(op).all(|x| {
            x.rate != Rate::Channel
                || match x.slot {
                    Slot::Temp(t) => grid[t],
                    Slot::Spectral("float(k)" | "float(k) * resolution") => true,
                    _ => false,
                }
        });
        if grid[i] && matches!(op, Op::Math("clamp", _)) {
            gate = Some(i);
        }
    }
    let gate = gate?;
    let mut needed = vec![false; p.body.len()];
    needed[gate] = true;
    for i in (0..=gate).rev() {
        if needed[i]
            && let Inst::Def(_, op) = &p.body[i]
        {
            for v in operands(op) {
                if let Slot::Temp(t) = v.slot
                    && grid[t]
                {
                    needed[t] = true;
                }
            }
        }
    }
    Some((gate, needed))
}

pub(super) fn guard(p: &Program) -> Option<String> {
    if p.states.iter().any(|s| s.ty == Type::Bool) {
        return None;
    }
    let (gate, needed) = band(p)?;
    // Run the straight-line program under the assumptions checked below.
    // Every state assignment must leave its cell at zero. Unsupported ops
    // (including fallible reads) bail out even when their result is unused.
    let mut bounds = vec![None; p.body.len()];
    let mut checks = BTreeSet::new();
    let helpers = p.functions.iter().map(magnitude_helper).collect::<Vec<_>>();
    for (i, inst) in p.body.iter().enumerate() {
        let mut bound = |v: Value| match v.slot {
            Slot::Constant(x) if x.is_finite() => Some(Bound::new(x as f64, x.abs() as f64)),
            Slot::State(_) => Some(ZERO),
            Slot::Spectral("float(k)") => Some(Bound::new(0., 65536.)),
            Slot::Spectral("current.m" | "opposite.m") => Some(MAG),
            _ if v.rate != Rate::Channel => {
                if v.ty != Type::Bool {
                    checks.insert(format!("std::isfinite({})", var(v)));
                }
                Some(FINITE)
            }
            Slot::Temp(t) => bounds[t],
            _ => None,
        };
        let op = match inst {
            Inst::State(_, v) | Inst::BinOutput("mask", v) if bound(*v)?.max_abs == 0. => continue,
            Inst::Def(v, _) if v.rate != Rate::Channel => continue,
            Inst::Def(_, op) => op,
            _ => return None,
        };
        if needed[i] {
            if i == gate {
                bounds[i] = Some(ZERO);
            }
            continue;
        }
        let value = match op {
            Op::Copy(x) => bound(*x)?,
            Op::Binary(..) if matches!(inst, Inst::Def(v, _) if v.ty == Type::Bool) => {
                Bound::new(0., 1.)
            }
            Op::Binary(op, x, y, 1.) => bound(*x)?.binary(op, bound(*y)?)?,
            Op::BinRead("m" | "other_m", _, BinIndex::Whole) => MAG,
            Op::Call(f, _) if helpers[*f] => MAG,
            Op::Math("select" | "min" | "max" | "clamp", args) => {
                let values = if matches!(op, Op::Math("select", _)) {
                    &args[1..]
                } else {
                    &args[..]
                };
                let mut choices = values.iter();
                let mut b = bound(*choices.next()?)?;
                for v in choices {
                    let a = bound(*v)?;
                    b = Bound::new(a.lower.min(b.lower), a.max_abs.max(b.max_abs));
                }
                b
            }
            Op::Math("lerp", a) if bound(a[0])?.max_abs == 0. && bound(a[1])?.max_abs == 0. => {
                bound(a[2])?;
                ZERO
            }
            Op::Math("gain", a) if bound(a[0])?.max_abs == 0. => ONE,
            _ => return None,
        };
        bounds[i] = Some(value);
    }
    let mut code = String::from("                if constexpr (shared) {\n");
    for (i, inst) in p.body.iter().enumerate() {
        if needed[i] {
            instruction(&mut code, "                    ", inst, p);
        }
    }
    for i in 0..p.states.len() {
        checks.insert(format!("sp.states[k].s{i}[0] == 0.f"));
    }
    checks.insert(format!("t{gate} == 0.f"));
    let test = checks.into_iter().collect::<Vec<_>>().join(" && ");
    writeln!(
        code,
        "                    if ({test}) continue;\n                }}"
    )
    .unwrap();
    Some(code)
}
