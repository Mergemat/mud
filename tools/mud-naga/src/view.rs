//! Static native editor frontend. Nothing from a view runs at build time.
//! Layout and component expansion finish before the host sees the scene.
mod behavior;
mod modules;
mod parser;
mod schema;
mod source;
mod style;

use crate::Result;
type Param = String;
use modules::Modules;
use parser::{Expr, Node};
use serde_json::{Value, json};
use source::Cursor;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Clone)]
enum Scalar {
    Text(String),
    Number(f64),
    Bind(String),
    Analysis(String),
    Handler(usize),
}

type Props = BTreeMap<String, Scalar>;

fn num(props: &Props, key: &str, fallback: f64) -> f64 {
    match props.get(key) {
        Some(Scalar::Number(x)) => *x,
        _ => fallback,
    }
}

fn object(props: &Props) -> Value {
    Value::Object(
        props
            .iter()
            .map(|(key, value)| {
                (
                    key.clone(),
                    match value {
                        Scalar::Number(n) => json!(n),
                        Scalar::Handler(id) => json!(id),
                        Scalar::Text(s) | Scalar::Analysis(s) | Scalar::Bind(s) => json!(s),
                    },
                )
            })
            .collect(),
    )
}

// Native nodes are complete JSON objects. Shader resources are passed back
// to the same Blood layer compiler used by the standalone shader command.
fn layer(tag: &str, at: Cursor<'_>, props: &Props) -> Vec<String> {
    let mut fields = vec![
        tag.into(),
        at.path.to_string_lossy().into_owned(),
        (at.source[..at.pos].bytes().filter(|&b| b == b'\n').count() + 1).to_string(),
    ];
    for (key, value) in props {
        fields.push(key.clone());
        fields.push(match value {
            Scalar::Number(n) => n.to_string(),
            Scalar::Handler(id) => id.to_string(),
            Scalar::Bind(id) => format!("params.{id}"),
            Scalar::Text(s) | Scalar::Analysis(s) => s.clone(),
        });
    }
    fields
}

pub(super) fn compile(path: &str) -> Result<()> {
    use std::io::{self, Write};
    let (params, observations): (Vec<String>, Vec<String>) =
        serde_json::from_reader(io::stdin().lock())?;
    let (header, nodes) = link(Path::new(path), &params, &observations)?;
    let mut out = io::BufWriter::new(io::stdout().lock());
    writeln!(out, "{header}")?;
    for node in nodes {
        writeln!(out, "{node}")?;
    }
    out.flush()?;
    Ok(())
}

fn link(path: &Path, params: &[Param], observations: &[String]) -> Result<(Value, Vec<Value>)> {
    let mut remaining = 1 << 20;
    let at = Cursor::new(path, "");
    let root = path.canonicalize().map_err(|e| at.error(e))?;
    let dir = root
        .parent()
        .ok_or_else(|| at.error("expected a file path"))?;
    let mut assets = source::Assets { dir };
    let mut modules = Modules::default();
    let entry = modules.load(&root, params, &mut assets, &mut remaining)?;
    let main = &modules.units[entry].module;
    let view = main
        .functions
        .get(&main.root)
        .ok_or_else(|| at.error("expected export default function View() returning a Panel"))?;
    if !view.args.is_empty() {
        return Err(at.error("the default view must take no arguments"));
    }
    let mut scene = Scene {
        modules: &modules,
        params,
        observations,
        work: 0,
        demand: behavior::Usage::default(),
        live: BTreeSet::new(),
        bound: BTreeSet::new(),
        bottom: 0.,
        bytes: 0,
        nodes: vec![],
        panel: Props::new(),
    };
    scene.expand(entry, &view.body, &Props::new(), [0., 0.], 0, true)?;
    let local = scene
        .nodes
        .iter()
        .filter(|n| n["type"] == "Canvas" && n["state"] == "local")
        .count();
    modules.check_instances(at, local)?;
    let mut panel = object(&scene.panel);
    let cpp = modules.emit(&scene.live);
    if !cpp.is_empty() {
        panel["canvasNotes"] = json!(scene.demand.notes);
        panel["canvasSamples"] = json!(scene.demand.samples);
        panel["canvasAudio"] = json!(scene.demand.audio);
        panel["canvasFFT"] = json!(scene.demand.spectra != 0);
        panel["canvasSpectra"] = json!(scene.demand.spectra);
        panel["canvasHistory"] = json!(scene.demand.history);
        panel["canvasClock"] = json!(scene.demand.clock);
        panel["canvasParams"] = json!(scene.demand.params);
    }
    let bottom = scene.bottom.ceil() as u64;
    let options = panel.as_object_mut().unwrap();
    let width = options
        .remove("width")
        .and_then(|v| v.as_f64())
        .unwrap_or(760.) as u32;
    let height = options
        .remove("height")
        .and_then(|v| v.as_f64())
        .unwrap_or(420.) as u32;
    let background = options.remove("background").unwrap_or(json!("#0c141f"));
    Ok((
        json!({"width":width,"height":height,"background":background,"options":panel.to_string(),"cpp":cpp,"bound":scene.bound,"bottom":bottom}),
        scene.nodes,
    ))
}

