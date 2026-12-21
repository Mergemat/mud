//! Static native editor frontend. Nothing from a view runs at build time.
//! Layout and component expansion finish before the host sees the scene.
mod assets;
mod behavior;
mod modules;
mod parser;
mod schema;
mod shader;
mod source;
mod style;

use crate::compiler::Param;
use anyhow::Result;
use modules::Modules;
use parser::{Expr, Node};
use serde::Serialize;
use serde_json::{Value, json};
use source::Cursor;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Clone, Serialize)]
#[serde(untagged)]
enum Scalar {
    Text(String),
    Number(f64),
    Bind(String),
    Analysis(String),
}

type Props = BTreeMap<String, Scalar>;

fn num(props: &Props, key: &str, fallback: f64) -> f64 {
    match props.get(key) {
        Some(Scalar::Number(x)) => *x,
        _ => fallback,
    }
}

/// Compile a MUDX view and embed its local assets. The caller resolves any named
/// analysis references, and removes the build-only dependencies field.
pub fn compile(path: &Path, params: &[Param]) -> Result<Value> {
    compile_linked(path, params, &mut |name, node| {
        node["analysis"] = json!(name);
        Ok(())
    })
}

type Resolve<'a> =
    dyn FnMut(&str, &mut Value) -> std::result::Result<(), crate::compiler::Diagnostic> + 'a;

pub(crate) fn compile_linked(
    path: &Path,
    params: &[Param],
    resolve: &mut Resolve<'_>,
) -> Result<Value> {
    let mut remaining = 1 << 20;
    let at = Cursor::new(path, "");
    let root = path.canonicalize().map_err(|e| at.error(e))?;
    let dir = root
        .parent()
        .ok_or_else(|| at.error("expected a file path"))?;
    let mut assets = source::Assets {
        dir,
        dependencies: vec![],
        shaders: 0,
    };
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
        assets,
        resolve,
        work: 0,
        demand: behavior::Usage::default(),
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
    let mut result = json!(scene.panel);
    modules.emit(&mut result);
    if result.get("cpp").is_some() {
        if scene.demand.notes {
            result["canvasNotes"] = json!(true);
        }
        result["canvasAudio"] = json!(scene.demand.audio);
        result["canvasFFT"] = json!(scene.demand.fft);
        result["canvasHistory"] = json!(scene.demand.history);
        result["canvasClock"] = json!(scene.demand.clock);
        result["canvasParams"] = json!(scene.demand.params);
    }
    result["version"] = json!(1);
    result["nodes"] = Value::Array(scene.nodes);
    result["dependencies"] = json!(scene.assets.dependencies);
    Ok(result)
}

struct Scene<'a, 'b> {
    resolve: &'a mut Resolve<'b>,
    modules: &'a Modules,
    params: &'a [Param],
    assets: source::Assets<'a>,
    work: usize,
    demand: behavior::Usage,
    bytes: usize,
    nodes: Vec<Value>,
    panel: Props,
}

impl Scene<'_, '_> {
    fn resolve(
        &mut self,
        at: Cursor<'_>,
        args: &BTreeMap<String, Expr>,
        env: &Props,
    ) -> Result<Props> {
        let mut result = Props::new();
        for (key, expr) in args {
            let value = match expr {
                Expr::Literal(value) => value,
                Expr::Reference(name) => env.get(name).ok_or_else(|| {
                    at.error(format!("unknown reference {name}, use a literal, component prop, params.id or analysis.name"))
                })?,
            };
            result.insert(key.clone(), self.checked_prop(at, key, value)?);
        }
        Ok(result)
    }

