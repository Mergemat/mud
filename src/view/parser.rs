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

#[derive(Default)]
pub(super) struct Module {
    pub imports: Vec<(usize, String)>,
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
            return Err(self.error("use a TypeScript identifier"));
        }
        Ok(id.to_owned())
    }

    pub fn module(&mut self, params: &[super::Param]) -> Result<Module> {
        let mut module = Module::default();
        loop {
            self.skip()?;
            if self.rest().is_empty() {
                break;
            }
            let at = *self;
            let keyword = self.name()?;
            match keyword {
                "let" | "const" => {
                    module.program.field(self, keyword == "let")?;
                    continue;
                }
                "import" => {
                    self.skip()?;
                    if module.imports.len() >= 32 {
                        return Err(at.error("limit of 32 local stylesheets"));
                    }
                    if !self.rest().starts_with(['\'', '"']) {
                        return Err(self.error(
                            "native views only import local stylesheets, e.g. import './skin.css'",
                        ));
                    }
                    let path = self.quoted()?;
                    module.imports.push((at.pos, path.to_string()));
                    self.skip()?;
                    self.eat(";");
                    continue;
                }
                "export" => {
                    if self.ident()? != "default" || self.ident()? != "function" {
                        return Err(at.error("expected export default function View()"));
                    }
                    if !module.root.is_empty() {
                        return Err(at.error("only one default export is allowed"));
                    }
                }
                "function" => {}
                _ => {
                    return Err(
                        at.error("expected a local CSS import or a static function returning JSX")
                    );
                }
            }
            let name = self.ident()?;
            if super::schema::builtin(&name) || module.functions.contains_key(&name) {
                return Err(at.error(format!("duplicate or reserved component {name}")));
            }
            self.token("(")?;
            self.skip()?;
            if keyword == "function" && !self.rest().starts_with(['{', ')']) {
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
            if keyword == "export" {
                if !args.is_empty() {
                    return Err(at.error("the default view must take no arguments"));
                }
                module.root = name.clone();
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
        if module.root.is_empty() {
            return Err(self.error("expected export default function View() returning a Panel"));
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
