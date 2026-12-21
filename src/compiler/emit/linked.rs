//! A linked stereo mask is evaluated once per bin. Reject the entire program
//! unless every operation (including helper calls and state updates) is
//! channel-independent, except paired magnitude reads feeding min or max.
use super::{controls, guarded};
use crate::compiler::ir::*;
use std::fmt::Write;

pub(in crate::compiler) fn eligible(p: &Program) -> bool {
    sharing(p).is_ok()
}
pub(in crate::compiler) fn sharing(p: &Program) -> Result<(), &'static str> {
    if p.fft_size == 0 || !matches!(p.body.last(), Some(Inst::BinOutput("mask", _))) {
        return Err(
            "Only a magnitude mask can share its calculation. This output processes each channel.",
        );
    }
    if !p.reads_other {
        return Err(
            "The mask does not read the opposite channel. It runs separately for each channel.",
        );
    }
    if !p
        .body
        .iter()
        .any(|i| matches!(i,Inst::Def(v,op) if v.rate==Rate::Channel && controls::costly(op)))
    {
        return Err("The mask is cheap enough to avoid the extra stereo sharing pass.");
    }
    if !symmetric(&p.body) || !p.functions.iter().all(|f| symmetric(&f.body)) {
        return Err(
            "Stereo symmetry was not proven. For a shared detector, pair both magnitudes at the same index with min or max.",
        );
    }
    Ok(())
}

// Equal indices may be spelled twice, e.g. max(binMag(bin-4), otherBinMag(bin-4)).
// Accept one layer of identical arithmetic over immutable operands. A state
// cell can change between reads, and arbitrary expression trees can be huge.
fn same_value(a: Slot, b: Slot) -> bool {
    match (a, b) {
        (Slot::Argument(i), Slot::Argument(j))
        | (Slot::Temp(i), Slot::Temp(j))
        | (Slot::Param(i), Slot::Param(j)) => i == j,
        (Slot::Constant(i), Slot::Constant(j)) => i.to_bits() == j.to_bits(),
        (Slot::Spectral(x), Slot::Spectral(y)) => x == y && shared_bin(x),
        _ => false,
    }
}

fn shared_bin(name: &str) -> bool {
    matches!(
        name,
        "float(k)"
            | "float(k) * resolution"
            | "hopMs"
            | "resolution"
            | "float(sp.n)"
            | "float(sp.hop)"
            | "sp.peak(k)"
            | "sp.peak(k) * resolution"
    )
}

fn same_index(a: Slot, b: Slot, body: &[Inst]) -> bool {
    if same_value(a, b) {
        return true;
    }
    let (Slot::Temp(i), Slot::Temp(j)) = (a, b) else {
        return false;
    };
    let (Inst::Def(_, Op::Binary(op, x, y, scale)), Inst::Def(_, Op::Binary(other, u, v, factor))) =
        (&body[i], &body[j])
    else {
        return false;
    };
    op == other && scale == factor && same_value(x.slot, u.slot) && same_value(y.slot, v.slot)
}

fn paired(a: Slot, b: Slot, body: &[Inst]) -> bool {
    match (a, b) {
        (Slot::Spectral("current.m"), Slot::Spectral("opposite.m"))
        | (Slot::Spectral("opposite.m"), Slot::Spectral("current.m")) => true,
        (Slot::Temp(i), Slot::Temp(j)) => {
            let (Inst::Def(_, Op::BinRead(x, left, _)), Inst::Def(_, Op::BinRead(y, right, _))) =
                (&body[i], &body[j])
            else {
                return false;
            };
            matches!((*x, *y), ("m", "other_m") | ("other_m", "m"))
                && same_index(left.slot, right.slot, body)
        }
        _ => false,
    }
}

// After the symmetry proof, every indexed magnitude is consumed only
// by paired min/max operations. When all whole-bin pairs use the same
// reduction, both reads can return that precomputed value. Fractional
// reads must still interpolate each channel before comparing them.
pub(in crate::compiler) fn whole_reduction(p: &Program) -> i32 {
    let mut reduction = 0;
    for body in std::iter::once(&p.body).chain(p.functions.iter().map(|f| &f.body)) {
        for inst in body {
            let Inst::Def(_, Op::Math(op @ ("min" | "max"), args)) = inst else {
                continue;
            };
            let whole = |v: &Value| {
                let Slot::Temp(i) = v.slot else {
                    return false;
                };
                matches!(body[i], Inst::Def(_, Op::BinRead(_, _, BinIndex::Whole)))
            };
            if !args.iter().any(whole) {
                continue;
            }
            let kind = if *op == "max" { 1 } else { -1 };
            if !args.iter().all(whole) || (reduction != 0 && reduction != kind) {
                return 0;
            }
            reduction = kind;
        }
    }
    reduction
}

