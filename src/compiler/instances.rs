//! Inline only functions with private state, after checking call depth and
//! expanded work. Each call site gets independent persistent cells. Ordinary
//! functions remain shared and the existing kernel handles reset and migration.
use super::ir::*;
use super::{Result, Span, ast::Literal};

pub(super) fn expand(p: &mut Program, at: &Span) -> Result<()> {
    if !p.functions.iter().any(|f| f.stateful) {
        return Ok(());
    }
    let mut expander = Expander {
        at,
        functions: &p.functions,
        states: &mut p.states,
        limit: if p.fft_size > 0 { 64 } else { 2048 },
        output: Vec::new(),
    };
    expander.block(&p.body, 0, None)?;
    p.body = expander.output;
    Ok(())
}
struct Expander<'a> {
    functions: &'a [Function],
    states: &'a mut Vec<Literal>,
    limit: usize,
    output: Vec<Inst>,
    at: &'a Span,
}
impl Expander<'_> {
    fn block(
        &mut self,
        body: &[Inst],
        base: usize,
        args: Option<&[Value]>,
    ) -> Result<Option<Value>> {
        let mut temps = Vec::with_capacity(body.len());
        for inst in body {
            let map = |v: &mut Value| match v.slot {
                Slot::Argument(i) => *v = args.unwrap()[i],
                Slot::Temp(i) => v.slot = Slot::Temp(temps[i]),
                Slot::State(i) => v.slot = Slot::State(base + i),
                _ => {}
            };
            let mut next = inst.clone();
            match &mut next {
                Inst::Def(dest, op) => {
                    match op {
                        Op::Infer { args: vs, .. } | Op::Math(_, vs) | Op::Call(_, vs) => {
                            vs.iter_mut().for_each(map)
                        }
                        Op::Binary(_, x, y, _) => {
                            map(x);
                            map(y);
                        }
                        Op::Read(_, v)
                        | Op::Phase(_, v)
                        | Op::BinRead(_, v)
                        | Op::Unary(_, v)
                        | Op::Copy(v) => map(v),
                    }
                    if let Op::Call(id, values) = op {
                        let f = &self.functions[*id];
                        if f.stateful {
                            let start = self.states.len();
                            if start + f.cells.len() > self.limit {
                                return Err(self.at.error(
                                    "STATE_LIMIT",
                                    format!("expanded program exceeds {} states", self.limit),
                                ));
                            }
                            self.states.extend_from_slice(&f.cells);
                            *op = Op::Copy(self.block(&f.body, start, Some(values))?.unwrap());
                        }
                    }
                    dest.slot = Slot::Temp(self.output.len());
                    // The helper may use a constant argument to tick a clock.
                    // Keep its private temporaries in the channel scope.
                    if args.is_some() {
                        dest.rate = Rate::Channel;
                    }
                }
                Inst::Return(v) => {
                    map(v);
                    return Ok(Some(*v));
                }
                Inst::State(id, v) => {
                    *id += base;
                    map(v);
                }
                Inst::Observe(_, v)
                | Inst::Output(v)
                | Inst::BinOutput(_, v)
                | Inst::Write(_, v) => map(v),
            }
            temps.push(self.output.len());
            self.output.push(next);
        }
        Ok(None)
    }
}
