use super::ast::*;
use super::lexer::{self, Token, TokenKind};
use super::{Path, PathBuf, Result, Span};
use std::collections::HashMap;
use std::fs;
use std::io::Read;

const MAX_BYTES: usize = 1_048_576;
const MAX_EXPR_DEPTH: usize = 64;

pub(super) fn file(path: &Path) -> Result<Plugin> {
    overlays(path, &HashMap::new())
}

pub(super) fn overlays(path: &Path, overlays: &HashMap<PathBuf, String>) -> Result<Plugin> {
    let requested = Span::initial(path);
    let root_file = if overlays.contains_key(path) {
        path.to_owned()
    } else {
        path.canonicalize()
            .map_err(|e| requested.error("IO", e.to_string()))?
    };
    let root = root_file
        .parent()
        .ok_or_else(|| requested.error("IO", "expected a file path"))?;
    let mut reader = Reader {
        root: Some(root),
        overlays,
        bytes: 0,
        files: 0,
        stack: vec![root_file.clone()],
    };
    let mut parser = reader.open(&root_file, &requested)?;
    parser.top(&mut reader)
}

pub(super) fn memory(source: &str) -> Result<Plugin> {
    let initial = Span::initial(Path::new("<memory>"));
    if source.len() > MAX_BYTES {
        return Err(initial.error("SOURCE_LIMIT", "source exceeds 1 MiB"));
    }
    Parser::new(source, initial)?.top(&mut Reader {
        root: None,
        overlays: &HashMap::new(),
        bytes: source.len(),
        files: 1,
        stack: vec![],
    })
}

struct Reader<'a> {
    root: Option<&'a Path>,
    overlays: &'a HashMap<PathBuf, String>,
    bytes: usize,
    files: usize,
    stack: Vec<PathBuf>,
}
impl Reader<'_> {
    fn resolve(&self, value: &str, at: &Span) -> Result<PathBuf> {
        let Some(root) = self.root else {
            return Err(at.error(
                "EXTERNAL_FILE",
                "a model, view, script or include needs a file-backed plugin",
            ));
        };
        if value.is_empty() || Path::new(value).is_absolute() {
            return Err(at.error("PATH", "expected a relative file path"));
        }
        let dir = self.stack.last().and_then(|p| p.parent()).unwrap_or(root);
        let path = dir.join(value);
        let path = if self.overlays.contains_key(&path) {
            path
        } else {
            path.canonicalize()
                .map_err(|e| at.error("IO", format!("{value}: {e}")))?
        };
        if !path.starts_with(root)
            || path
                .components()
                .any(|c| c == std::path::Component::ParentDir)
        {
            return Err(at.error(
                "PATH",
                "a referenced file must stay inside the plugin folder",
            ));
        }
        if !self.overlays.contains_key(&path) && !path.is_file() {
            return Err(at.error("PATH", "expected a regular file"));
        }
        Ok(path)
    }
    fn open(&mut self, path: &Path, at: &Span) -> Result<Parser> {
        Parser::new(&self.source(path, at)?, Span::initial(path))
    }
    fn source(&mut self, path: &Path, at: &Span) -> Result<String> {
        self.files += 1;
        if self.files > 64 || self.stack.len() > 16 {
            return Err(at.error(
                "INCLUDE_LIMIT",
                "maximum 64 source files and 16 nested levels",
            ));
        }
        let mut contents = String::new();
        if let Some(value) = self.overlays.get(path) {
            if value.len() > MAX_BYTES - self.bytes {
                return Err(at.error("SOURCE_LIMIT", "combined sources exceed 1 MiB"));
            }
            contents.push_str(value);
        } else {
            if !path.is_file() {
                return Err(at.error("IO", format!("{} is not a regular file", path.display())));
            }
            fs::File::open(path)
                .and_then(|file| {
                    file.take((MAX_BYTES - self.bytes + 1) as u64)
                        .read_to_string(&mut contents)
                })
                .map_err(|e| at.error("IO", format!("{}: {e}", path.display())))?;
        }
        self.bytes += contents.len();
        if self.bytes > MAX_BYTES {
            return Err(at.error("SOURCE_LIMIT", "combined sources exceed 1 MiB"));
        }
        Ok(contents)
    }
}

