//! A linked stereo mask is evaluated once per bin. Reject the entire program
//! unless every operation (including helper calls and state updates) is
//! channel-independent, except paired magnitude reads feeding min or max.
use super::{controls, guarded};
use crate::compiler::ir::*;
use std::fmt::Write;

pub(super) fn eligible(p: &Program) -> bool {
    p.fft_size != 0
        && p.reads_other
        && matches!(p.body.last(), Some(Inst::BinOutput("mask", _)))
        // Don't add a second pass over the spectrum for a trivial mask.
        && p.body.iter().any(|i| {
            matches!(i, Inst::Def(v, op) if v.rate == Rate::Channel && controls::costly(op))
        })
        && symmetric(&p.body)
        && p.functions.iter().all(|f| symmetric(&f.body))
}

fn paired(a: Slot, b: Slot, body: &[Inst]) -> bool {
    match (a, b) {
        (Slot::Spectral("current.m"), Slot::Spectral("opposite.m"))
        | (Slot::Spectral("opposite.m"), Slot::Spectral("current.m")) => true,
        (Slot::Temp(i), Slot::Temp(j)) => {
            let (Inst::Def(_, Op::BinRead(x, left)), Inst::Def(_, Op::BinRead(y, right))) =
                (&body[i], &body[j])
            else {
                return false;
            };
            // The same immutable index on both sides. In particular, two
            // references to a mutable state cell needn't have the same value.
            matches!((*x, *y), ("m", "other_m") | ("other_m", "m"))
                && match (left.slot, right.slot) {
                    (Slot::Argument(i), Slot::Argument(j))
                    | (Slot::Temp(i), Slot::Temp(j))
                    | (Slot::Param(i), Slot::Param(j)) => i == j,
                    (Slot::Constant(i), Slot::Constant(j)) => i.to_bits() == j.to_bits(),
                    (Slot::Spectral("float(k)"), Slot::Spectral("float(k)")) => true,
                    _ => false,
                }
        }
        _ => false,
    }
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
        | Slot::Argument(_)
        | Slot::Spectral("float(k)" | "float(k) * resolution" | "hopMs" | "resolution") => true,
        Slot::Side(..)
        | Slot::Midi(_)
        | Slot::Voice(..)
        | Slot::Transport(_)
        | Slot::Channel
        | Slot::Spectral(_)
        | Slot::Input
        | Slot::Other
        | Slot::Output => false,
    };
    body.iter().all(|inst| match inst {
        Inst::Def(_, Op::BinRead("m" | "other_m", index)) => shared(index),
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
pub(super) const GUARD: &str = r#"    bool linkedMask = true;
    void forwardMask(bool stereo) noexcept {
        sp.forward();
        if (!stereo) linkedMask = false;
        if (!linkedMask) return;
        // Require finite nonnegative magnitudes including +0. This makes
        // min/max symmetric even on ties. Interpolation is between the same
        // nonnegative endpoints at the same clamped index on either side.
        std::uint32_t largest = 0;
        for (int j = 0; j < sp.bins; ++j) {
            const auto& sides = sp.source[j].channel;
            std::uint32_t a, b;
            std::memcpy(&a, &sides[0].m, sizeof(a));
            std::memcpy(&b, &sides[1].m, sizeof(b));
            largest = std::max(largest, std::max(a, b));
        }
        linkedMask = largest < 0x7f800000u;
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
    out.push_str(r#"                        changed[1] = {clean(opposite.r * factor), clean(opposite.i * factor)};
                    }
                    changed[c] = {clean(current.r * factor), clean(current.i * factor)};
"#);
}
