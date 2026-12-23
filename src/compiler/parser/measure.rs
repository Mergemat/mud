//! Offline entry point. Use the plugin lexer, expression grammar and source
//! diagnostics, but keep file and batch operations out of the DSP IR.
use super::*;

pub struct Step {
    pub line: usize,
    pub name: String,
    pub action: Action,
}

pub enum Action {
    Let(Term),
    Report(Term),
    For(Term, Term, Vec<Step>),
}

pub enum Term {
    Number(f64),
    Time(f64),
    Name(String),
    Call(String, Vec<Term>),
}

fn term(e: Expr, source: &str) -> Term {
    let lower = |x| term(x, source);
    match e.kind {
        ExprKind::Literal(n) => {
            // Preserve decimal precision for long frame offsets and model fits.
            let text = &source[e.span.start..e.span.end];
            let value = text
                .trim_end_matches(|c: char| c.is_ascii_alphabetic())
                .parse::<f64>()
                .unwrap_or(n.value.into());
            if n.ty == Type::Ms {
                Term::Time(if text.ends_with("ms") {
                    value / 1000.
                } else {
                    value
                })
            } else {
                Term::Number(value)
            }
        }
        ExprKind::Var(name) => Term::Name(name),
        ExprKind::Call(name, args) => Term::Call(name, args.into_iter().map(lower).collect()),
        ExprKind::Unary(op, a) => Term::Call(op.into(), vec![lower(*a)]),
        ExprKind::Binary(op, a, b) => Term::Call(op.into(), vec![lower(*a), lower(*b)]),
    }
}

impl Parser {
    fn measurement_body(&mut self, source: &str, depth: usize) -> Result<Vec<Step>> {
        if depth > 8 {
            return Err(self
                .peek()
                .span
                .error("WORK_LIMIT", "nest at most eight measurement loops"));
        }
        self.expect("{")?;
        let mut steps = Vec::new();
        while !self.take("}") {
            let keyword = self.name()?;
            let name = self.name()?.text;
            let value = |p: &mut Parser| p.expr(0, 0).map(|(e, _)| term(e, source));
            let action = match keyword.text.as_str() {
                "let" | "report" => {
                    self.expect("=")?;
                    let e = value(self)?;
                    self.expect(";")?;
                    if keyword.text == "let" {
                        Action::Let(e)
                    } else {
                        Action::Report(e)
                    }
                }
                "for" => {
                    self.expect("in")?;
                    let first = value(self)?;
                    self.expect("..")?;
                    let last = value(self)?;
                    Action::For(first, last, self.measurement_body(source, depth + 1)?)
                }
                _ => {
                    return Err(keyword
                        .span
                        .error("SYNTAX", "expected let, for or report in measure"));
                }
            };
            steps.push(Step {
                line: keyword.span.line,
                name,
                action,
            });
        }
        Ok(steps)
    }
}

pub fn parse(path: &Path, source: &str) -> Result<Vec<Step>> {
    let initial = Span::initial(path);
    if source.len() > MAX_BYTES {
        return Err(initial.error("SOURCE_LIMIT", "source exceeds 1 MiB"));
    }
    let mut parser = Parser::new(source, initial)?;
    parser.expect("measure")?;
    let steps = parser.measurement_body(source, 0)?;
    if !matches!(parser.peek().kind, TokenKind::End) {
        return Err(parser
            .peek()
            .span
            .error("SYNTAX", "expected end of measurement"));
    }
    Ok(steps)
}