mod banks;
pub mod measure;

struct Parser {
    loops: Vec<banks::Iteration>,
    remaining: usize,
    tokens: Vec<Token>,
    pos: usize,
}
impl Parser {
    fn new(source: &str, initial: Span) -> Result<Self> {
        Ok(Self {
            loops: vec![],
            remaining: 65536,
            tokens: lexer::scan(source, initial)?,
            pos: 0,
        })
    }
    fn peek(&self) -> &Token {
        &self.tokens[self.pos]
    }
    fn next(&mut self) -> Token {
        let t = self.peek().clone();
        if !matches!(t.kind, TokenKind::End) {
            self.pos += 1;
        }
        t
    }
    fn take(&mut self, value: &str) -> bool {
        let hit = match &self.peek().kind {
            TokenKind::Word(s) => s == value,
            TokenKind::Symbol(s) => *s == value,
            _ => false,
        };
        if hit {
            self.pos += 1;
        }
        hit
    }
    fn expect(&mut self, value: &str) -> Result<()> {
        if self.take(value) {
            Ok(())
        } else {
            Err(self
                .peek()
                .span
                .error("SYNTAX", format!("expected '{value}'")))
        }
    }
    fn name(&mut self) -> Result<Name> {
        let token = self.next();
        if let TokenKind::Word(text) = token.kind {
            Ok(Name {
                text,
                span: token.span,
            })
        } else {
            Err(token
                .span
                .error("IDENTIFIER", "expected an ASCII identifier"))
        }
    }
    fn text(&mut self) -> Result<(String, Span)> {
        let token = self.next();
        if let TokenKind::Text(text) = token.kind {
            Ok((text, token.span))
        } else {
            Err(token.span.error("STRING", "expected a quoted string"))
        }
    }
    fn setting(&mut self, axis: Axis) -> Result<Setting> {
        let read = |p: &mut Self| {
            let at = p.peek().span.clone();
            let value = p.literal(Some(Type::Float))?.value;
            axis.validate(value, &at)
        };
        if matches!(self.peek().kind, TokenKind::Word(_)) {
            let param = self.name()?;
            let offline = if self.take("offline") {
                Some(if matches!(self.peek().kind, TokenKind::Word(_)) {
                    Offline::Param(self.name()?)
                } else {
                    Offline::Fixed(read(self)?)
                })
            } else {
                None
            };
            Ok(Setting::Select(param, offline))
        } else {
            Ok(Setting::Fixed(read(self)?))
        }
    }
    fn param_version(&mut self) -> Result<u16> {
        if !self.take("version") {
            return Ok(1);
        }
        let at = self.peek().span.clone();
        let v = self.literal(Some(Type::Float))?.value;
        if !(1.0..=65535.0).contains(&v) || v.fract() != 0. {
            return Err(at.error("PARAM_VERSION", "expected an integer from 1 to 65535"));
        }
        Ok(v as u16)
    }