struct Scene<'a> {
    modules: &'a Modules,
    params: &'a [Param],
    observations: &'a [String],
    work: usize,
    demand: behavior::Usage,
    live: BTreeSet<usize>,
    bound: BTreeSet<String>,
    bottom: f64,
    bytes: usize,
    nodes: Vec<Value>,
    panel: Props,
}

impl Scene<'_> {
    fn resolve(
        &mut self,
        at: Cursor<'_>,
        scope: usize,
        args: &BTreeMap<String, Expr>,
        env: &Props,
    ) -> Result<Props> {
        let mut result = Props::new();
        for (key, expr) in args {
            let value = match expr {
                Expr::Literal(value) => value,
                Expr::Reference(name, pos) if key.starts_with("on") && !env.contains_key(name) => {
                    let (owner, symbol, _) = self.modules.lookup(scope, name);
                    let Some(&id) = owner.module.program.handlers.get(symbol) else {
                        let site = Cursor { pos: *pos, ..at };
                        return Err(site.error(format!("unknown handler {name} for {key}")));
                    };
                    result.insert(key.clone(), Scalar::Handler(owner.offset + id));
                    continue;
                }
                Expr::Reference(name, _) => env.get(name).ok_or_else(|| {
                    at.error(format!("unknown reference {name}, use a literal, component prop, params.id or analysis.name"))
                })?,
            };
            result.insert(key.clone(), self.checked_prop(at, key, value)?);
        }
        Ok(result)
    }

    fn checked_prop(&mut self, at: Cursor<'_>, key: &str, value: &Scalar) -> Result<Scalar> {
        if let Scalar::Bind(id) = value
            && !self.params.contains(id)
        {
            return Err(at.error(format!("unknown parameter params.{id}")));
        }
        self.bytes += key.len()
            + match value {
                Scalar::Text(s) => s.len(),
                _ => 16,
            };
        if self.bytes > 2 * 1024 * 1024 {
            return Err(at.error("expanded props exceed 2 MiB"));
        }
        Ok(value.clone())
    }

    fn expand(
        &mut self,
        scope: usize,
        node: &Node,
        env: &Props,
        origin: [f64; 2],
        depth: usize,
        root: bool,
    ) -> Result<[f64; 2]> {
        let unit = &self.modules.units[scope];
        let at = Cursor {
            pos: node.pos,
            path: &unit.path,
            source: &unit.source,
        };
        self.work += 1;
        if depth >= 48 || self.work > 4096 {
            return Err(at.error(
                "view exceeds 48 nested or 4096 expanded elements, check component recursion",
            ));
        }
        let tag = node.tag.as_str();
        let mut args = self.resolve(at, scope, &node.props, env)?;
        let (owner, symbol, target) = self.modules.lookup(scope, tag);
        let function = owner.module.functions.get(symbol);
        // An explicit className prop lets a component forward the class to its own sheet.
        let forwards_class = function.is_some_and(|f| f.args.contains_key("className"));
        if !forwards_class {
            if let Some(classes) = args.remove("className") {
                let Scalar::Text(classes) = classes else {
                    return Err(at.error("className must be a string"));
                };
                let mut styled = unit.sheet.resolve(at, &classes)?;
                styled.extend(args);
                args = styled;
            }
            if !node.inline.is_empty() {
                args.extend(self.resolve(at, scope, &node.inline, env)?);
            }
        }
        if let Some(function) = function {
            if !node.children.is_empty() {
                return Err(at.error(format!("<{tag}> does not accept children")));
            }
            if forwards_class && !node.inline.is_empty() {
                return Err(at.error(format!(
                    "<{tag}> declares className and cannot take inline styles"
                )));
            }
            for (key, arg) in &function.args {
                match (args.get(key), &arg.default) {
                    (Some(value), _) if arg.accepts(value) => {}
                    (None, Some(default)) => {
                        args.insert(key.clone(), self.checked_prop(at, key, default)?);
                    }
                    _ => return Err(at.error(format!("<{tag}> requires {key} of type {}", arg.ty))),
                }
            }
            if let Some(key) = args.keys().find(|key| !function.args.contains_key(*key)) {
                return Err(at.error(format!("unexpected prop {key} on <{tag}>")));
            }
            return self.expand(target, &function.body, &args, origin, depth + 1, root);
        }
        if root != (tag == "Panel") {
            return Err(at.error("the default view must return exactly one outer Panel"));
        }
        let mut props = args;
        if tag == "Readout" {
            props
                .entry("source".into())
                .or_insert_with(|| Scalar::Text("output".into()));
            if !matches!(props["source"], Scalar::Analysis(_)) {
                props
                    .entry("metric".into())
                    .or_insert_with(|| Scalar::Text("rms".into()));
            }
        }
        schema::validate(at, tag, &props, !node.children.is_empty())?;
        // Validate effects at the final event sink, after component forwarding.
        // Read-only meters still need a stock control for the parameter.
        // A custom input surface can own several host parameters.
        if !matches!(tag, "Value" | "Canvas") {
            for key in ["bind", "bindX", "bindY"] {
                if let Some(Scalar::Bind(id)) = props.get(key) {
                    self.bound.insert(id.clone());
                }
            }
        }
        let mut draw_clock = false;
        let mut draw_pointer = false;
        let mut reads_signal = false;
        let mut reads_band = false;
        let mut reads_audio = false;
        for (k, value) in &props {
            let Scalar::Handler(id) = value else { continue };
            self.live.insert(*id);
            let usage = self.modules.usage(*id);
            self.demand.notes |= usage.notes;
            self.demand.samples |= usage.samples;
            draw_pointer |= k == "onDraw" && usage.pointer;
            draw_clock |= k == "onDraw" && usage.clock;
            reads_signal |= usage.scalar;
            reads_audio |= usage.audio;
            self.demand.spectra |= usage.spectra;
            reads_band |= usage.band;
            self.demand.history |= usage.history;
            self.demand.clock |= k == "onFrame" || (tag == "Canvas" && usage.clock);
            self.demand.params.extend(&usage.params);
            if usage.bound && !props.contains_key("bind") {
                return Err(at.error(format!("{k} uses its parameter. Add bind={{params.name}}")));
            }
            if k == "onDraw" && usage.effect {
                return Err(
                    at.error("onDraw must be pure, put state changes in onFrame or input events")
                );
            }
            if k != "onDraw" && usage.draws {
                return Err(at.error("draw only inside onDraw"));
            }
            if usage.sets_bound
                && let Some(Scalar::Bind(id)) = props.get("bind")
            {
                self.bound.insert(id.clone());
            }
            self.bound
                .extend(usage.writes.iter().map(|&i| self.params[i].clone()));
            if k == "onFrame" && (usage.sets_bound || !usage.writes.is_empty()) {
                return Err(at.error("edit host parameters in input events only"));
            }
        }
        let x = num(&props, "x", 0.);
        let y = num(&props, "y", 0.);
        let left = x + origin[0];
        let top = y + origin[1];
        if left.abs() > 65536. || top.abs() > 65536. {
            return Err(at.error("layout exceeds ±65536 pixels"));
        }
        if root {
            if let Some(src) = props.remove("shader") {
                let shorthand = Props::from([("src".into(), src)]);
                self.nodes.push(json!([layer("Shader", at, &shorthand)]));
            }
            self.panel = props.clone();
        } else if tag == "Shader" {
            props.insert("x".into(), Scalar::Number(left));
            props.insert("y".into(), Scalar::Number(top));
            let mut rows = vec![layer(tag, at, &props)];
            for child in &node.children {
                let pos = Cursor {
                    pos: child.pos,
                    ..at
                };
                if !matches!(
                    child.tag.as_str(),
                    "Texture" | "Buffer" | "Uniform" | "Compute"
                ) || !child.children.is_empty()
                    || !child.inline.is_empty()
                {
                    return Err(pos.error("expected Texture, Uniform, Buffer or Compute in Shader"));
                }
                let resource = self.resolve(pos, scope, &child.props, env)?;
                if resource.keys().any(|k| k.starts_with("on")) {
                    return Err(pos.error("shader resources do not accept handlers"));
                }
                rows.push(layer(&child.tag, pos, &resource));
            }
            self.nodes.push(json!(rows));
            return Ok([x + num(&props, "width", 0.), y + num(&props, "height", 0.)]);
        } else if !matches!(tag, "Group" | "Column" | "Row") {
            let mut value = object(&props);
            value["type"] = json!(tag);
            value["x"] = json!(left);
            value["y"] = json!(top);
            if let Some(Scalar::Analysis(name)) = props.get("source") {
                if let Some(i) = self.observations.iter().position(|id| id == name) {
                    value["source"] = json!("tap");
                    value["tapIndex"] = json!(i);
                } else {
                    let (source, metric) = match name.as_str() {
                        "input" | "inRms" => ("input", "rms"),
                        "output" | "outRms" => ("output", "rms"),
                        "peakHz" | "correlation" | "monoLoss" | "rms" | "peak" => {
                            ("output", name.as_str())
                        }
                        "inPeak" => ("input", "peak"),
                        "outPeak" => ("output", "peak"),
                        "delta" => ("delta", "rms"),
                        _ => {
                            return Err(at.error(format!(
                                "unknown analysis.{name}, use an observation declared with tap()"
                            )));
                        }
                    };
                    value["source"] = json!(source);
                    value["metric"] = json!(metric);
                }
            }
            // A scalar observation already has its own mailbox. Only level
            // or frequency measurements require the full audio bridge.
            if reads_signal && value["source"] != "tap" {
                reads_audio = true;
            }
            if reads_band || (reads_signal && value["metric"] == "peakHz") {
                self.demand.spectra |= match value["source"].as_str() {
                    Some("input") => 1,
                    Some("delta") => 4,
                    _ if reads_band => 2,
                    _ => 8,
                };
            }
            // Only the bundled spectrum follower can sleep between FFT
            // frames. A user onFrame may have its own independent clock.
            if unit.path == Path::new(modules::UI) && value["signalKind"] == "spectrum" {
                value["followSpectrum"] = json!(true);
            }
            if draw_pointer {
                value["drawPointer"] = json!(true);
            }
            if draw_clock {
                value["drawClock"] = json!(true);
            }
            if reads_audio {
                value["usesAudio"] = json!(true);
                self.demand.audio = true;
            }
            self.bottom = self.bottom.max(top + num(&props, "height", 0.));
            self.nodes.push(value);
        }
        let first_child = self.nodes.len();
        let gap = num(&props, "gap", 0.);
        let mut offset = [0., 0.];
        let mut size = [0.0_f64; 2];
        for child in &node.children {
            let child_size = self.expand(
                scope,
                child,
                env,
                [left + offset[0], top + offset[1]],
                depth + 1,
                false,
            )?;
            for i in 0..2 {
                size[i] = size[i].max(offset[i] + child_size[i]);
            }
            match tag {
                "Row" => offset[0] = size[0] + gap,
                "Column" => offset[1] = size[1] + gap,
                _ => {}
            }
        }
        // Keep a single node graph and callback state. Only group origins
        // change between the two compositions, including nested components.
        if tag == "Group" && (props.contains_key("compactX") || props.contains_key("compactY")) {
            if !self.panel.contains_key("compactWidth") {
                return Err(
                    at.error("compact positions require compactWidth and compactHeight on Panel")
                );
            }
            for node in &mut self.nodes[first_child..] {
                if node.is_array() {
                    continue;
                }
                for (key, base) in [("compactX", x), ("compactY", y)] {
                    let offset = node[key].as_f64().unwrap_or(0.) + num(&props, key, base) - base;
                    if offset.abs() > 65536. {
                        return Err(at.error("compact offset exceeds ±65536 pixels"));
                    }
                    node[key] = json!(offset);
                }
            }
        }
        Ok([
            x + num(&props, "width", size[0]),
            y + num(&props, "height", size[1]),
        ])
    }
}

#[cfg(test)]
mod tests;
