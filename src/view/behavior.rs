//! A small numeric TypeScript subset. Emit code only from checked operations.
//! Canvas fields may be shared within an editor or local to a single layer.
use super::{Param, source::Cursor};
use anyhow::Result;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy)]
struct Var {
    size: usize,
    mutable: bool,
    field: bool,
}
// Collect only handlers linked to live layers. A static Canvas waits for
// the parameters it reads instead of starting a perpetual animation loop.
#[derive(Default)]
pub(super) struct Usage {
    pub audio: bool,
    pub notes: bool,
    pub scalar: bool,
    pub fft: bool,
    pub history: bool,
    pub clock: bool,
    pub params: BTreeSet<usize>,
    pub bound: bool,
    pub effect: bool,
    pub edits: bool,
    pub draws: bool,
}

#[derive(Default)]
pub(super) struct Program {
    fields: BTreeMap<String, Var>,
    pub handlers: BTreeMap<String, usize>,
    pub native: String,
    pub web: String,
    pub usage: Vec<Usage>,
    slots: usize,
}

impl Program {
    pub fn field(&mut self, at: &mut Cursor<'_>, mutable: bool) -> Result<()> {
        let name = ident(at)?;
        if self.fields.contains_key(&name) || self.handlers.contains_key(&name) {
            return Err(at.error("duplicate state name"));
        }
        if take(at, ":")? {
            token(at, "number")?;
        }
        token(at, "=")?;
        let size;
        if take(at, "new")? {
            let ty = ident(at)?;
            if !matches!(ty.as_str(), "Float32Array" | "Float64Array") {
                return Err(at.error("use a fixed Float32Array or Float64Array"));
            }
            token(at, "(")?;
            size = count(at, 65536)?;
            token(at, ")")?;
            let cpp = if ty == "Float32Array" {
                "float"
            } else {
                "double"
            };
            self.native
                .push_str(&format!("std::array<{cpp},{size}> v_{name}{{}};\n"));
            self.web
                .push_str(&format!("const v_{name}=new {ty}({size});\n"));
        } else {
            size = 0;
            let x = number(at)?;
            self.native.push_str(&format!("double v_{name}={x:?};\n"));
            self.web.push_str(&format!("let v_{name}={x:?};\n"));
        }
        token(at, ";")?;
        self.slots += size.max(1);
        if self.slots > 65536 || self.fields.len() >= 256 {
            return Err(at.error("editor state exceeds 65536 numbers or 256 fields"));
        }
        self.fields.insert(
            name,
            Var {
                size,
                mutable: mutable || size > 0,
                field: true,
            },
        );
        Ok(())
    }
    pub fn handler(&mut self, at: &mut Cursor<'_>, name: String, params: &[Param]) -> Result<()> {
        let ctx = ident(at)?;
        token(at, ":")?;
        token(at, "Canvas2D")?;
        token(at, ")")?;
        if take(at, ":")? {
            token(at, "void")?;
        }
        let index = self.handlers.len() + 1;
        if self.fields.contains_key(&name)
            || self.fields.contains_key(&ctx)
            || self.handlers.insert(name, index).is_some()
            || index > 64
        {
            return Err(at.error("duplicate or shadowed name, or more than 64 handlers"));
        }
        let mut f = Body {
            at: *at,
            params,
            ctx: &ctx,
            vars: self.fields.clone(),
            work: 0,
            usage: Usage::default(),
            depth: 0,
        };
        let Dual(native, web) = f.block(1)?;
        if f.work > 65536 {
            return Err(at.error("callback exceeds 65536 operations after expanding loops"));
        }
        self.native
            .push_str(&format!("template<class C> void f{index}(C& c) {native}\n"));
        self.web.push_str(&format!("function f{index}(c) {web}\n"));
        self.usage.push(f.usage);
        *at = f.at;
        Ok(())
    }
    pub fn state_size(&self) -> (usize, usize) {
        (self.fields.len(), self.slots)
    }
    pub fn defines(&self, name: &str) -> bool {
        self.fields.contains_key(name) || self.handlers.contains_key(name)
    }
}
fn take(at: &mut Cursor<'_>, s: &str) -> Result<bool> {
    at.skip()?;
    Ok(at.eat(s))
}
fn token(at: &mut Cursor<'_>, s: &str) -> Result<()> {
    at.skip()?;
    at.expect(s)
}
fn ident(at: &mut Cursor<'_>) -> Result<String> {
    at.skip()?;
    let n = at
        .rest()
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
        .count();
    if n == 0 || n > 96 || at.rest().as_bytes()[0].is_ascii_digit() {
        return Err(at.error("expected identifier"));
    }
    let id = at.rest()[..n].to_owned();
    at.pos += n;
    Ok(id)
}
fn number(at: &mut Cursor<'_>) -> Result<f64> {
    at.skip()?;
    let start = at.pos;
    at.eat("-");
    let mut dot = false;
    while let Some(b) = at.rest().as_bytes().first() {
        if !b.is_ascii_digit() && (*b != b'.' || std::mem::replace(&mut dot, true)) {
            break;
        }
        at.pos += 1;
    }
    if at.eat("e") || at.eat("E") {
        if !at.eat("+") {
            at.eat("-");
        }
        at.pos += at.rest().bytes().take_while(u8::is_ascii_digit).count();
    }
    at.source[start..at.pos]
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
        .ok_or_else(|| at.error("expected a finite number"))
}
fn count(at: &mut Cursor<'_>, limit: usize) -> Result<usize> {
    let n = number(at)?;
    if n < 1. || n.fract() != 0. || n > limit as f64 {
        return Err(at.error(format!("expected a constant integer from 1 to {limit}")));
    }
    Ok(n as usize)
}