    fn choice(&mut self, name: Name, label: Option<Name>) -> Result<Decl> {
        self.expect("=")?;
        let initial = self.name()?;
        self.expect("{")?;
        let mut choices = Vec::<super::Choice>::new();
        while !self.take("}") {
            let key = self.name()?;
            self.expect("=")?;
            let value = self.literal(Some(Type::Float))?.value;
            if key.text.len() > 63 || choices.iter().any(|c| c.label == key.text) {
                return Err(key
                    .span
                    .error("CHOICE", "use unique option names of up to 63 characters"));
            }
            if choices.len() >= 64
                || choices.last().is_some_and(|c| c.value >= value)
                || choices
                    .first()
                    .is_some_and(|c| !(value - c.value).is_finite())
            {
                return Err(key.span.error(
                    "CHOICE",
                    "use 2–64 strictly increasing values with finite range",
                ));
            }
            choices.push(super::Choice {
                label: key.text,
                value,
            });
            if !self.take(",") {
                self.expect("}")?;
                break;
            }
        }
        let version = self.param_version()?;
        self.expect(";")?;
        if choices.len() < 2 {
            return Err(name.span.error("CHOICE", "provide at least two choices"));
        }
        let number = |value| Literal {
            value,
            ty: Type::Float,
        };
        let default = choices
            .iter()
            .find(|c| c.label == initial.text)
            .ok_or_else(|| {
                initial
                    .span
                    .error("CHOICE", "default must name one of the choices")
            })?;
        Ok(Decl::Param {
            mapping: super::ParamMapping {
                version,
                ..Default::default()
            },
            name,
            label,
            ty: Type::Float,
            smooth: 0.0,
            default: number(default.value),
            min: number(choices[0].value),
            max: number(choices.last().unwrap().value),
            choices,
        })
    }

