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

pub(super) enum Oversample {
    Fixed(usize),
    Select(Name, Option<usize>),
}

pub(super) struct Plugin {
    pub name: Name,
    pub code: Name,
    pub decls: Vec<Decl>,
    pub tail_seconds: Option<f64>,
    pub analysis: Vec<(Name, Name, Name)>,
    pub scripts: Vec<PathBuf>,
    pub view: Option<PathBuf>,
    pub fft_size: usize,
    pub spread: bool,
    pub oversample: Option<Oversample>,
    pub process: Option<Vec<Stmt>>,
}

#[derive(Clone)]
pub(super) enum Decl {
    Stage {
        name: Name,
        size: usize,
        spread: bool,
        body: Vec<Stmt>,
    },
    Model {
        name: Name,
        model: std::sync::Arc<super::model::Model>,
    },
    Param {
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
    Let(Option<Type>),
    Assign,
    Write,
    Observe,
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
