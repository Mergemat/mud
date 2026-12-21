//! Report the same typed instruction rates and stereo decisions used by the
//! emitter. Construct these records only on an explicit explanation request.
use super::{Compiled, Result, emit, ir::*, parser};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

pub fn explain(path: &Path) -> Result<(Compiled, Vec<Value>)> {
    let mut schedule = vec![];
    let mut compiled = super::finish_with(parser::file(path)?, Some(&mut schedule))?;
    compiled.entry = Some(path.to_owned());
    Ok((compiled, schedule))
}

pub(super) fn collect(p: &Program, out: &mut Vec<Value>) {
    out.push(scope(
        p,
        if p.spectrum.is_some() {
            "spectral"
        } else {
            "process"
        },
        false,
        1,
    ));
    for (id, stage) in p.stages.iter().enumerate() {
        let calls = p.stage_calls.iter().filter(|&&i| i == id).count();
        if calls > 0 {
            out.push(scope(&stage.kernel, &stage.name, true, calls));
        }
    }
}

fn scope(p: &Program, name: &str, named: bool, calls: usize) -> Value {
    let bins = p.spectrum.is_some();
    let rate = |r: Rate| match r {
        Rate::Channel if bins => "bin",
        Rate::Channel => "channel",
        _ if named => "hop",
        Rate::Block => "block",
        Rate::Frame => "frame",
        Rate::Control if bins => "hop",
        Rate::Control => "control",
    };
    let mut definitions = BTreeMap::<_, usize>::new();
    for inst in &p.body {
        if let Inst::Def(v, op) = inst {
            let kind = if matches!(op, Op::Stage(..)) {
                "stereo_stage"
            } else {
                rate(v.rate)
            };
            *definitions.entry(kind).or_default() += 1;
        }
    }
    let bindings = p
        .symbols
        .iter()
        .enumerate()
        .filter_map(|(i, row)| {
            let kind = row["kind"].as_str()?;
            let at = match kind {
                "param" if named => "hop",
                "param" => {
                    let param = p.params.iter().find(|x| row["name"] == x.id)?;
                    if param.smooth_ms > 0.0 {
                        rate(Rate::Control)
                    } else {
                        "block"
                    }
                }
                "state" | "buffer" | "model" | "impulse" => rate(Rate::Channel),
                "spectral" => "stereo_stage",
                "fn" if row["uses_bins"] == true => "bin",
                "fn" => "call_site",
                _ => rate(*p.symbol_rates.get(&i)?),
            };
            Some(json!({
                "name": row["name"], "kind": kind, "evaluation": at,
                "line": row["line"], "file": row["file"], "dependencies": row["deps"]
            }))
        })
        .collect::<Vec<_>>();
    let mut result = json!({"scope":name,"calls":calls,"definitions":definitions,"bindings":bindings,"state_cells":p.states.len()});
    if bins {
        result["sharing"]=json!(emit::sharing(p).err().unwrap_or("The compiler proved a symmetric mask. Stereo can share its evaluation while retaining separate audio channels."));
    }
    result
}
