//! Static native editor frontend. Nothing from a view runs at build time.
//! Layout and component expansion finish before the host sees the scene.
mod parser;
mod schema;
mod source;
mod style;

use crate::compiler::Param;
use anyhow::Result;
use parser::{Expr, Module, Node};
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

/// Compile a TSX view and embed its local assets. The caller resolves any named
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
    let source = source::read(path, &mut remaining)?;
    let at = Cursor::new(path, &source);
    let mut parser = at;
    let module = parser.module()?;
    let root = path.canonicalize().map_err(|e| at.error(e))?;
    let dir = root
        .parent()
        .ok_or_else(|| at.error("expected a file path"))?;
    let mut sheet = style::Sheet::default();
    let mut assets = source::Assets {
        dir,
        dependencies: vec![],
        shaders: 0,
    };
    for &(pos, ref file) in &module.imports {
        let css = assets.local(Cursor { pos, ..at }, file, "css")?;
        let text = source::read(&css, &mut remaining)?;
        sheet.parse(Cursor::new(&css, &text))?;
    }
    let mut scene = Scene {
        at,
        module: &module,
        params,
        sheet,
        assets,
        resolve,
        work: 0,
        bytes: 0,
        nodes: vec![],
        panel: Props::new(),
    };
    scene.expand(
        &module.functions[&module.root].body,
        &Props::new(),
        [0., 0.],
        0,
        true,
    )?;
    let mut result = json!(scene.panel);
    result["version"] = json!(1);
    result["nodes"] = Value::Array(scene.nodes);
    result["dependencies"] = json!(scene.assets.dependencies);
    Ok(result)
}

struct Scene<'a, 'b> {
    resolve: &'a mut Resolve<'b>,
    at: Cursor<'a>,
    module: &'a Module,
    params: &'a [Param],
    sheet: style::Sheet,
    assets: source::Assets<'a>,
    work: usize,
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
            result.insert(key.clone(), value.clone());
        }
        Ok(result)
    }

    fn expand(
        &mut self,
        node: &Node,
        env: &Props,
        origin: [f64; 2],
        depth: usize,
        root: bool,
    ) -> Result<[f64; 2]> {
        let at = Cursor {
            pos: node.pos,
            ..self.at
        };
        self.work += 1;
        if depth >= 48 || self.work > 4096 {
            return Err(at.error(
                "view exceeds 48 nested or 4096 expanded elements, check component recursion",
            ));
        }
        let tag = node.tag.as_str();
        let mut args = self.resolve(at, &node.props, env)?;
        if let Some(function) = self.module.functions.get(tag) {
            if !node.children.is_empty() || !node.inline.is_empty() {
                return Err(at.error("local components accept only their declared props"));
            }
            for (key, ty) in &function.args {
                if !matches!(
                    (ty.as_str(), args.get(key)),
                    ("number", Some(Scalar::Number(_)))
                        | ("string", Some(Scalar::Text(_)))
                        | ("Param", Some(Scalar::Bind(_)))
                        | ("Analysis", Some(Scalar::Analysis(_)))
                ) {
                    return Err(at.error(format!("<{tag}> requires {key} of type {ty}")));
                }
            }
            if function.args.len() != args.len() {
                return Err(at.error(format!("unexpected prop on <{tag}>")));
            }
            return self.expand(&function.body, &args, origin, depth + 1, root);
        }
        if root != (tag == "Panel") {
            return Err(at.error("the default view must return exactly one outer Panel"));
        }
        let mut props = match args.remove("className") {
            Some(Scalar::Text(classes)) => self.sheet.resolve(at, &classes)?,
            Some(_) => return Err(at.error("className must be a string")),
            None => Props::new(),
        };
        props.extend(args);
        props.extend(self.resolve(at, &node.inline, env)?);
        schema::validate(at, tag, &props, !node.children.is_empty())?;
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
            if let Some(Scalar::Text(file)) = props.remove("src") {
                props.insert(
                    "source".into(),
                    Scalar::Text(self.assets.shader(at, &file)?),
                );
                props
                    .entry("fill".into())
                    .or_insert_with(|| Scalar::Text("#00000000".into()));
            }
            let mut value = json!(props);
            value["type"] = json!(tag);
            value["x"] = json!(left);
            value["y"] = json!(top);
            if let Some(Scalar::Analysis(name)) = props.get("source") {
                value.as_object_mut().unwrap().remove("source");
                (self.resolve)(name, &mut value).map_err(|mut err| {
                    let prefix = &at.source[..at.pos];
                    err.line = prefix.bytes().filter(|b| *b == b'\n').count() + 1;
                    err.column = prefix.rsplit('\n').next().unwrap().chars().count() + 1;
                    err
                })?;
            }
            self.nodes.push(value);
        }
        let gap = num(&props, "gap", 0.);
        let mut offset = [0., 0.];
        let mut size = [0.0_f64; 2];
        for child in &node.children {
            let child_size = self.expand(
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
        Ok([
            x + num(&props, "width", size[0]),
            y + num(&props, "height", size[1]),
        ])
    }
}

#[cfg(test)]
mod tests;