struct Dual(String, String);
impl Dual {
    fn same(s: impl Into<String>) -> Self {
        let s = s.into();
        Self(s.clone(), s)
    }
    fn push_both(&mut self, s: &str) {
        self.0.push_str(s);
        self.1.push_str(s);
    }
    fn push(&mut self, other: &Self) {
        self.0.push_str(&other.0);
        self.1.push_str(&other.1);
    }
}

struct Body<'a, 'b> {
    at: Cursor<'a>,
    params: &'b [Param],
    ctx: &'b str,
    vars: BTreeMap<String, Var>,
    work: usize,
    usage: Usage,
    depth: usize,
}
impl Body<'_, '_> {
    fn block(&mut self, scale: usize) -> Result<Dual> {
        token(&mut self.at, "{")?;
        self.depth += 1;
        if self.depth > 24 || scale > 65536 {
            return Err(self.at.error("callback block or loop limit exceeded"));
        }
        let scope = self.vars.clone();
        let mut out = Dual::same("{\n");
        while !take(&mut self.at, "}")? {
            let name = ident(&mut self.at)?;
            self.work += scale;
            if self.work > 65536 {
                return Err(self
                    .at
                    .error("callback exceeds 65536 operations after expanding loops"));
            }
            match name.as_str() {
                "if" => {
                    token(&mut self.at, "(")?;
                    let cond = self.expr(0, 0)?;
                    token(&mut self.at, ")")?;
                    let then_block = self.block(scale)?;
                    out.0 += &format!("if({}){}", cond.0, then_block.0);
                    out.1 += &format!("if({}){}", cond.1, then_block.1);
                    if take(&mut self.at, "else")? {
                        out.push_both("else ");
                        out.push(&self.block(scale)?);
                    }
                    continue;
                }
                "for" => {
                    token(&mut self.at, "(")?;
                    token(&mut self.at, "let")?;
                    let i = ident(&mut self.at)?;
                    self.declare(&i, false)?;
                    token(&mut self.at, "=")?;
                    let start = number(&mut self.at)?;
                    token(&mut self.at, ";")?;
                    token(&mut self.at, &i)?;
                    token(&mut self.at, "<")?;
                    let n = count(&mut self.at, 16384)?;
                    if start < 0. || start.fract() != 0. || start >= n as f64 {
                        return Err(self
                            .at
                            .error("use a nonnegative integer start below the loop bound"));
                    }
                    let start = start as usize;
                    token(&mut self.at, ";")?;
                    let prefix = take(&mut self.at, "++")?;
                    token(&mut self.at, &i)?;
                    if !prefix {
                        token(&mut self.at, "++")?;
                    }
                    token(&mut self.at, ")")?;
                    let body = self.block(scale * (n - start))?;
                    out.0 += &format!("for(double v_{i}={start};v_{i}<{n};++v_{i}){}", body.0);
                    out.1 += &format!("for(let v_{i}={start};v_{i}<{n};++v_{i}){}", body.1);
                    self.vars.remove(&i);
                    continue;
                }
                "let" | "const" => {
                    let id = ident(&mut self.at)?;
                    if take(&mut self.at, ":")? {
                        token(&mut self.at, "number")?;
                    }
                    token(&mut self.at, "=")?;
                    let val = self.expr(0, 0)?;
                    self.declare(&id, name == "let")?;
                    out.0 += &format!("double v_{id}={}", val.0);
                    out.1 += &format!("let v_{id}={}", val.1);
                }
                "return" => out.push_both("return"),
                _ if name == self.ctx => {
                    token(&mut self.at, ".")?;
                    let method = ident(&mut self.at)?;
                    let n = match method.as_str() {
                        "useInk" | "useTrack" | "useFill" | "blit" | "blitNearest" => 0,
                        "raster" => 2,
                        "pixel" => 3,
                        "beginPath" | "closePath" | "fill" | "save" | "restore" | "clip"
                        | "fillEvenOdd" | "clipEvenOdd" => 0,
                        "rotate" | "stroke" | "alpha" | "blur" => 1,
                        "moveTo" | "lineTo" | "translate" | "scale" | "set" | "uniform" => 2,
                        "circle" | "radialGradient" | "fillUnder" => 3,
                        "rect" | "fillRect" | "quadraticCurveTo" | "color" | "text" | "value"
                        | "linearGradient" | "ellipse" => 4,
                        "arc" | "roundRect" | "stop" | "glow" => 5,
                        "bezierCurveTo" => 6,
                        "shadow" => 7,
                        _ => {
                            return Err(self
                                .at
                                .error(format!("unknown Canvas2D command {method}")));
                        }
                    };
                    if method == "set" || method == "uniform" {
                        self.usage.effect = true;
                        self.usage.edits |= method == "set";
                    } else {
                        self.usage.draws = true;
                    }
                    let args = self.args(&method, n, 0)?;
                    out.0 += &format!("c.{method}({})", args.0);
                    out.1 += &format!("c.{method}({})", args.1);
                }
                _ => {
                    let var = self.variable(&name)?;
                    if !var.mutable {
                        return Err(self.at.error("assignment to a constant"));
                    }
                    self.usage.effect |= var.field;
                    let left = self.access(&name, var, 0)?;
                    self.at.skip()?;
                    let op = ["+=", "-=", "*=", "/=", "%=", "="]
                        .into_iter()
                        .find(|s| self.at.eat(s))
                        .ok_or_else(|| self.at.error("expected assignment"))?;
                    let right = self.expr(0, 0)?;
                    if op == "%=" {
                        // Evaluate an indexed assignment target just once.
                        out.0 += &format!(
                            "{{auto& dst={};dst=std::fmod(double(dst),double({}));}}",
                            left.0, right.0
                        );
                    } else {
                        out.0 += &format!("{}{op}{}", left.0, right.0);
                    }
                    out.1 += &format!("{}{op}{}", left.1, right.1);
                }
            }
            token(&mut self.at, ";")?;
            out.push_both(";\n");
        }
        self.vars = scope;
        self.depth -= 1;
        out.push_both("}\n");
        Ok(out)
    }

