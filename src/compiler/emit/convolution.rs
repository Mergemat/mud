use super::*;

fn sites(p: &Program) -> impl Iterator<Item = (usize, String)> + '_ {
    p.body.iter().filter_map(|inst| match inst {
        Inst::Def(v, Op::Convolve(index, _)) => Some((*index, var(*v))),
        _ => None,
    })
}

pub(super) fn members(out: &mut String, p: &Program) {
    if p.impulses.is_empty() {
        return;
    }
    out.push_str(include_str!("../convolution.inc"));
    for (i, ir) in p.impulses.iter().enumerate() {
        for (c, channel) in ir.channels.iter().enumerate() {
            writeln!(out, "    inline static constexpr float ir{i}_{c}[] = {{").unwrap();
            for chunk in channel.chunks(32) {
                for x in chunk {
                    write!(out, "{x:e}f,").unwrap();
                }
                out.push('\n');
            }
            out.push_str("    };\n");
        }
    }
    for (_, id) in sites(p) {
        writeln!(out, "    Convolver conv{id}[2];").unwrap();
    }
}
pub(super) fn prepare(out: &mut String, p: &Program) {
    for (i, id) in sites(p) {
        let ir = &p.impulses[i];
        for c in 0..2 {
            writeln!(
                out,
                "        conv{id}[{c}].prepare(ir{i}_{}, {}, {}, sampleRate);",
                c % ir.channels.len(),
                ir.channels[0].len(),
                ir.rate
            )
            .unwrap();
        }
    }
}
pub(super) fn reset(out: &mut String, p: &Program) {
    for (_, id) in sites(p) {
        writeln!(out, "        for (auto& f:conv{id}) f.reset();").unwrap();
    }
}
