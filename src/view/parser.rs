use super::{Scalar, source::Cursor, style};
use anyhow::Result;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone)]
pub(super) enum Expr {
    Literal(Scalar),
    Reference(String),
}

pub(super) struct Node {
    pub pos: usize,
    pub tag: String,
    pub props: BTreeMap<String, Expr>,
    pub inline: BTreeMap<String, Expr>,
    pub children: Vec<Node>,
}

pub(super) struct Function {
    pub args: BTreeMap<String, String>,
    pub body: Node,
}

pub(super) struct Import {
    pub pos: usize,
    pub file: String,
    pub names: Vec<(String, String)>,
}

#[derive(Default)]
pub(super) struct Module {
    pub imports: Vec<Import>,
    pub exports: BTreeSet<String>,
    pub functions: BTreeMap<String, Function>,
    pub root: String,
    pub program: super::behavior::Program,
}

impl Cursor<'_> {
    fn token(&mut self, s: &str) -> Result<()> {
        self.skip()?;
        self.expect(s)
    }

    fn ident(&mut self) -> Result<String> {
        self.skip()?;
        let id = self.name()?;
        if id.contains('-') {
            return Err(self.error("use a MUDX identifier"));
        }
        Ok(id.to_owned())
    }

    pub fn module(&mut self, params: &[super::Param]) -> Result<Module> {
        let mut module = Module::default();
        let mut declared = BTreeSet::new();
        loop {
            self.skip()?;
            if self.rest().is_empty() {
                break;
            }
            let at = *self;
            let keyword = self.name()?;
            let mut default = false;
            match keyword {
                "let" | "const" => {
                    module.program.field(self, keyword == "let")?;
                    continue;
                }
                "import" => {
                    self.skip()?;
                    if module.imports.len() >= 64 {
                        return Err(at.error("limit of 64 imports per module"));
                    }
                    let mut names = vec![];
                    if self.eat("{") {
                        loop {
                            let exported = self.ident()?;
                            self.skip()?;
                            let local = if self.eat("as") {
                                self.ident()?
                            } else {
                                exported.clone()
                            };
                            names.push((exported, local));
                            self.skip()?;
                            if self.eat("}") {
                                break;
                            }
                            self.token(",")?;
                            self.skip()?;
                            if self.eat("}") {
                                break;
                            }
                        }
                    } else if !self.rest().starts_with(['\'', '"']) {
                        names.push(("default".into(), self.ident()?));
                    }
                    if !names.is_empty() {
                        self.token("from")?;
                        self.skip()?;
                    }
                    let file = self.quoted()?.to_owned();
                    module.imports.push(Import {
                        pos: at.pos,
                        file,
                        names,
                    });
                    self.skip()?;
                    self.eat(";");
                    continue;
                }
                "export" => {
                    let next = self.ident()?;
                    default = next == "default";
                    if (default && self.ident()? != "function") || (!default && next != "function")
                    {
                        return Err(at.error("expected export function or export default function"));
                    }
                    if default && !module.root.is_empty() {
                        return Err(at.error("only one default export is allowed"));
                    }
                }
                "function" => {}
                _ => {
                    return Err(at.error("expected a local import, state declaration or function"));
                }
            }
            let name = self.ident()?;
            if super::schema::builtin(&name) || !declared.insert(name.clone()) || name == "default"
            {
                return Err(at.error(format!("duplicate or reserved component {name}")));
            }
            if keyword == "export" {
                if default {
                    module.root = name.clone();
                } else {
                    module.exports.insert(name.clone());
                }
            }
            self.token("(")?;
            self.skip()?;
            if !default && !self.rest().starts_with(['{', ')']) {
                module.program.handler(self, name, params)?;
                continue;
            }
            let mut args = BTreeMap::new();
            if self.eat("{") {
                let mut ids = BTreeSet::new();
                loop {
                    let key = self.ident()?;
                    if !ids.insert(key) {
                        return Err(self.error("duplicate component argument"));
                    }
                    self.skip()?;
                    if self.eat("}") {
                        break;
                    }
                    self.expect(",")?;
                }
                self.token(":")?;
                self.token("{")?;
                loop {
                    self.skip()?;
                    if self.eat("}") {
                        break;
                    }
                    let key = self.ident()?;
                    if !ids.remove(&key) {
                        return Err(self.error(format!("unexpected type declaration for {key}")));
                    }
                    self.token(":")?;
                    let ty = self.ident()?;
                    if !matches!(ty.as_str(), "string" | "number" | "Param" | "Analysis") {
                        return Err(self.error("expected string, number, Param or Analysis"));
                    }
                    args.insert(key, ty);
                    self.skip()?;
                    if self.eat("}") {
                        break;
                    }
                    if !self.eat(";") {
                        self.expect(",")?;
                    }
                }
                if let Some(key) = ids.first() {
                    return Err(self.error(format!("missing type for {key}")));
                }
                self.skip()?;
            }
            self.expect(")")?;
            self.token("{")?;
            self.skip()?;
            let start = *self;
            if self.name()? != "return" {
                return Err(start.error(
                    "expected a single return of static JSX, JavaScript statements are unsupported",
                ));
            }
            self.skip()?;
            let parens = self.eat("(");
            self.skip()?;
            if !self.rest().starts_with('<') {
                return Err(
                    self.error("expected static JSX, JavaScript expressions are unsupported")
                );
            }
            let body = self.element(0)?;
            if parens {
                self.token(")")?;
            }
            self.skip()?;
            self.eat(";");
            self.token("}")?;
            module.functions.insert(name, Function { args, body });
        }
        Ok(module)
    }

    fn expr(&mut self) -> Result<Expr> {
        self.skip()?;
        let value = self.scalar()?;
        self.skip()?;
        if !self.rest().starts_with([',', '}']) {
            return Err(self
                .error("expected a literal or reference, JavaScript expressions are unsupported"));
        }
        Ok(value)
    }

    fn scalar(&mut self) -> Result<Expr> {
        let value = match self.rest().as_bytes().first() {
            Some(b'"' | b'\'') => Scalar::Text(self.quoted()?.into()),
            Some(b'-' | b'.' | b'0'..=b'9') => {
                let n = self
                    .rest()
                    .bytes()
                    .take_while(|b| matches!(b, b'0'..=b'9' | b'.' | b'-' | b'+' | b'e' | b'E'))
                    .count();
                let value = &self.rest()[..n];
                let x = value
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite())
                    .ok_or_else(|| self.error("expected a finite number"))?;
                self.pos += n;
                Scalar::Number(x)
            }
            _ => {
                let name = self.ident()?;
                if name == "params" && self.eat(".") {
                    Scalar::Bind(self.ident()?)
                } else if name == "analysis" && self.eat(".") {
                    Scalar::Analysis(self.ident()?)
                } else {
                    return Ok(Expr::Reference(name));
                }
            }
        };
        Ok(Expr::Literal(value))
    }

    fn inline_style(&mut self, node: &mut Node) -> Result<()> {
        self.token("{")?;
        self.token("{")?;
        loop {
            self.skip()?;
            if self.eat("}") {
                break;
            }
            let name = self.ident()?;
            if !style::is_style(&name) {
                return Err(self.error(format!("unsupported native style {name}")));
            }
            self.token(":")?;
            if node.inline.insert(name, self.expr()?).is_some() {
                return Err(self.error("duplicate inline style"));
            }
            self.skip()?;
            if self.eat("}") {
                break;
            }
            self.expect(",")?;
        }
        self.token("}")
    }

    fn element(&mut self, depth: usize) -> Result<Node> {
        if depth >= 48 {
            return Err(self.error("JSX exceeds 48 nested elements"));
        }
        let pos = self.pos;
        self.expect("<")?;
        let tag = self.name()?.to_string();
        let mut node = Node {
            pos,
            tag,
            props: BTreeMap::new(),
            inline: BTreeMap::new(),
            children: vec![],
        };
        let mut has_style = false;
        loop {
            self.skip()?;
            if self.eat("/>") {
                return Ok(node);
            }
            if self.eat(">") {
                break;
            }
            let key = self.name()?.to_string();
            self.token("=")?;
            if key == "style" {
                if has_style {
                    return Err(self.error("duplicate style prop"));
                }
                has_style = true;
                self.inline_style(&mut node)?;
                continue;
            }
            self.skip()?;
            let value = if self.eat("{") {
                let expr = self.expr()?;
                self.token("}")?;
                expr
            } else {
                Expr::Literal(Scalar::Text(self.quoted()?.into()))
            };
            if node.props.insert(key.clone(), value).is_some() {
                return Err(self.error(format!("duplicate {key} prop")));
            }
        }
        loop {
            self.pos = self.source.len() - self.rest().trim_start().len();
            if self.eat("</") {
                let close = self.name()?;
                if close != node.tag {
                    return Err(self.error(format!("expected </{}>, found </{close}>", node.tag)));
                }
                self.token(">")?;
                return Ok(node);
            }
            if self.rest().is_empty() {
                return Err(self.error(format!("missing </{}>", node.tag)));
            }
            if self.rest().starts_with('<') {
                node.children.push(self.element(depth + 1)?);
                continue;
            }
            let text = if self.eat("{") {
                self.skip()?;
                if self.eat("}") {
                    continue;
                }
                let expr = self.expr()?;
                self.token("}")?;
                expr
            } else {
                let count = self.rest().find(['<', '{']).unwrap_or(self.rest().len());
                let s = self.rest()[..count].trim_end();
                self.pos += count;
                Expr::Literal(Scalar::Text(s.into()))
            };
            if node.tag != "Text" || node.props.insert("text".into(), text).is_some() {
                return Err(self.error("only Text accepts a single string child"));
            }
        }
    }
}