    fn checked_prop(&mut self, at: Cursor<'_>, key: &str, value: &Scalar) -> Result<Scalar> {
        if let Scalar::Bind(id) = value
            && !self.params.iter().any(|param| &param.id == id)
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
        let mut reads_signal = false;
        let mut reads_audio = false;
        let mut args = if matches!(tag, "Canvas" | "Button") {
            let mut resolved = Props::new();
            for (k, v) in &node.props {
                if k.starts_with("on") {
                    let Expr::Reference(name) = v else {
                        return Err(at.error("Canvas handlers must reference functions"));
                    };
                    let (owner, symbol, _) = self.modules.lookup(scope, name);
                    let p = &owner.module.program;
                    let Some(&index) = p.handlers.get(symbol) else {
                        return Err(at.error(format!(
                            "unknown handler {name}, declare function {name}(c: Canvas2D)"
                        )));
                    };
                    let usage = &p.usage[index - 1];
                    self.demand.notes |= usage.notes;
                    reads_signal |= usage.scalar;
                    reads_audio |= usage.audio;
                    self.demand.fft |= usage.fft;
                    self.demand.history |= usage.history;
                    self.demand.clock |= k == "onFrame" || (tag == "Canvas" && usage.clock);
                    self.demand.params.extend(&usage.params);
                    if usage.bound && !node.props.contains_key("bind") {
                        return Err(at.error(format!(
                            "Canvas handler {name} uses its parameter. Add bind={{params.name}}"
                        )));
                    }
                    if k == "onDraw" && usage.effect {
                        return Err(at.error(
                            "onDraw must be pure, put state changes in onFrame or input events",
                        ));
                    }
                    if k != "onDraw" && usage.draws {
                        return Err(at.error("draw only inside onDraw"));
                    }
                    if k == "onFrame" && usage.edits {
                        return Err(at.error("edit host parameters in input events only"));
                    }
                    resolved.insert(k.clone(), Scalar::Number((owner.offset + index) as f64));
                } else {
                    let arg = BTreeMap::from([(k.clone(), v.clone())]);
                    resolved.extend(self.resolve(at, &arg, env)?);
                }
            }
            resolved
        } else {
            self.resolve(at, &node.props, env)?
        };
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
                args.extend(self.resolve(at, &node.inline, env)?);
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
            return self
                .expand(target, &function.body, &args, origin, depth + 1, root)
                .map_err(|mut e| {
                    if let Some(err) = e.downcast_mut::<crate::compiler::Diagnostic>()
                        && err.file == modules::UI
                    {
                        err.file = at.path.display().to_string();
                        let prefix = &at.source[..at.pos];
                        err.line = prefix.bytes().filter(|&c| c == b'\n').count() + 1;
                        err.column = prefix.rsplit('\n').next().unwrap().chars().count() + 1;
                    }
                    e
                });
        }
        if root != (tag == "Panel") {
            return Err(at.error("the default view must return exactly one outer Panel"));
        }
        let mut props = args;
        schema::validate(at, tag, &props, !node.children.is_empty())?;
        schema::control(at, tag, &mut props, self.params)?;
        let x = num(&props, "x", 0.);
        let y = num(&props, "y", 0.);
        let left = x + origin[0];
        let top = y + origin[1];
        if left.abs() > 65536. || top.abs() > 65536. {
            return Err(at.error("layout exceeds ±65536 pixels"));
        }
        if root {
            props
                .entry("background".into())
                .or_insert_with(|| Scalar::Text("#000000".into()));
            self.panel = props.clone();
        } else if !matches!(tag, "Group" | "Column" | "Row") {
            if tag == "Shader"
                && let Some(Scalar::Text(file)) = props.remove("src")
            {
                let (shader_path, mut source) = self.assets.shader(at, &file)?;
                let samples = num(&props, "samples", 1.) as u32;
                let passes = num(&props, "passes", 1.) as u32;
                let image = props.contains_key("image");
                if file.ends_with(".wgsl") {
                    let (metal, web, spirv) =
                        shader::compile(&shader_path, &source, samples, passes, image)?;
                    source = metal;
                    props.insert("spirv".into(), Scalar::Text(spirv));
                    props.insert("wgsl".into(), Scalar::Text(web));
                } else if passes > 1 || samples > 1 || image {
                    return Err(at.error("shader passes, samples and image require WGSL"));
                }
                props.insert("source".into(), Scalar::Text(source));
                props
                    .entry("fill".into())
                    .or_insert_with(|| Scalar::Text("#00000000".into()));
            }
            let mut value = json!(props);
            assets::embed(&mut self.assets, at, tag, &mut value, &mut self.bytes)?;
            if let Some(Scalar::Text(name)) = props.get("image") {
                let mut texture = json!({"src":name});
                assets::embed(&mut self.assets, at, "Image", &mut texture, &mut self.bytes)?;
                value["image"] = json!(format!(
                    "data:image/png;base64,{}",
                    texture["png"].as_str().unwrap()
                ));
            }
            value["type"] = json!(tag);
            value["x"] = json!(left);
            value["y"] = json!(top);
            if let Some(Scalar::Analysis(name)) = props.get("source") {
                value.as_object_mut().unwrap().remove("source");
                (self.resolve)(name, &mut value).map_err(|mut err| {
                    err.file = at.path.display().to_string();
                    let prefix = &at.source[..at.pos];
                    err.line = prefix.bytes().filter(|b| *b == b'\n').count() + 1;
                    err.column = prefix.rsplit('\n').next().unwrap().chars().count() + 1;
                    err
                })?;
            }
            // A scalar observation already has its own mailbox. Only level
            // or frequency measurements require the full audio bridge.
            if reads_signal && value["source"] != "tap" {
                reads_audio = true;
                self.demand.fft |= value["metric"] == "peakHz";
            }
            if reads_audio {
                value["usesAudio"] = json!(true);
                self.demand.audio = true;
            }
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
