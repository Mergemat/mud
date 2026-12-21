//! Expand fixed iteration before type checking. Each iteration owns its own
//! call sites, so stateful helpers work exactly as in a hand-written bank.
//! No run-time indexing or loop counter reaches the audio callback.
use super::*;

pub(super) struct Iteration {
    index: String,
    value: usize,
    locals: HashMap<String, String>,
}

impl Parser {
    fn ordinal(&mut self) -> Result<usize> {
        let token = self.next();
        if let TokenKind::Number(Literal {
            ty: Type::Float,
            value,
        }) = token.kind
            && (0.0..=2048.0).contains(&value)
            && value.fract() == 0.0
        {
            return Ok(value as usize);
        }
        Err(token
            .span
            .error("ORDINAL", "expected a whole number from 0 to 2048"))
    }

    pub(super) fn bank(&mut self, name: Name) -> Result<Vec<Name>> {
        if !self.take("[") {
            return Ok(vec![name]);
        }
        let count = self.ordinal()?;
        self.expect("]")?;
        if count == 0 {
            return Err(name
                .span
                .error("BANK_SIZE", "a bank needs at least one element"));
        }
        Ok((0..count)
            .map(|i| Name {
                text: format!("{}[{i}]", name.text),
                span: name.span.clone(),
            })
            .collect())
    }

    pub(super) fn record(&mut self, names: &[Name], decls: &mut Vec<Decl>) -> Result<()> {
        let mut count = 0;
        loop {
            let field = self.name()?;
            count += 1;
            if count > 32 || names.len() + decls.len() > 2048 {
                return Err(field.span.error(
                    "DECL_LIMIT",
                    "up to 32 fields and 2048 expanded declarations",
                ));
            }
            self.expect(":")?;
            let initial = self.literal(None)?;
            for parent in names {
                let name = Name {
                    text: format!("{}.{}", parent.text, field.text),
                    span: parent.span.clone(),
                };
                decls.push(Decl::State { name, initial });
            }
            if self.take("}") {
                break;
            }
            self.expect(",")?;
        }
        self.expect(";")
    }

    fn local(&self, id: &str) -> Option<&str> {
        self.loops
            .iter()
            .rev()
            .find_map(|s| s.locals.get(id).map(String::as_str))
    }

    fn index(&self, id: &str) -> Option<usize> {
        self.loops
            .iter()
            .rev()
            .find(|s| s.index == id)
            .map(|s| s.value)
    }

    pub(super) fn access(&mut self, mut name: Name) -> Result<Name> {
        if self.index(&name.text).is_some() {
            return Err(name.span.error("LOOP_INDEX", "a loop index is immutable"));
        }
        if self.take("[") {
            let i = if let TokenKind::Word(id) = &self.peek().kind {
                let value = self.index(id).ok_or_else(|| {
                    self.peek().span.error(
                        "BANK_INDEX",
                        "use a literal or the index of an enclosing for loop",
                    )
                })?;
                self.next();
                value
            } else {
                self.ordinal()?
            };
            self.expect("]")?;
            name.text = format!("{}[{i}]", name.text);
        } else if let Some(local) = self.local(&name.text) {
            name.text = local.to_string();
        }
        if self.take(".") {
            let field = self.name()?;
            name.text = format!("{}.{}", name.text, field.text);
        }
        Ok(name)
    }

    pub(super) fn reference(&mut self, text: String, span: Span) -> Result<ExprKind> {
        if let Some(i) = self.index(&text) {
            return Ok(ExprKind::Literal(Literal {
                ty: Type::Float,
                value: i as f32,
            }));
        }
        Ok(ExprKind::Var(self.access(Name { text, span })?.text))
    }

    // Bind only after parsing the RHS. The suffix can't be written by the user.
    pub(super) fn loop_binding(&mut self, name: &mut Name, id: usize) -> Result<()> {
        if self.loops.is_empty() {
            return Ok(());
        }
        if self.index(&name.text).is_some() || self.local(&name.text).is_some() {
            return Err(name.span.error("DUPLICATE", "duplicate loop binding"));
        }
        let unique = format!("{}@{id}", name.text);
        let original = std::mem::replace(&mut name.text, unique.clone());
        self.loops
            .last_mut()
            .unwrap()
            .locals
            .insert(original, unique);
        Ok(())
    }

    // Charge for expanded source, including empty and nested loops, separately
    // from the existing statement, depth and generated instruction limits.
    pub(super) fn charge(&mut self, cost: usize, span: &Span) -> Result<()> {
        self.remaining = self
            .remaining
            .checked_sub(cost)
            .ok_or_else(|| span.error("WORK_LIMIT", "expanded loop exceeds the source limit"))?;
        Ok(())
    }

    pub(super) fn iteration(&mut self, body: &mut Vec<Stmt>) -> Result<()> {
        let name = self.name()?;
        super::super::lower::reserved(&name, false)?;
        if self.loops.len() >= 8 {
            return Err(name.span.error("WORK_LIMIT", "at most eight nested loops"));
        }
        if self.index(&name.text).is_some() || self.local(&name.text).is_some() {
            return Err(name.span.error("DUPLICATE", "duplicate loop binding"));
        }
        self.expect("in")?;
        let first = self.ordinal()?;
        self.expect("..")?;
        let end = self.ordinal()?;
        if first >= end {
            return Err(name
                .span
                .error("LOOP_RANGE", "use an increasing half-open range"));
        }
        let start = self.pos;
        for value in first..end {
            self.charge(1, &name.span)?;
            self.loops.push(Iteration {
                index: name.text.clone(),
                value,
                locals: HashMap::new(),
            });
            self.pos = start;
            self.statements(body)?;
            self.loops.pop();
        }
        Ok(())
    }
}
