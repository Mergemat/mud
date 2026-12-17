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
    Side(bool),
    Midi(usize),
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
    Infer {
        model: usize,
        offset: usize,
        args: Vec<Value>,
    },
    Read(usize, Value),
    BinRead(&'static str, Value),
    Phase(usize, Value),
}
#[derive(Clone)]
pub(super) enum Inst {
    Def(Value, Op),
    State(usize, Value),
    Write(usize, Value),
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
    pub uses_bins: bool,
    pub reads_other: bool,
    pub args: Vec<Type>,
    pub result: Type,
    pub body: Vec<Inst>,
}
#[derive(Default)]
pub(super) struct Program {
    pub sidechain: bool,
    pub midi: bool,
    pub reads_other: bool,
    pub fft_size: usize,
    pub spread: bool,
    pub oversample: usize,
    pub selector: Option<usize>,
    pub offline: Option<usize>,
    pub params: Vec<Param>,
    pub models: Vec<std::sync::Arc<super::model::Model>>,
    pub hidden: usize,
    pub observations: Vec<String>,
    pub published: Vec<usize>,
    pub symbols: Vec<serde_json::Value>,
    pub states: Vec<Literal>,
    pub buffers: Vec<f32>,
    pub phases: usize,
    pub functions: Vec<Function>,
    pub body: Vec<Inst>,
}

pub(super) fn valid_factor(value: f32) -> bool {
    matches!(value, 1.0 | 2.0 | 4.0 | 8.0 | 16.0 | 32.0)
}

impl Program {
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
        self.factors().into_iter().rev().take(2).sum()
    }
    // Primary pair adds 64 frames. Successive pairs add 8, 4, 2, 1.
    pub fn latency_samples(&self) -> usize {
        match *self.factors().last().unwrap() {
            factor if factor >= 2 => 80 - 32 / factor,
            // Forward, seven bin ranges and inverse. The inverse lands
            // eight equal intervals after the input hop. At the largest
            // size each interval is one 32-sample callback.
            _ if self.spread => self.fft_size + 8 * (self.fft_size / 256).max(1),
            _ => self.fft_size,
        }
    }
}
