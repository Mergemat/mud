use super::*;
use crate::compiler::model::Layer;

pub(super) fn emit(out: &mut String, p: &Program) {
    if p.models.is_empty() {
        return;
    }
    out.push_str(include_str!("../inference.inc"));
    if p.hidden > 0 {
        writeln!(out, "    float hidden[2][{}] {{}};", p.hidden).unwrap();
    }
    for (id, model) in p.models.iter().enumerate() {
        let mut args = Vec::new();
        if model.info.state > 0 {
            args.push("float* h".into());
        }
        args.extend((0..model.info.inputs).map(|i| format!("float x{i}")));
        let inputs = (0..model.info.inputs)
            .map(|i| format!("clean(x{i})"))
            .collect::<Vec<_>>();
        writeln!(out,"    // Model {id} BLAKE3 {}\n    float infer{id}({}) noexcept {{\n        float a0[] = {{{}}};",model.info.hash,args.join(", "),inputs.join(", ")).unwrap();
        let mut offset = 0;
        let mut a = 0;
        for layer in &model.layers {
            let b = a + 1;
            match layer {
                Layer::Linear { weight, bias } => {
                    matrix(out, &format!("a{b}"), &format!("a{a}"), weight, bias);
                    writeln!(out, "        for (float& x : a{b}) x = clean(x);").unwrap();
                    a = b;
                }
                Layer::Gru(r) | Layer::Lstm(r) => {
                    let n = r.weight_hh[0].len();
                    let lstm = matches!(layer, Layer::Lstm(_));
                    let op = if lstm { "lstm" } else { "gru" };
                    matrix(
                        out,
                        &format!("i{b}"),
                        &format!("a{a}"),
                        &r.weight_ih,
                        &r.bias_ih,
                    );
                    matrix(
                        out,
                        &format!("r{b}"),
                        &format!("h + {offset}"),
                        &r.weight_hh,
                        &r.bias_hh,
                    );
                    writeln!(out,"        float a{b}[{n}];\n        {op}<{n}>(h + {offset}, i{b}, r{b}, a{b});").unwrap();
                    offset += if lstm { n * 2 } else { n };
                    a = b;
                }
                Layer::Relu {} | Layer::Tanh {} | Layer::Sigmoid {} => {
                    let op = match layer {
                        Layer::Tanh {} => "std::tanh(x)",
                        Layer::Relu {} => "std::max(0.0f, x)",
                        _ => "sigmoid(x)",
                    };
                    writeln!(out, "        for (float& x : a{a}) x = {op};").unwrap();
                }
            }
        }
        writeln!(out, "        return a{a}[0];\n    }}").unwrap();
    }
}

// Transpose once at compile time. The hot inner loop accumulates adjacent
// outputs in parallel without reassociating a dot product's additions.
fn matrix(out: &mut String, dest: &str, input: &str, weights: &[Vec<f32>], bias: &[f32]) {
    let cols = weights[0].len();
    let rows = bias.len();
    writeln!(
        out,
        "        static constexpr float w{dest}[{cols}][{rows}] = {{"
    )
    .unwrap();
    for col in 0..cols {
        out.push_str("            {");
        for row in weights {
            write!(out, "{:e}f,", row[col]).unwrap();
        }
        out.push_str("},\n");
    }
    write!(out, "        }};\n        float {dest}[{rows}] = {{").unwrap();
    for b in bias {
        write!(out, "{b:e}f,").unwrap();
    }
    writeln!(out, "}};\n        affine({input}, w{dest}, {dest});").unwrap();
}
