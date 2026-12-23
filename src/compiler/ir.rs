//! Typed, source-independent, straight-line DSP instructions. Values are
//! immutable, except for explicit state reads. Effectful statements preserve
//! source order. The evaluation rates keep block math outside sample loops.
use super::Param;
use super::ast::{Literal, Type};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Rate {
    Block,
    Control,
    Frame,
    Channel,
}

#[derive(Clone, Copy)]
pub(super) enum Slot {
    Constant(f32),
    SampleRate,
    Tempo,
    Beat,
    HasTempo,
    Input,
    Other,
    Side(usize, bool),
    Midi(usize),
    Voice(usize, &'static str),
    Transport(&'static str),
    Channel,
    Param(usize),
    State(usize),
    Argument(usize),
    Temp(usize),
    Output,
    Spectral(&'static str),
}

#[derive(Clone, Copy)]
pub(super) struct Value {
    pub ty: Type,
    pub slot: Slot,
    pub rate: Rate,
}

impl Value {
    pub fn constant(v: Literal) -> Self {
        Self {
            ty: v.ty,
            slot: Slot::Constant(v.value),
            rate: Rate::Block,
        }
    }
}

#[derive(Clone)]
pub(super) enum Op {
    Copy(Value),
    Unary(&'static str, Value),
    Binary(&'static str, Value, Value, f32),
    Math(&'static str, Vec<Value>),
    Call(usize, Vec<Value>),
    Stage(usize, Value),
    Align(usize, Value),
    Infer {
        model: usize,
        offset: usize,
        args: Vec<Value>,
    },
    Read(usize, Value),
    Convolve(usize, Value),
    BinRead(&'static str, Value, BinIndex),
    Phase(usize, Value),
}
pub(super) fn operands(op: &Op) -> impl Iterator<Item = &Value> {
    let (args, extra) = match op {
        Op::Binary(_, x, y, _) => (std::slice::from_ref(x), Some(y)),
        Op::Infer { args, .. } | Op::Math(_, args) | Op::Call(_, args) => (args.as_slice(), None),
        Op::Stage(_, x)
        | Op::Align(_, x)
        | Op::Copy(x)
        | Op::Unary(_, x)
        | Op::Read(_, x)
        | Op::Convolve(_, x)
        | Op::BinRead(_, x, _)
        | Op::Phase(_, x) => (std::slice::from_ref(x), None),
    };
    args.iter().chain(extra)
}

impl Op {
    pub fn visit_mut(&mut self, mut visit: impl FnMut(&mut Value)) {
        match self {
            Self::Infer { args, .. } | Self::Math(_, args) | Self::Call(_, args) => {
                args.iter_mut().for_each(visit)
            }
            Self::Binary(_, x, y, _) => {
                visit(x);
                visit(y);
            }
            Self::Stage(_, v)
            | Self::Align(_, v)
            | Self::Read(_, v)
            | Self::Convolve(_, v)
            | Self::Phase(_, v)
            | Self::BinRead(_, v, _)
            | Self::Unary(_, v)
            | Self::Copy(v) => visit(v),
        }
    }
}
#[derive(Clone, Copy)]
pub(super) enum BinIndex {
    Interpolated,
    Whole,
}
#[derive(Clone)]
pub(super) enum Inst {
    Def(Value, Op),
    State(usize, Value),
    Write(usize, Value),
    Send(usize, bool, [Value; 3]),
    Observe(usize, Value),
    Return(Value),
    Output(Value),
    BinOutput(&'static str, Value),
}
pub(super) struct Function {
    // Per-bin inputs are immutable. Propagate their evaluation scope through
    // the call graph so even helpers taking only constants run inside the FFT.
    pub stateful: bool,
    pub cells: Vec<Literal>,
    pub buffers: Vec<f32>,
    pub uses_bins: bool,
    pub reads_other: bool,
    pub args: Vec<Type>,
    pub result: Type,
    pub body: Vec<Inst>,
}
/// An independently checked transform and its bindings in the parent.
pub(super) struct Transform {
    pub name: String,
    pub captures: Vec<usize>,
    pub kernel: Program,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Bounce {
    Fixed(usize),
    Param(usize),
}
pub(super) struct Selection {
    pub index: Option<usize>,
    pub default: usize,
    pub choices: Vec<usize>,
    pub offline: Option<Bounce>,
}
impl Selection {
    pub fn max(&self) -> usize {
        *self.choices.last().unwrap()
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SpectralOutput {
    Mask,
    Complex,
    Bells,
}
pub(super) struct Spectrum {
    pub output: SpectralOutput,
    pub size: Selection,
    pub overlap: Selection,
}
#[derive(Default)]
pub(super) struct Program {
    pub stages: Vec<Transform>,
    pub stage_calls: Vec<usize>,
    pub align: Vec<usize>,
    pub path_latency: usize,
    pub declared_latency: usize,
    pub work: usize,
    pub sidechains: usize,
    pub stems: Vec<usize>,
    pub midi: bool,
    pub sends: usize,
    pub voices: usize,
    pub reads_other: bool,
    pub spectrum: Option<Spectrum>,
    pub settings: std::collections::BTreeMap<usize, Option<Bounce>>,
    pub fft_size: usize,
    pub spread: bool,
    pub oversample: usize,
    pub selector: Option<usize>,
    pub params: Vec<Param>,
    pub impulses: Vec<std::sync::Arc<super::impulse::Impulse>>,
    pub models: Vec<std::sync::Arc<super::model::Model>>,
    pub hidden: usize,
    pub observations: Vec<String>,
    pub published: Vec<usize>,
    pub symbols: Vec<serde_json::Value>,
    pub symbol_rates: std::collections::BTreeMap<usize, Rate>,
    pub states: Vec<Literal>,
    pub buffers: Vec<f32>,
    pub phases: usize,
    pub functions: Vec<Function>,
    pub body: Vec<Inst>,
}

impl Program {
    // A pair-local kernel is safe on wider layouts only if it neither
    // observes the channel index nor exchanges samples with its neighbour.
    pub fn independent_channels(&self) -> bool {
        let pair_specific = |v: &Value| matches!(v.slot, Slot::Other | Slot::Channel);
        !self.reads_other
            && !self.midi
            && self.sends == 0
            && self.sidechains == 0
            && self.stems.is_empty()
            && !self.uses_sample()
            && !self.uses_bank()
            && self.impulses.iter().all(|ir| ir.channels.len() == 1)
            && self
                .stage_calls
                .iter()
                .all(|&id| self.stages[id].kernel.independent_channels())
            && !self
                .body
                .iter()
                .chain(self.functions.iter().flat_map(|f| &f.body))
                .any(|i| match i {
                    Inst::Def(_, op) => operands(op).any(pair_specific),
                    Inst::State(_, v)
                    | Inst::Write(_, v)
                    | Inst::Observe(_, v)
                    | Inst::Return(v)
                    | Inst::Output(v)
                    | Inst::BinOutput(_, v) => pair_specific(v),
                    Inst::Send(..) => true,
                })
    }
    pub fn uses_bank(&self) -> bool {
        self.body.iter().any(|i| {
            matches!(
                i,
                Inst::Def(
                    _,
                    Op::Math("zoneAt" | "zoneDuration" | "sampleRoot" | "sampleVoice", _)
                )
            )
        })
    }
    pub fn uses_sample(&self) -> bool {
        self.body
            .iter()
            .any(|i| matches!(i, Inst::Def(_, Op::Math("sampleAt" | "sampleDuration", _))))
    }
    pub fn factors(&self) -> Vec<usize> {
        match self.selector {
            None => vec![self.oversample],
            Some(index) => self.params[index]
                .choices
                .iter()
                .map(|c| c.value as usize)
                .collect(),
        }
    }
    pub fn peak_factor(&self) -> usize {
        let factors = self.factors();
        // A window or hop change can run two paths at the same maximum rate.
        if self.settings.keys().any(|&i| Some(i) != self.selector) {
            2 * factors.last().unwrap()
        } else {
            factors.into_iter().rev().take(2).sum()
        }
    }
    pub fn dynamic(&self) -> bool {
        !self.settings.is_empty()
    }
    // Primary pair adds 64 frames. Successive pairs add 8, 4, 2, 1.
    pub fn fir_delay(&self) -> usize {
        let f = *self.factors().last().unwrap();
        if f > 1 { 80 - 32 / f } else { 0 }
    }
    pub fn bells(&self) -> bool {
        self.spectrum
            .as_ref()
            .is_some_and(|s| s.output == SpectralOutput::Bells)
    }
    pub fn window_delay(&self) -> usize {
        if self.bells() {
            return 0;
        }
        let n = self.spectrum.as_ref().map_or(0, |w| w.size.max());
        // The newest 7/16 supplies output. One more sixteenth schedules the transform.
        n / 2
    }
    // Every branch of a mixed graph shares one clock, even if a single
    // large transform limits the rate multiplier for the entire graph.
    pub fn expansion_limit(&self) -> usize {
        let largest = std::iter::once(self)
            .chain(self.stage_calls.iter().map(|&i| &self.stages[i].kernel))
            .filter_map(|s| s.spectrum.as_ref().map(|w| w.size.max()))
            .max();
        largest.map_or(1, |n| (65536 / (n * self.factors().last().unwrap())).min(4))
    }
    // Custom lookahead is already present in the authored signal path.
    // Only the oversampling FIR delay participates in quality-path padding.
    pub fn fixed_latency(&self) -> usize {
        self.declared_latency + self.fir_delay()
    }
    pub fn latency_samples(&self) -> usize {
        self.fixed_latency() + self.path_latency + self.window_delay()
    }
}