fn symmetric(body: &[Inst]) -> bool {
    // Check every use. A raw read may only escape through a proven pair.
    // All call sites pass symmetric arguments, and each function body is
    // checked independently. The only mutable inputs are same-bin states.
    let shared = |v: &Value| match v.slot {
        Slot::Temp(i) => !matches!(body[i], Inst::Def(_, Op::BinRead(..))),
        Slot::Constant(_)
        | Slot::SampleRate
        | Slot::Tempo
        | Slot::Beat
        | Slot::HasTempo
        | Slot::Param(_)
        | Slot::State(_)
        | Slot::Argument(_) => true,
        Slot::Spectral(name) => shared_bin(name),
        Slot::Side(..)
        | Slot::Midi(_)
        | Slot::Voice(..)
        | Slot::Transport(_)
        | Slot::Channel
        | Slot::Input
        | Slot::Other
        | Slot::Output => false,
    };
    body.iter().all(|inst| match inst {
        Inst::Def(_, Op::BinRead("m" | "other_m", index, _)) => shared(index),
        Inst::Def(_, Op::BinRead(..) | Op::Read(..) | Op::Phase(..)) => false,
        Inst::Def(_, Op::Math("min" | "max", args)) if paired(args[0].slot, args[1].slot, body) => {
            true
        }
        Inst::Def(_, op) => operands(op).all(shared),
        Inst::State(_, v) | Inst::Return(v) | Inst::BinOutput("mask", v) => shared(v),
        _ => false,
    })
}

// A mono hop advances only channel zero, and non-finite magnitudes can
// produce order-dependent min/max. After either, the state histories may
// have diverged permanently. Only reset() can re-establish the invariant.
pub(super) const GUARD: &str = r#"    void forwardMask(bool stereo) noexcept {
        if (!stereo) sp.linkedMask = false;
        if (!sp.linkedMask) return;
        // Require finite nonnegative magnitudes including +0. This makes
        // min/max symmetric even on ties. Interpolation is between the same
        // nonnegative endpoints at the same clamped index on either side.
        std::uint32_t largest = 0;
        const auto* src = sp.source.data();
        auto* dst = sp.reduced.data();
        for (int j = 0; j < sp.bins; ++j) {
            const auto& sides = src[j].channel;
            std::uint32_t a, b;
            std::memcpy(&a, &sides[0].m, sizeof(a));
            std::memcpy(&b, &sides[1].m, sizeof(b));
            largest = std::max(largest, std::max(a, b));
            if constexpr (Spectral::reduction != 0) {
                const auto bits = Spectral::reduction > 0 ? std::max(a, b) : std::min(a, b);
                std::memcpy(&dst[j], &bits, sizeof(bits));
            }
        }
        // A finite magnitude is the square root of a float, at most
        // 2^64. Also enforce this bound for the silent-bin proof.
        sp.linkedMask = largest <= 0x5f800000u;
        // The forward transform has been unpacked into source. Clearing
        // its scratch planes once lets zero masks skip both scattered
        // stores into the inverse transform, even across spread slices.
        if (sp.linkedMask) std::fill_n(sp.lanes.data(), 2*sp.n, 0.f);
    }
"#;

pub(super) fn mask(out: &mut String, v: Value, states: usize) {
    writeln!(
        out,
        "                    const float factor = {};",
        guarded(v)
    )
    .unwrap();
    // Duplicate expression, read-index, state and factor faults only. The
    // two complex multiplies can overflow independently and must both run.
    out.push_str(
        "                    if (shared) {\n                        faults += faults - before;\n",
    );
    for i in 0..states {
        writeln!(out, "                        s{i}[1] = s{i}[0];").unwrap();
    }
    out.push_str(
        r#"                        if (factor == 0.f) { silent = true; break; }
                        changed[1] = {clean(opposite.r * factor), clean(opposite.i * factor)};
                    }
                    changed[c] = {clean(current.r * factor), clean(current.i * factor)};
"#,
    );
}
