//! A checked stack of causal layers. Matrix axes and gate order match the
//! PyTorch state dict. Only the validated numeric tensors reach codegen.
use super::{PathBuf, Result, Span, ast::Name};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
pub struct ModelInfo {
    pub name: String,
    pub path: PathBuf,
    pub hash: String,
    pub inputs: usize,
    pub weights: usize,
    pub state: usize,
}

pub(super) struct Model {
    pub info: ModelInfo,
    pub layers: Vec<Layer>,
    pub cost: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Network {
    version: usize,
    inputs: usize,
    layers: Vec<Layer>,
}

type Matrix = Vec<Vec<f32>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Recurrent {
    pub weight_ih: Matrix,
    pub weight_hh: Matrix,
    pub bias_ih: Vec<f32>,
    pub bias_hh: Vec<f32>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
pub(super) enum Layer {
    Linear { weight: Matrix, bias: Vec<f32> },
    Gru(Recurrent),
    Lstm(Recurrent),
    Tanh {},
    Relu {},
    Sigmoid {},
}

const WIDTH: usize = 64;
impl Model {
    pub fn load(name: &Name, path: PathBuf, text: &str) -> Result<Self> {
        let at = Span::initial(&path);
        let Network {
            version,
            inputs,
            layers,
        } = serde_json::from_str(text).map_err(|e| {
            let mut error = at.error("MODEL_JSON", e.to_string());
            error.line = e.line().max(1);
            error.column = e.column().max(1);
            error
        })?;
        if version != 1 {
            return Err(at.error("MODEL_VERSION", "expected model version 1"));
        }
        if !(1..=16).contains(&inputs) || !(1..=16).contains(&layers.len()) {
            return Err(at.error(
                "MODEL_SHAPE",
                "a model needs 1–16 Float inputs and 1–16 layers",
            ));
        }
        let mut info = ModelInfo {
            name: name.text.clone(),
            path,
            hash: blake3::hash(text.as_bytes()).to_hex().to_string(),
            inputs,
            weights: 0,
            state: 0,
        };
        let mut width = inputs;
        let mut extra = 0;
        for (index, layer) in layers.iter().enumerate() {
            let bad =
                |message: &str| at.error("MODEL_SHAPE", format!("layer {}: {message}", index + 1));
            let mut matrix =
                |label: &str, w: &Matrix, b: &[f32], rows: usize, cols: usize| -> Result<()> {
                    if w.len() != rows || b.len() != rows || w.iter().any(|r| r.len() != cols) {
                        return Err(bad(&format!(
                            "{label} expects [{rows}, {cols}] weights and {rows} biases"
                        )));
                    }
                    if !w.iter().flatten().chain(b).all(|x| x.is_finite()) {
                        return Err(bad("weights and biases must be finite Float values"));
                    }
                    info.weights += rows * (cols + 1);
                    Ok(())
                };
            match layer {
                Layer::Linear { weight, bias } => {
                    let outputs = weight.len();
                    if !(1..=WIDTH).contains(&outputs) {
                        return Err(bad("linear needs 1–64 outputs"));
                    }
                    matrix("linear", weight, bias, outputs, width)?;
                    width = outputs;
                }
                Layer::Gru(r) | Layer::Lstm(r) => {
                    let gates = if matches!(layer, Layer::Gru(_)) { 3 } else { 4 };
                    let hidden = r.weight_hh.first().map_or(0, Vec::len);
                    if !(1..=WIDTH).contains(&hidden) {
                        return Err(bad("recurrent layer needs 1–64 hidden units"));
                    }
                    matrix("input", &r.weight_ih, &r.bias_ih, gates * hidden, width)?;
                    matrix(
                        "recurrent",
                        &r.weight_hh,
                        &r.bias_hh,
                        gates * hidden,
                        hidden,
                    )?;
                    info.state += if gates == 4 { 2 * hidden } else { hidden };
                    extra += 12 * hidden;
                    width = hidden;
                }
                Layer::Relu {} | Layer::Tanh {} | Layer::Sigmoid {} => extra += width,
            }
        }
        if width != 1 {
            return Err(at.error(
                "MODEL_SHAPE",
                format!(
                    "expected a single Float output, found {width}. Add a final linear projection"
                ),
            ));
        }
        let cost = info.weights + extra;
        Ok(Self { info, layers, cost })
    }
}