    fn declare(&mut self, name: &str, mutable: bool) -> Result<()> {
        if self.vars.len() >= 512
            || self.vars.contains_key(name)
            || name == self.ctx
            || matches!(name, "Math" | "params")
        {
            return Err(self
                .at
                .error("duplicate, shadowed or excessive local declarations"));
        }
        self.vars.insert(
            name.into(),
            Var {
                size: 0,
                mutable,
                field: false,
            },
        );
        Ok(())
    }
    fn variable(&self, name: &str) -> Result<Var> {
        self.vars
            .get(name)
            .copied()
            .ok_or_else(|| self.at.error(format!("unknown variable {name}")))
    }
    fn access(&mut self, name: &str, v: Var, depth: usize) -> Result<Dual> {
        let mut out = Dual::same(format!("v_{name}"));
        if v.size > 0 {
            token(&mut self.at, "[")?;
            let k = self.expr(0, depth + 1)?;
            token(&mut self.at, "]")?;
            out.0 += &format!("[c.index({},{})]", k.0, v.size);
            out.1 += &format!("[c.index({},{})]", k.1, v.size);
        }
        Ok(out)
    }

    fn args(&mut self, method: &str, n: usize, depth: usize) -> Result<Dual> {
        token(&mut self.at, "(")?;
        let (mut native, mut web) = (Vec::with_capacity(n), Vec::with_capacity(n));
        for k in 0..n {
            if k != 0 {
                token(&mut self.at, ",")?;
            }
            if k == 0 && matches!(method, "get" | "set" | "normalized") {
                let owner = ident(&mut self.at)?;
                token(&mut self.at, ".")?;
                let id = ident(&mut self.at)?;
                if owner == self.ctx && id == "param" {
                    self.usage.bound = true;
                    native.push("c.param".to_owned());
                    web.push("c.param".to_owned());
                    continue;
                }
                if owner != "params" {
                    return Err(self
                        .at
                        .error("expected params.name or the bound Canvas parameter"));
                }
                let i = self
                    .params
                    .iter()
                    .position(|p| p.id == id)
                    .ok_or_else(|| self.at.error(format!("unknown parameter params.{id}")))?;
                if method != "set" {
                    self.usage.params.insert(i);
                }
                let s = i.to_string();
                native.push(s.clone());
                web.push(s);
            } else if k == 0 && method == "text" {
                self.at.skip()?;
                let s = self.at.quoted()?;
                if s.len() > 512
                    || s.chars().any(|c| {
                        c.is_control() || matches!(c, '\\' | '<' | '>' | '\u{2028}' | '\u{2029}')
                    })
                {
                    return Err(self.at.error("expected plain text up to 512 bytes"));
                }
                let quoted = serde_json::to_string(s)?;
                native.push(quoted.clone());
                web.push(quoted);
            } else {
                let arg = self.expr(0, depth + 1)?;
                native.push(arg.0);
                web.push(arg.1);
            }
        }
        token(&mut self.at, ")")?;
        Ok(Dual(native.join(","), web.join(",")))
    }