    fn ty(&mut self) -> Result<Type> {
        let name = self.name()?;
        Type::from_label(&name.text).ok_or_else(|| {
            name.span
                .error("TYPE", "expected Float, Hz, ms, dB or Bool")
        })
    }
    fn literal(&mut self, expected: Option<Type>) -> Result<Literal> {
        let minus = self.take("-");
        let token = self.next();
        let value = match token.kind {
            TokenKind::Number(mut n) => {
                if minus {
                    n.value = -n.value;
                }
                n
            }
            TokenKind::Word(w) if !minus && matches!(w.as_str(), "true" | "false") => Literal {
                ty: Type::Bool,
                value: if w == "true" { 1.0 } else { 0.0 },
            },
            _ => return Err(token.span.error("LITERAL", "expected a literal value")),
        };
        if let Some(ty) = expected
            && ty != value.ty
        {
            return Err(token.span.error(
                "UNIT_MISMATCH",
                format!("expected {}, got {}", ty.label(), value.ty.label()),
            ));
        }
        Ok(value)
    }
    fn top(&mut self, reader: &mut Reader<'_>) -> Result<Plugin> {
        self.expect("plugin")?;
        let name = self.name()?;
        let (code, at) = self.text()?;
        if code.len() != 4
            || !code.as_bytes()[0].is_ascii_uppercase()
            || !code.bytes().all(|c| c.is_ascii_alphanumeric())
        {
            return Err(at.error(
                "PLUGIN_CODE",
                "plugin code needs four ASCII letters or digits, starting with an uppercase letter",
            ));
        }
        self.expect("{")?;
        let mut plugin = Plugin {
            name,
            code: Name {
                text: code,
                span: at,
            },
            decls: vec![],
            tail_seconds: None,
            latency: None,
            analysis: Vec::new(),
            scripts: Vec::new(),
            view: None,
            process: None,
            window: None,
            oversample: None,
        };
        self.parts(&mut plugin, reader, false)?;
        self.expect("}")?;
        if !matches!(self.peek().kind, TokenKind::End) {
            return Err(self
                .peek()
                .span
                .error("SYNTAX", "only one plugin may be declared"));
        }
        if plugin.process.is_none() {
            return Err(plugin.name.span.error(
                "MISSING_PROCESS",
                "plugin needs a process or spectral block",
            ));
        }
        Ok(plugin)
    }
    fn parts(
        &mut self,
        plugin: &mut Plugin,
        reader: &mut Reader<'_>,
        fragment: bool,
    ) -> Result<()> {
        while !matches!(self.peek().kind, TokenKind::End) {
            if !fragment && matches!(self.peek().kind, TokenKind::Symbol("}")) {
                break;
            }
            if plugin.decls.len() >= 2048 {
                return Err(self
                    .peek()
                    .span
                    .error("DECL_LIMIT", "too many declarations"));
            }
            let keyword = self.name()?;
            match keyword.text.as_str() {
                "include" => {
                    let (text, at) = self.text()?;
                    self.expect(";")?;
                    let path = reader.resolve(&text, &at)?;
                    if reader.stack.contains(&path) {
                        return Err(at.error("INCLUDE_CYCLE", format!("cyclic include of {text}")));
                    }
                    reader.stack.push(path.clone());
                    let mut included = reader.open(&path, &at)?;
                    included.remaining = self.remaining;
                    included.parts(plugin, reader, true)?;
                    self.remaining = included.remaining;
                    reader.stack.pop();
                }
                "impulse" => {
                    let name = self.name()?;
                    let (text, at) = self.text()?;
                    self.expect(";")?;
                    let path = reader.resolve(&text, &at)?;
                    let used: f64 = plugin
                        .decls
                        .iter()
                        .filter_map(|d| match d {
                            Decl::Impulse { ir, .. } => Some(ir.duration()),
                            _ => None,
                        })
                        .sum();
                    let ir = super::impulse::Impulse::load(path, &at)?;
                    if used + ir.duration() > 2.0 {
                        return Err(
                            at.error("IMPULSE", "combined impulse assets exceed two seconds")
                        );
                    }
                    plugin.decls.push(Decl::Impulse {
                        name,
                        ir: ir.into(),
                    });
                }
                "model" => {
                    let name = self.name()?;
                    let (text, at) = self.text()?;
                    self.expect(";")?;
                    let path = reader.resolve(&text, &at)?;
                    if !path.extension().is_some_and(|s| s == "json") {
                        return Err(at.error("MODEL_FILE", "use a local .json model"));
                    }
                    let contents = reader.source(&path, &at)?;
                    let model = super::model::Model::load(&name, path, &contents)?;
                    plugin.decls.push(Decl::Model {
                        name,
                        model: model.into(),
                    });
                }
                "script" => {
                    let (text, at) = self.text()?;
                    self.expect(";")?;
                    let path = if text.starts_with("mud:") {
                        if !matches!(text.as_str(), "mud:presets" | "mud:compare" | "mud:history") {
                            return Err(at.error(
                                "SCRIPT",
                                "use mud:presets, mud:compare, mud:history or a local JS file",
                            ));
                        }
                        PathBuf::from(text)
                    } else {
                        let path = reader.resolve(&text, &at)?;
                        if !path.extension().is_some_and(|s| s == "js") {
                            return Err(at.error("SCRIPT", "use a local .js file"));
                        }
                        path
                    };
                    if plugin.scripts.len() >= 64 || plugin.scripts.contains(&path) {
                        return Err(at.error("SCRIPT", "declare up to 64 distinct scripts"));
                    }
                    plugin.scripts.push(path);
                }
                "analysis" => {
                    self.expect("{")?;
                    while !self.take("}") {
                        let id = self.name()?;
                        if plugin.analysis.len() >= 128 {
                            return Err(id
                                .span
                                .error("ANALYSIS_LIMIT", "at most 128 analysis bindings"));
                        }
                        self.expect("=")?;
                        let operation = self.name()?;
                        self.expect("(")?;
                        let signal = self.name()?;
                        self.expect(")")?;
                        self.expect(";")?;
                        plugin.analysis.push((id, operation, signal));
                    }
                }
                "view" => {
                    if plugin.view.is_some() {
                        return Err(keyword
                            .span
                            .error("DUPLICATE_VIEW", "multiple view declarations"));
                    }
                    let (text, at) = self.text()?;
                    self.expect(";")?;
                    plugin.view = Some(reader.resolve(&text, &at)?);
                }
                "oversample" => {
                    if plugin.oversample.is_some() {
                        return Err(keyword.span.error(
                            "DUPLICATE_OVERSAMPLE",
                            "use one oversample declaration per plugin",
                        ));
                    }
                    plugin.oversample = Some(self.setting(Axis::Rate)?);
                    self.expect(";")?;
                }
                "latency" => {
                    if plugin.latency.is_some() {
                        return Err(keyword
                            .span
                            .error("DUPLICATE_LATENCY", "declare the total custom latency once"));
                    }
                    let frames = self.literal(Some(Type::Float))?.value;
                    self.expect(";")?;
                    if !(0.0..=135247.0).contains(&frames) || frames.fract() != 0.0 {
                        return Err(keyword.span.error(
                            "LATENCY_RANGE",
                            "latency must be 0 to 135247 whole host samples",
                        ));
                    }
                    plugin.latency = Some(frames as usize);
                }
                "tail" => {
                    if plugin.tail_seconds.is_some() {
                        return Err(keyword
                            .span
                            .error("DUPLICATE_TAIL", "multiple tail declarations"));
                    }
                    let ms = self.literal(Some(Type::Ms))?.value;
                    self.expect(";")?;
                    if !(0.0..=3_600_000.0).contains(&ms) {
                        return Err(keyword
                            .span
                            .error("TAIL_RANGE", "tail must be between 0ms and 3600s"));
                    }
                    plugin.tail_seconds = Some(f64::from(ms) * 0.001);
                }
                "param" => {
                    let name = self.name()?;
                    let label = if matches!(self.peek().kind, TokenKind::Text(_)) {
                        let (text, span) = self.text()?;
                        Some(Name { text, span })
                    } else {
                        None
                    };
                    self.expect(":")?;
                    if self.take("Choice") {
                        plugin.decls.push(self.choice(name, label)?);
                        continue;
                    }
                    let ty = self.ty()?;
                    if ty == Type::Bool {
                        return Err(name
                            .span
                            .error("PARAM_TYPE", "parameters need a numeric type"));
                    }
                    self.expect("=")?;
                    let default = self.literal(Some(ty))?;
                    self.expect("in")?;
                    let min = self.literal(Some(ty))?;
                    self.expect("..")?;
                    let max = self.literal(Some(ty))?;
                    let logarithmic = self.take("log");
                    if logarithmic && min.value <= 0. {
                        return Err(name
                            .span
                            .error("PARAM_LOG", "a logarithmic range needs a positive minimum"));
                    }
                    let step = if !logarithmic && self.take("step") {
                        let step = self.literal(Some(ty))?.value;
                        let ticks =
                            |x: f32| (f64::from(x) - f64::from(min.value)) / f64::from(step);
                        let aligned = |n: f64| (n - n.round()).abs() <= 1e-6 * n.abs().max(1.);
                        if step <= 0.
                            || min.value + step == min.value
                            || max.value - step == max.value
                            || !(1.0..=65535.0).contains(&ticks(max.value).round())
                            || !aligned(ticks(max.value))
                            || !aligned(ticks(default.value))
                        {
                            return Err(name.span.error("PARAM_STEP", "use 1 to 65535 equal steps that include the default and both endpoints"));
                        }
                        step
                    } else {
                        0.
                    };
                    let smooth = if self.take("smooth") {
                        self.literal(Some(Type::Ms))?.value
                    } else {
                        0.0
                    };
                    let version = self.param_version()?;
                    self.expect(";")?;
                    if min.value >= max.value || !(max.value - min.value).is_finite() {
                        return Err(name.span.error(
                            "PARAM_RANGE",
                            "parameter range must be increasing with finite width",
                        ));
                    }
                    if !(min.value..=max.value).contains(&default.value) {
                        return Err(name
                            .span
                            .error("PARAM_DEFAULT", "parameter default is outside its range"));
                    }
                    if !(0.0..=60_000.0).contains(&smooth) {
                        return Err(name
                            .span
                            .error("SMOOTH_RANGE", "smoothing must be between 0ms and 60s"));
                    }
                    plugin.decls.push(Decl::Param {
                        mapping: super::ParamMapping {
                            logarithmic,
                            step,
                            version,
                        },
                        name,
                        label,
                        ty,
                        default,
                        min,
                        max,
                        smooth,
                        choices: Vec::new(),
                    });
                }
                "buffer" => {
                    let name = self.name()?;
                    let names = self.bank(name.clone())?;
                    self.expect("=")?;
                    let ms = self.buffer_size(&name)?.value;
                    self.expect(";")?;
                    plugin
                        .decls
                        .extend(names.into_iter().map(|name| Decl::Buffer { name, ms }));
                }
                "state" => {
                    let name = self.name()?;
                    let names = self.bank(name)?;
                    let ty = if self.take(":") {
                        Some(self.ty()?)
                    } else {
                        None
                    };
                    self.expect("=")?;
                    if ty.is_none() && self.take("{") {
                        self.record(&names, &mut plugin.decls)?;
                        continue;
                    }
                    let initial = self.literal(ty)?;
                    self.expect(";")?;
                    plugin
                        .decls
                        .extend(names.into_iter().map(|name| Decl::State { name, initial }));
                }
                "fn" => {
                    let name = self.name()?;
                    self.expect("(")?;
                    let mut args = vec![];
                    if !self.take(")") {
                        loop {
                            if args.len() >= 32 {
                                return Err(name
                                    .span
                                    .error("ARITY", "at most 32 function arguments"));
                            }
                            let arg = self.name()?;
                            self.expect(":")?;
                            args.push((arg, self.ty()?));
                            if self.take(")") {
                                break;
                            }
                            self.expect(",")?;
                        }
                    }
                    self.expect("->")?;
                    let result = self.ty()?;
                    let body = self.body()?;
                    plugin.decls.push(Decl::Function {
                        name,
                        args,
                        result,
                        body,
                    });
                }
                "process" | "spectral" => {
                    if keyword.text == "spectral" {
                        // A lone word is a size selector. Two operands name
                        // a callable transform followed by its size.
                        let named = matches!(self.peek().kind, TokenKind::Word(_))
                            && match self.tokens.get(self.pos + 1).map(|t| &t.kind) {
                                Some(TokenKind::Number(_)) => true,
                                Some(TokenKind::Word(s)) => {
                                    !matches!(s.as_str(), "spread" | "overlap" | "offline")
                                }
                                _ => false,
                            };
                        let name = if named { Some(self.name()?) } else { None };
                        let size = self.setting(Axis::Size)?;
                        let overlap = if self.take("overlap") {
                            self.setting(Axis::Overlap)?
                        } else {
                            Setting::Fixed(4)
                        };
                        let window = Window {
                            size,
                            overlap,
                            spread: self.take("spread"),
                        };
                        if let Some(name) = name {
                            plugin.decls.push(Decl::Stage {
                                name,
                                window,
                                body: self.body()?,
                            });
                            continue;
                        }
                        plugin.window = Some(window);
                    }
                    if plugin.process.is_some() {
                        return Err(keyword.span.error(
                            "DUPLICATE_PROCESS",
                            "use one process or spectral block per plugin",
                        ));
                    }
                    plugin.process = Some(self.body()?);
                }
                other => {
                    return Err(keyword
                        .span
                        .error("DECLARATION", format!("unknown declaration '{other}'")));
                }
            }
            if plugin.decls.len() > 2048 {
                return Err(keyword.span.error(
                    "DECL_LIMIT",
                    "too many declarations including bank elements",
                ));
            }
        }
        Ok(())
    }
    fn buffer_size(&mut self, name: &Name) -> Result<Literal> {
        let size = self.literal(Some(Type::Ms))?;
        if size.value <= 0.0 || size.value > 60_000.0 {
            return Err(name.span.error(
                "BUFFER_SIZE",
                "buffer length must be positive and no longer than 60s",
            ));
        }
        Ok(size)
    }
    fn body(&mut self) -> Result<Vec<Stmt>> {
        let mut body = vec![];
        self.statements(&mut body)?;
        Ok(body)
    }
    fn statements(&mut self, body: &mut Vec<Stmt>) -> Result<()> {
        self.expect("{")?;
        while !self.take("}") {
            if matches!(self.peek().kind, TokenKind::End) {
                return Err(self
                    .peek()
                    .span
                    .error("SYNTAX", "missing '}' at end of block"));
            }
            if body.len() >= 4096 {
                return Err(self
                    .peek()
                    .span
                    .error("STMT_LIMIT", "too many statements in one block"));
            }
            let start = self.pos;
            let word = self.name()?;
            let (mut name, kind) = match word.text.as_str() {
                "for" => {
                    self.iteration(body)?;
                    continue;
                }
                "state" | "buffer" => {
                    if !self.loops.is_empty() {
                        return Err(word
                            .span
                            .error("STATE", "declare a state or buffer bank before the loop"));
                    }
                    let buffer = word.text == "buffer";
                    let name = self.name()?;
                    let names = self.bank(name)?;
                    if names.len() + body.len() > 4096 {
                        return Err(word
                            .span
                            .error("STMT_LIMIT", "too many statements including bank elements"));
                    }
                    let ty = if !buffer && self.take(":") {
                        Some(self.ty()?)
                    } else {
                        None
                    };
                    self.expect("=")?;
                    let span = self.peek().span.clone();
                    let initial = if buffer {
                        self.buffer_size(&word)?
                    } else {
                        self.literal(ty)?
                    };
                    let expr_end = self.tokens[self.pos - 1].span.end;
                    self.expect(";")?;
                    for name in names {
                        body.push(Stmt {
                            name,
                            kind: if buffer {
                                Statement::Buffer(initial.value)
                            } else {
                                Statement::State(initial)
                            },
                            expr_start: span.start,
                            expr_end,
                            expr: Expr {
                                span: span.clone(),
                                kind: ExprKind::Literal(initial),
                            },
                        });
                    }
                    continue;
                }
                "let" => {
                    let mutable = matches!(
                        self.tokens.get(self.pos + 1).map(|t| &t.kind),
                        Some(TokenKind::Word(_))
                    ) && self.take("mut");
                    let name = self.name()?;
                    let ty = if self.take(":") {
                        Some(self.ty()?)
                    } else {
                        None
                    };
                    self.expect("=")?;
                    (
                        name,
                        if mutable {
                            Statement::Mutable(ty)
                        } else {
                            Statement::Let(ty)
                        },
                    )
                }
                "sendNote" | "sendCC" if matches!(self.peek().kind, TokenKind::Symbol("(")) => {
                    self.pos -= 1;
                    (word, Statement::Send)
                }
                // Like other builtin names, write can also name a state cell.
                "write" if self.take("(") => {
                    let name = self.name()?;
                    let name = self.access(name)?;
                    self.expect(",")?;
                    (name, Statement::Write)
                }
                "observe" | "stem" | "return" if !self.loops.is_empty() => {
                    return Err(word.span.error(
                        "LOOP_EFFECT",
                        "declare observations, stems and return values after the loop",
                    ));
                }
                "observe" | "stem" => {
                    let name = self.name()?;
                    self.expect("=")?;
                    (
                        name,
                        if word.text == "stem" {
                            Statement::Stem
                        } else {
                            Statement::Observe
                        },
                    )
                }
                "return" => (word, Statement::Return),
                _ => {
                    let name = self.access(word)?;
                    self.expect("=")?;
                    (name, Statement::Assign)
                }
            };
            let expr_start = self.peek().span.start;
            let expr = self.expr(0, 0)?.0;
            let expr_end = self.tokens[self.pos - 1].span.end;
            if matches!(kind, Statement::Write) {
                self.expect(")")?;
            }
            self.expect(";")?;
            if !self.loops.is_empty() {
                self.charge(self.pos - start, &name.span)?;
                if matches!(kind, Statement::Let(_) | Statement::Mutable(_)) {
                    self.loop_binding(&mut name, body.len())?;
                }
            }
            body.push(Stmt {
                name,
                kind,
                expr,
                expr_start,
                expr_end,
            });
        }
        Ok(())
    }
    /// The second result bounds the actual tree height, including flat left folds.
    fn expr(&mut self, min_bp: u8, depth: usize) -> Result<(Expr, usize)> {
        if depth >= MAX_EXPR_DEPTH {
            return Err(self
                .peek()
                .span
                .error("EXPR_LIMIT", "expression is too deep, factor it into lets"));
        }
        let t = self.next();
        let mut height = 1;
        let kind = match t.kind {
            TokenKind::Number(v) => ExprKind::Literal(v),
            TokenKind::Word(w) if self.take("(") => {
                let args = self.arguments(&t.span, vec![], &mut height, depth)?;
                ExprKind::Call(w, args)
            }
            TokenKind::Word(w) if matches!(w.as_str(), "true" | "false") => {
                ExprKind::Literal(Literal {
                    ty: Type::Bool,
                    value: if w == "true" { 1.0 } else { 0.0 },
                })
            }
            TokenKind::Word(w) => self.reference(w, t.span.clone())?,
            TokenKind::Symbol(op @ ("!" | "-" | "+")) => {
                let (e, h) = self.expr(7, depth + 1)?;
                height = h + 1;
                ExprKind::Unary(op, Box::new(e))
            }
            TokenKind::Symbol("(") => {
                let (e, h) = self.expr(0, depth + 1)?;
                self.expect(")")?;
                height = h;
                return self.infix(e, height, min_bp, depth);
            }
            _ => return Err(t.span.error("EXPRESSION", "expected an expression")),
        };
        self.infix(Expr { span: t.span, kind }, height, min_bp, depth)
    }
    fn arguments(
        &mut self,
        at: &Span,
        mut args: Vec<Expr>,
        height: &mut usize,
        depth: usize,
    ) -> Result<Vec<Expr>> {
        if !self.take(")") {
            loop {
                if args.len() >= 32 {
                    return Err(at.error("ARITY", "at most 32 arguments"));
                }
                let (expr, h) = self.expr(0, depth + 1)?;
                *height = (*height).max(h + 1);
                args.push(expr);
                if self.take(")") {
                    break;
                }
                self.expect(",")?;
            }
        }
        Ok(args)
    }

