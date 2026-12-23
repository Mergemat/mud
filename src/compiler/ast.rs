use super::{PathBuf, Span};

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub(super) enum Type {
    Float,
    Hz,
    Ms,
    Db,
    Bool,
}
impl Type {
    pub fn from_label(label: &str) -> Option<Self> {
        [Self::Float, Self::Hz, Self::Ms, Self::Db, Self::Bool]
            .into_iter()
            .find(|ty| ty.label() == label)
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Float => "Float",
            Self::Hz => "Hz",
            Self::Ms => "ms",
            Self::Db => "dB",
            Self::Bool => "Bool",
        }
    }
}
#[derive(Debug, Clone)]
pub(super) struct Name {
    pub text: String,
    pub span: Span,
}

#[derive(Debug, Copy, Clone)]
pub(super) struct Literal {
    pub value: f32,
    pub ty: Type,
}

#[derive(Clone, Copy)]
pub(super) enum Axis {
    Rate,
    Size,
    Overlap,
}
impl Axis {
    pub fn validate(self, x: f32, at: &Span) -> super::Result<usize> {
        let n = x as usize;
        let (min, max, code, msg) = match self {
            Self::Rate => (
                1,
                32,
                "OVERSAMPLE",
                "use an oversampling factor of 1, 2, 4, 8, 16 or 32",
            ),
            Self::Size => (
                64,
                8192,
                "FFT_SIZE",
                "use a power of two from 64 to 8192 for the FFT",
            ),
            Self::Overlap => (4, 16, "FFT_OVERLAP", "use 4, 8 or 16 overlapping windows"),
        };
        if (min..=max).contains(&n) && n.is_power_of_two() && n as f32 == x {
            Ok(n)
        } else {
            Err(at.error(code, msg))
        }
    }
    pub fn code(self) -> &'static str {
        match self {
            Self::Rate => "OVERSAMPLE",
            Self::Size => "FFT_SIZE",
            Self::Overlap => "FFT_OVERLAP",
        }
    }
}

#[derive(Clone)]
pub(super) struct Window {
    pub size: Setting,
    pub overlap: Setting,
    pub spread: bool,
}

#[derive(Clone)]
pub(super) enum Offline {
    Fixed(usize),
    Param(Name),
}
#[derive(Clone)]
pub(super) enum Setting {
    Fixed(usize),
    Select(Name, Option<Offline>),
}

pub(super) struct Plugin {
    pub name: Name,
    pub code: Name,
    pub decls: Vec<Decl>,
    pub tail_seconds: Option<f64>,
    pub latency: Option<usize>,
    pub analysis: Vec<(Name, Name, Name)>,
    pub scripts: Vec<PathBuf>,
    pub view: Option<PathBuf>,
    pub window: Option<Window>,
    pub oversample: Option<Setting>,
    pub process: Option<Vec<Stmt>>,
}

#[derive(Clone)]
pub(super) enum Decl {
    Stage {
        name: Name,
        window: Window,
        body: Vec<Stmt>,
    },
    Impulse {
        name: Name,
        ir: std::sync::Arc<super::impulse::Impulse>,
    },
    Model {
        name: Name,
        model: std::sync::Arc<super::model::Model>,
    },
    Param {
        mapping: super::ParamMapping,
        name: Name,
        label: Option<Name>,
        ty: Type,
        default: Literal,
        min: Literal,
        max: Literal,
        smooth: f32,
        choices: Vec<super::Choice>,
    },
    State {
        name: Name,
        initial: Literal,
    },
    Buffer {
        name: Name,
        ms: f32,
    },
    Function {
        name: Name,
        args: Vec<(Name, Type)>,
        result: Type,
        body: Vec<Stmt>,
    },
}
impl Decl {
    pub fn name(&self) -> &Name {
        match self {
            Decl::Stage { name, .. }
            | Decl::Model { name, .. }
            | Decl::Impulse { name, .. }
            | Decl::Param { name, .. }
            | Decl::State { name, .. }
            | Decl::Buffer { name, .. }
            | Decl::Function { name, .. } => name,
        }
    }
}

#[derive(Clone)]
pub(super) struct Stmt {
    pub name: Name,
    pub kind: Statement,
    pub expr: Expr,
    pub expr_start: usize,
    pub expr_end: usize,
}

#[derive(Clone, Copy)]
pub(super) enum Statement {
    State(Literal),
    Buffer(f32),
    Let(Option<Type>),
    Mutable(Option<Type>),
    Assign,
    Write,
    Send,
    Observe,
    Stem,
    Return,
}

#[derive(Clone)]
pub(super) struct Expr {
    pub span: Span,
    pub kind: ExprKind,
}
#[derive(Clone)]
pub(super) enum ExprKind {
    Literal(Literal),
    Var(String),
    Unary(&'static str, Box<Expr>),
    Binary(&'static str, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
}