    fn expr(&mut self, min: u8, depth: usize) -> Result<Dual> {
        if depth > 40 {
            return Err(self.at.error("expression too deep"));
        }
        self.at.skip()?;
        let mut left = if self.at.eat("(") {
            let x = self.expr(0, depth + 1)?;
            token(&mut self.at, ")")?;
            Dual(format!("({})", x.0), format!("({})", x.1))
        } else if self.at.eat("-") {
            let x = self.expr(7, depth + 1)?;
            Dual(format!("(-{})", x.0), format!("(-{})", x.1))
        } else if self.at.eat("!") {
            let x = self.expr(7, depth + 1)?;
            Dual(format!("((!{})?1.0:0.0)", x.0), format!("((!{})?1.0:0.0)", x.1))
        } else if self
            .at
            .rest()
            .starts_with(|c: char| c.is_ascii_digit() || c == '.')
        {
            Dual::same(format!("{:?}", number(&mut self.at)?))
        } else {
            let name = ident(&mut self.at)?;
            if name == self.ctx || name == "Math" {
                token(&mut self.at, ".")?;
                let f = ident(&mut self.at)?;
                if name == "Math" {
                    if f == "PI" {
                        Dual::same("3.141592653589793")
                    } else {
                        let n = match f.as_str() {
                            "sin" | "cos" | "tan" | "sqrt" | "abs" | "floor" | "ceil" | "round"
                            | "exp" | "log" | "log2" | "log10" | "asin" | "acos" | "atan"
                            | "tanh" => 1,
                            "min" | "max" | "pow" | "atan2" | "hypot" => 2,
                            _ => return Err(self.at.error(format!("unsupported Math.{f}"))),
                        };
                        let args = self.args(&f, n, depth)?;
                        let cpp = if f == "round" {
                            // JS rounds ties toward +infinity. modf preserves negative
                            // zero and avoids rounding x + 0.5 across a boundary.
                            format!(
                                "([](double x){{double i; double f=std::modf(x,&i); return f>=0.5?i+1:(f< -0.5?i-1:i);}})({})",
                                args.0
                            )
                        } else {
                            let op = match f.as_str() {
                                "min" => "fmin",
                                "max" => "fmax",
                                _ => &f,
                            };
                            format!("double(std::{op}({}))", args.0)
                        };
                        Dual(cpp, format!("Math.{f}({})", args.1))
                    }
                } else {
                    match f.as_str() {
                        "dt" | "time" => {
                            self.usage.clock = true;
                            Dual::same(format!("c.{f}"))
                        }
                        "width" | "height" | "x" | "y" | "down" | "wheel" | "key" | "shift"
                        | "minHz" | "maxHz" | "minDb" | "maxDb" | "strokeWidth" | "attackMs"
                        | "releaseMs" | "smoothOctaves" | "clipMs" => Dual::same(format!("c.{f}")),
                        "clipPeak" | "clipMax" | "clipMin" | "clipRms" => {
                            let args = self.args(&f, 1, depth)?;
                            Dual(format!("c.{f}({})", args.0), format!("c.{f}({})", args.1))
                        }
                        "signal" => {
                            self.usage.scalar = true;
                            Dual::same(format!("c.{f}"))
                        }
                        "rms" | "peak" | "rate" | "correlation" | "live" | "endFrame" => {
                            self.usage.audio = true;
                            Dual::same(format!("c.{f}"))
                        }
                        "band" | "sample" | "history" | "frequency" | "binHz" | "intensity"
                        | "envelope" | "hold" => {
                            let n = match f.as_str() {
                                "band" => {
                                    self.usage.audio = true;
                                    self.usage.fft = true;
                                    2
                                }
                                "sample" | "binHz" => {
                                    self.usage.audio = true;
                                    1
                                }
                                "history" => {
                                    self.usage.audio = true;
                                    self.usage.fft = true;
                                    self.usage.history = true;
                                    2
                                }
                                "envelope" | "hold" => {
                                    self.usage.effect = true;
                                    4
                                }
                                _ => 1,
                            };
                            let args = self.args(&f, n, depth)?;
                            Dual(format!("c.{f}({})", args.0), format!("c.{f}({})", args.1))
                        }
                        "get" | "normalized" | "read" | "midiNote" | "input" | "output"
                        | "delta" => {
                            self.usage.notes |= f == "midiNote";
                            self.usage.audio |= matches!(f.as_str(), "input" | "output" | "delta");
                            self.usage.fft |= matches!(f.as_str(), "input" | "output" | "delta");
                            let args = self.args(&f, 1, depth)?;
                            Dual(format!("c.{f}({})", args.0), format!("c.{f}({})", args.1))
                        }
                        _ => return Err(self.at.error(format!("unknown Canvas2D field {f}"))),
                    }
                }
            } else {
                let v = self.variable(&name)?;
                self.access(&name, v, depth)?
            }
        };
        // A short cap also keeps downstream C++ and JS expression nesting bounded.
        for _ in 0..96 {
            self.at.skip()?;
            let Some((op, p)) = [
                ("||", 1),
                ("&&", 2),
                ("===", 3),
                ("!==", 3),
                ("==", 3),
                ("!=", 3),
                ("<=", 4),
                (">=", 4),
                ("<", 4),
                (">", 4),
                ("+", 5),
                ("-", 5),
                ("*", 6),
                ("/", 6),
                ("%", 6),
            ]
            .into_iter()
            .find(|(op, p)| *p >= min && self.at.rest().starts_with(op)) else {
                return Ok(left);
            };
            self.at.pos += op.len();
            let op = match op {
                "===" => "==",
                "!==" => "!=",
                _ => op,
            };
            let right = self.expr(p + 1, depth + 1)?;
            left = if p <= 4 {
                Dual(
                    format!("(({}{op}{})?1.0:0.0)", left.0, right.0),
                    format!("(({}{op}{})?1.0:0.0)", left.1, right.1),
                )
            } else if op == "%" {
                // JavaScript remainder truncates toward zero, including for fractions.
                Dual(
                    format!("std::fmod(double({}),double({}))", left.0, right.0),
                    format!("({}%{})", left.1, right.1),
                )
            } else {
                Dual(
                    format!("({}{op}{})", left.0, right.0),
                    format!("({}{op}{})", left.1, right.1),
                )
            };
        }
        Err(self.at.error("expression is too long"))
    }
}
