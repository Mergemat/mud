//! Analysis bindings are declarative. Only reachable sinks request data.
//! The author-facing view requests typed values instead of processing audio.
use super::{Diagnostic, PathBuf, Result, Span, ast::Plugin, ir::Program};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize)]
pub struct Binding {
    pub operation: String,
    pub signal: String,
}
#[derive(Default)]
pub(super) struct Plan {
    pub bindings: BTreeMap<String, Binding>,
    pub scene: Option<Value>,
    pub dependencies: Vec<PathBuf>,
}

fn resolve(
    id: &str,
    node: &mut Value,
    bindings: &BTreeMap<String, Binding>,
    observations: &[String],
    published: &mut Vec<usize>,
    at: &Span,
) -> Result<()> {
    let binding = bindings.get(id).ok_or_else(|| {
        at.error(
            "ANALYSIS_NAME",
            format!("unknown analysis binding {id}. Declare it in the plugin analysis block"),
        )
    })?;
    let op = binding.operation.as_str();
    let kind = match op {
        "spectrum" => "Spectrum",
        "waveform" => "Waveform",
        "spectrogram" => "Spectrogram",
        _ => "Readout",
    };
    if (node["type"] != kind && node["type"] != "Canvas")
        || node["signalKind"]
            .as_str()
            .is_some_and(|required| required != op)
    {
        return Err(at.error(
            "ANALYSIS_TYPE",
            format!("analysis.{id} produces {op}. Use <{kind}>"),
        ));
    }
    if node.get("channel").is_some() && !matches!(op, "peak" | "rms" | "waveform") {
        return Err(at.error(
            "ANALYSIS_CHANNEL",
            "channel is available for peak, rms or waveform only",
        ));
    }
    if op == "value" {
        let index = observations
            .iter()
            .position(|s| *s == binding.signal)
            .ok_or_else(|| at.error("ANALYSIS_SOURCE", "missing observation"))?;
        let slot = published
            .iter()
            .position(|i| *i == index)
            .unwrap_or_else(|| {
                published.push(index);
                published.len() - 1
            });
        node["source"] = json!("tap");
        node["tapIndex"] = json!(slot);
    } else {
        node["source"] = json!(binding.signal);
    }
    if kind == "Readout" {
        node["metric"] = json!(op);
    }
    Ok(())
}

pub(super) fn link(ast: &Plugin, program: &mut Program) -> Result<Plan> {
    let mut plan = Plan::default();
    for (name, operation, signal) in &ast.analysis {
        match operation.text.as_str() {
            "value" => {
                if !program.observations.contains(&signal.text) {
                    return Err(signal.span.error("ANALYSIS_SOURCE","value requires an observe name from process"));
                }
            }
            "waveform"|"spectrum"|"spectrogram"|"peak"|"rms"|"correlation"|"monoLoss"|"peakHz" => {
                let valid = match (operation.text.as_str(),signal.text.as_str()) {
                    (_, "output") | ("spectrum","delta") => true,
                    ("spectrogram",_)=>false,
                    (_, "input") => true,
                    _ => false,
                };
                if !valid {
                    return Err(signal.span.error("ANALYSIS_SOURCE","use output for spectrogram, input/output for meters and waveform, input/output/delta for spectrum"));
                }
            }
            _ => return Err(operation.span.error("ANALYSIS_KIND","expected waveform, spectrum, spectrogram, peak, rms, correlation, monoLoss, peakHz or value")),
        }
        let binding = Binding {
            operation: operation.text.clone(),
            signal: signal.text.clone(),
        };
        if plan.bindings.insert(name.text.clone(), binding).is_some() {
            return Err(name.span.error(
                "ANALYSIS_DUPLICATE",
                format!("duplicate analysis name {}", name.text),
            ));
        }
    }
    if let Some(path) = &ast.view
        && path.extension().is_some_and(|ext| ext == "tsx")
    {
        return Err(Span::initial(path).error(
            "VIEW",
            "rename the editor to .mudx and update the view declaration",
        ));
    }
    if let Some(path) = &ast.view
        && path.extension().is_some_and(|ext| ext == "mudx")
    {
        let at = Span::initial(path);
        if !ast.scripts.is_empty() {
            return Err(at.error("VIEW_SCRIPT", "native views cannot run script declarations"));
        }
        let mut scene = crate::view::compile_linked(path, &program.params, &mut |id, node| {
            resolve(
                id,
                node,
                &plan.bindings,
                &program.observations,
                &mut program.published,
                &at,
            )
        })
        .map_err(|e| {
            e.downcast::<Diagnostic>()
                .unwrap_or_else(|e| at.error("VIEW", e.to_string()))
        })?;
        if let Some(deps) = scene.as_object_mut().and_then(|o| o.remove("dependencies")) {
            plan.dependencies = serde_json::from_value(deps)
                .map_err(|_| at.error("VIEW", "invalid view dependencies"))?;
        }
        plan.scene = Some(scene);
    } else if ast.view.is_none() && ast.scripts.is_empty() {
        plan.scene = Some(inspector(&ast.name.text, &program.params));
    }
    Ok(plan)
}

// The generated inspector is also a scene. It has no privileged bindings
// and follows the exact same host gesture and analysis paths as authored UI.
fn inspector(name: &str, params: &[super::Param]) -> Value {
    let count = params.len().max(1);
    let cols = ((count as f64 * 1.4).sqrt().ceil() as usize)
        .min(16)
        .min(count);
    let rows = count.div_ceil(cols);
    let width = (cols * 140 + 32).max(312);
    let height = (rows * 92 + 64).max(168);
    let cell = (width - 32) / cols;
    let mut nodes = vec![
        json!({"type":"Text","x":20,"y":10,"width":width-40,"height":32,"text":name,"fontSize":20,"weight":700}),
    ];
    for (i, param) in params.iter().enumerate() {
        let x = 16 + i % cols * cell;
        let y = 48 + i / cols * 92;
        nodes.extend([
          json!({"type":"Text","x":x,"y":y,"width":cell,"height":24,"text":param.label.as_ref().unwrap_or(&param.id),"align":"center","fontSize":14}),
          json!({"type":"Box","x":x+8,"y":y+28,"width":cell-16,"height":40,"fill":"#303036","radius":4}),
          json!({"type":if param.choices.is_empty() { "Knob" } else { "Select" },"x":x+8,"y":y+28,"width":cell-16,"height":40,"bind":param.id}),
          json!({"type":"Value","x":x,"y":y+28,"width":cell,"height":40,"bind":param.id,"align":"center","fontSize":14,"decimals":2})
        ]);
    }
    json!({"version":1,"nodes":nodes,"width":width,"height":height,"background":"#202022"})
}
