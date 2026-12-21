use super::*;

pub(super) fn site(op: &str) -> Option<&'static str> {
    match op {
        "highpass" | "lowpass" | "bandpass" => Some("Svf"),
        "envelope" => Some("float"),
        _ => None,
    }
}

pub(super) fn sites(p: &Program) -> impl Iterator<Item = (&'static str, String)> + '_ {
    p.body.iter().filter_map(|i| match i {
        Inst::Def(v, Op::Math(op, _)) => Some((site(op)?, var(*v))),
        _ => None,
    })
}

pub(super) fn members(out: &mut String, p: &Program) {
    if p.body.iter().any(|inst| {
        matches!(
            inst,
            Inst::Def(
                _,
                Op::Math(
                    "saw" | "square" | "envelope" | "lowpass" | "highpass" | "bandpass",
                    _
                )
            )
        )
    }) {
        out.push_str(include_str!("../primitives.inc"));
    }
    for (ty, id) in sites(p) {
        writeln!(out, "    {ty} hist{id}[2]{{}};").unwrap();
    }
}

pub(super) fn instruction(v: Value, op: &str, args: &[Value]) -> String {
    let id = var(v);
    let input = guarded(args[0]);
    let a = var(args[1]);
    let b = var(args[2]);
    let result = if op == "envelope" {
        format!("envelope(hist{id}[c], {input}, {a}, {b})")
    } else {
        let mode = match op {
            "lowpass" => 0,
            "highpass" => 1,
            "bandpass" => 2,
            _ => unreachable!(),
        };
        format!("svf(hist{id}[c], {input}, {a}, {b}, {mode})")
    };
    format!("[[maybe_unused]] const float {id} = {result};")
}
