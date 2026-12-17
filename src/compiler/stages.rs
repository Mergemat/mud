//! A named spectrum is the same bin program as a standalone spectrum.
//! Each call owns a stereo transform, even if the source definition is shared.
use super::{Result, Span, ast::*, ir::*, lower};
use std::collections::{HashMap, HashSet};

// Only import declarations reachable from this stage. Unrelated sample
// helpers can use models and names that are reserved in spectral scope.
fn references<'a>(expr: &'a Expr, pending: &mut Vec<&'a str>) {
    match &expr.kind {
        ExprKind::Var(n) => pending.push(n),
        ExprKind::Call(n, args) => {
            pending.push(n);
            for a in args {
                references(a, pending);
            }
        }
        ExprKind::Binary(_, a, b) => {
            references(a, pending);
            references(b, pending);
        }
        ExprKind::Unary(_, a) => references(a, pending),
        ExprKind::Literal(_) => {}
    }
}

pub(super) fn lower_stage(
    ast: &Plugin,
    name: &Name,
    size: usize,
    spread: bool,
    body: &[Stmt],
) -> Result<Transform> {
    let mut pending = vec![];
    for stmt in body {
        references(&stmt.expr, &mut pending);
    }
    let helpers: HashMap<_, _> = ast
        .decls
        .iter()
        .filter_map(|d| match d {
            Decl::Function { name, body, .. } => Some((name.text.as_str(), body)),
            _ => None,
        })
        .collect();
    let mut used = HashSet::new();
    while let Some(id) = pending.pop() {
        if used.insert(id)
            && let Some(stmts) = helpers.get(id)
        {
            for stmt in *stmts {
                references(&stmt.expr, &mut pending);
            }
        }
    }
    let mut decls = vec![];
    let mut captures = vec![];
    let mut param = 0;
    for decl in &ast.decls {
        let needed = used.contains(decl.name().text.as_str());
        match decl {
            Decl::Param { .. } => {
                if needed {
                    // The owner advances the ramp once and passes the value
                    // at this transform's hop, regardless of host block size.
                    let mut local = decl.clone();
                    if let Decl::Param { smooth, .. } = &mut local {
                        *smooth = 0.;
                    }
                    decls.push(local);
                    captures.push(param);
                }
                param += 1;
            }
            Decl::Function { .. } if needed => decls.push(decl.clone()),
            _ => {}
        }
    }
    let mut stmts = vec![];
    for stmt in body {
        if let Statement::State(initial) = stmt.kind {
            decls.push(Decl::State {
                name: stmt.name.clone(),
                initial,
            });
        } else {
            stmts.push(stmt.clone());
        }
    }
    let kernel = lower::lower(&Plugin {
        name: name.clone(),
        code: ast.code.clone(),
        decls,
        tail_seconds: None,
        analysis: vec![],
        scripts: vec![],
        view: None,
        fft_size: size,
        spread,
        oversample: None,
        process: Some(stmts),
    })?;
    Ok(Transform {
        name: name.text.clone(),
        captures,
        kernel,
    })
}

// A path carries the delay added by the engine alone. Musical delays,
// feedback memory and control-rate values must retain their own timing.
pub(super) fn plan(p: &mut Program, at: &Span) -> Result<()> {
    let body = std::mem::take(&mut p.body);
    let mut latency = vec![None; body.len()];
    let mut cells = vec![None; p.states.len()];
    // Delay reads before a write use memory from the previous frame.
    // Track the incoming path separately from the intentional delay time.
    let mut buffers = vec![Some(0); p.buffers.len()];
    let mut output = None;
    let mut delay_storage = 0usize;
    let mut work = p.work;
    for mut inst in body {
        let arrival = |v: &Value| match v.slot {
            Slot::Input | Slot::Other | Slot::Side(_) => Some(0),
            Slot::Temp(i) => latency[i],
            Slot::State(i) => cells[i],
            Slot::Output => output,
            _ => None,
        };
        match &mut inst {
            Inst::Def(dest, op) => {
                let Slot::Temp(index) = dest.slot else {
                    unreachable!()
                };
                let mut time = operands(op).filter_map(arrival).max();
                if let Op::Stage(id, _) = op {
                    if p.selector.is_some() {
                        return Err(at.error("OVERSAMPLE","named spectral stages require a fixed rate. Remove the quality selector or use fixed oversampling"));
                    }
                    let stage = &p.stages[*id].kernel;
                    let delay = stage.latency_samples();
                    if !delay.is_multiple_of(p.oversample) {
                        return Err(at.error("OVERSAMPLE","the spectral latency must divide into whole host samples. Remove spread or reduce oversampling"));
                    }
                    work = work.saturating_add(stage.work.saturating_mul(p.oversample));
                    if p.stage_calls.len() >= 16 || work > 65536 {
                        return Err(at.error("WORK_LIMIT","at most 16 spectral calls and 65536 expanded instructions per host sample"));
                    }
                    p.stage_calls.push(*id);
                    p.reads_other |= stage.reads_other;
                    time = Some(time.unwrap_or(0) + delay);
                } else if let Op::Read(buffer, _) = op {
                    time = buffers[*buffer];
                } else if matches!(op, Op::Phase(..)) {
                    time = None;
                } else if let Some(target) = time {
                    op.visit_mut(|v| {
                        if let Some(t) = arrival(v)
                            && t < target
                        {
                            let id = p.align.len();
                            delay_storage += target - t;
                            p.align.push(target - t);
                            let aligned = Value {
                                ty: v.ty,
                                slot: Slot::Temp(latency.len() + id),
                                rate: Rate::Channel,
                            };
                            p.body.push(Inst::Def(aligned, Op::Align(id, *v)));
                            *v = aligned;
                        }
                    });
                    if delay_storage > 1_048_576 || work + p.align.len() > 65536 {
                        return Err(at.error(
                            "WORK_LIMIT",
                            "too many parallel paths to align. Share the result of a mix with let",
                        ));
                    }
                }
                latency[index] = time;
            }
            Inst::Output(v) => output = arrival(v),
            Inst::State(i, v) => cells[*i] = arrival(v),
            Inst::Write(i, v) => buffers[*i] = arrival(v),
            _ => {}
        }
        p.body.push(inst);
    }
    p.path_latency = output.unwrap_or(0);
    Ok(())
}