    fn infix(
        &mut self,
        mut left: Expr,
        mut height: usize,
        min_bp: u8,
        depth: usize,
    ) -> Result<(Expr, usize)> {
        while let TokenKind::Symbol(op) = self.peek().kind {
            // The pipe disappears here. A |> f(B) and f(A, B) have identical evaluation and types.
            if op == "|>" && min_bp == 0 {
                self.next();
                let name = self.name()?;
                height += 1;
                let mut args = vec![left];
                if self.take("(") {
                    args = self.arguments(&name.span, args, &mut height, depth)?;
                }
                if height > MAX_EXPR_DEPTH {
                    return Err(name
                        .span
                        .error("EXPR_LIMIT", "expression is too deep, factor it into lets"));
                }
                left = Expr {
                    span: name.span,
                    kind: ExprKind::Call(name.text, args),
                };
                continue;
            }
            let bp = match op {
                "||" => 1,
                "&&" => 2,
                "==" | "!=" => 3,
                "<" | ">" | "<=" | ">=" => 4,
                "+" | "-" => 5,
                "*" | "/" | "%" => 6,
                _ => break,
            };
            if bp < min_bp {
                break;
            }
            let span = self.next().span;
            let (right, h) = self.expr(bp + 1, depth + 1)?;
            height = 1 + height.max(h);
            if height > MAX_EXPR_DEPTH {
                return Err(span.error("EXPR_LIMIT", "expression is too deep, factor it into lets"));
            }
            left = Expr {
                span,
                kind: ExprKind::Binary(op, Box::new(left), Box::new(right)),
            };
        }
        if height > MAX_EXPR_DEPTH {
            return Err(left
                .span
                .error("EXPR_LIMIT", "expression is too deep, factor it into lets"));
        }
        Ok((left, height))
    }
}
