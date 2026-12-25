//! Link MUDX resources against Naga's validated, specialized module. The host
//! consumes a dense layout, independent of user-chosen WGSL groups/bindings.
use super::{Result, reserve};
use naga::{
    AddressSpace, ImageClass, ImageDimension, Module, ResourceBinding, ScalarKind, ShaderStage,
    TypeInner, valid::ModuleInfo,
};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub struct Plan {
    pub slots: HashMap<ResourceBinding, (u32, u8)>,
    pub resources: Vec<Value>,
    pub kernels: Vec<Value>,
    pub sizes: Vec<u32>,
    audio: bool,
    spectra: u8,
    discard: bool,
}

fn words(value: &str, params: &[Value]) -> Result<Vec<Value>> {
    let mut out = Vec::new();
    for part in value.split(',').map(str::trim) {
        if let Some(id) = part.strip_prefix("params.") {
            let idx = params
                .iter()
                .position(|x| x == id)
                .ok_or_else(|| format!("unknown parameter '{id}'"))?;
            out.push(json!({"param":idx}));
        } else {
            let bits = if let Some(n) = part.strip_suffix('u') {
                n.parse::<u32>()?
            } else if let Some(n) = part.strip_suffix('i') {
                n.parse::<i32>()? as u32
            } else {
                let n = part.parse::<f32>()?;
                if !n.is_finite() {
                    return Err("uniform values must be finite".into());
                }
                n.to_bits()
            };
            out.push(json!({"bits":bits}));
        }
    }
    Ok(out)
}

// These bits are shared with ShaderData.hpp. Peak frequency needs the
// output transform but does not require copying a spectrum to the shader.
pub(crate) fn spectrum(name: &str) -> u8 {
    match name {
        "input" => 1,
        "output" => 2,
        "delta" => 4,
        "peakHz" => 8,
        _ => 0,
    }
}

// Inspect validated expressions, including helper functions. Direct member
// indexing is the usual case. Copying or passing the entire MUD block
// conservatively requests all fields.
fn demand(module: &Module, system: u32) -> (bool, u8) {
    use naga::Expression as E;
    let Some((u, var)) = module.global_variables.iter().find(|(_, v)| {
        v.binding
            == Some(ResourceBinding {
                group: system,
                binding: 0,
            })
    }) else {
        return (false, 0);
    };
    let TypeInner::Struct { members, .. } = &module.types[var.ty].inner else {
        return (true, 7);
    };
    let mut audio = false;
    let mut spectra = 0;
    for fun in module
        .functions
        .iter()
        .map(|(_, f)| f)
        .chain(module.entry_points.iter().map(|e| &e.function))
    {
        let root = |h| matches!(fun.expressions[h], E::GlobalVariable(g) if g == u);
        for (_, expr) in fun.expressions.iter() {
            match *expr {
                E::AccessIndex { base, index } if root(base) => {
                    match members[index as usize].name.as_deref() {
                        Some("resolution" | "time" | "paramCount" | "params" | "custom") => {}
                        Some("rate" | "live" | "rms" | "peak" | "correlation" | "monoLoss") => {
                            audio = true
                        }
                        Some(name) if spectrum(name) != 0 => spectra |= spectrum(name),
                        _ => return (true, 7),
                    }
                }
                E::Load { pointer } if root(pointer) => return (true, 7),
                _ => {}
            }
        }
    }
    (audio || spectra != 0, spectra)
}

impl Plan {
    pub fn link(module: &Module, info: &ModuleInfo, config: &Value, system: u32) -> Result<Self> {
        let (audio, spectra) = demand(module, system);
        let mut out = Self {
            audio,
            spectra,
            discard: module.entry_points.iter().enumerate().any(|(i, ep)| {
                ep.stage == ShaderStage::Fragment && info.get_entry_point(i).may_kill
            }),
            ..Self::default()
        };
        let args = config["args"].as_array().map_or(&[][..], Vec::as_slice);
        let params = config["params"].as_array().map_or(&[][..], Vec::as_slice);
        let mut inputs = HashMap::new();
        let mut dispatches = Vec::new();
        for arg in args {
            let name = arg["name"].as_str().ok_or("missing shader input name")?;
            if arg["kind"] == "Compute" {
                dispatches.push(arg);
                continue;
            }
            if inputs.insert(name, arg).is_some() {
                return Err(format!("duplicate shader input '{name}'").into());
            }
        }
        let mut used = HashSet::new();
        let mut buffers = [false; 30];
        let mut textures = [false; 128];
        let mut samplers = [false; 16];
        for (_, var) in module.global_variables.iter() {
            if let Some(b) = var.binding
                && b.group == system
            {
                let slot = b.binding as usize;
                match slot {
                    0 | 1 => buffers[slot] = true,
                    2 | 3 | 5 => textures[slot] = true,
                    4 => samplers[slot] = true,
                    _ => return Err("invalid wrapper binding".into()),
                }
                out.slots.insert(b, (b.binding, b.binding as u8));
            }
        }
        for (h, var) in module.global_variables.iter() {
            let Some(b) = var.binding else { continue };
            if b.group == system {
                continue;
            }
            let name = var.name.as_deref().ok_or("unnamed layer resource")?;
            let ty = &module.types[var.ty].inner;
            let arg = inputs.remove(name);
            let kind = match (var.space, ty) {
                (AddressSpace::Uniform, _) => "Uniform",
                (AddressSpace::Storage { .. }, _) => "Buffer",
                (
                    _,
                    TypeInner::Image {
                        dim: ImageDimension::D2,
                        arrayed: false,
                        class:
                            ImageClass::Sampled {
                                kind: ScalarKind::Float,
                                multi: false,
                            },
                    },
                ) => "Texture",
                (_, TypeInner::Sampler { comparison: false }) => "Sampler",
                _ => return Err(format!("unsupported resource '{name}' in a MUDX layer").into()),
            };
            let arg = match arg {
                Some(a) if a["kind"] == kind => a,
                None if kind == "Sampler" => &Value::Null,
                _ => {
                    return Err(format!(
                        "expected <{kind} name=\"{name}\" ... /> for WGSL resource"
                    )
                    .into());
                }
            };
            let slot = reserve(
                match kind {
                    "Texture" => &mut textures[..],
                    "Sampler" => &mut samplers[..],
                    _ => &mut buffers[..],
                },
                b.binding as u64,
            )?;
            let binding = 6 + out.resources.len() as u32;
            if out.slots.insert(b, (binding, slot)).is_some() {
                return Err(format!("duplicate group/binding for '{name}'").into());
            }
            let mut stages = 0;
            for (i, ep) in module.entry_points.iter().enumerate() {
                if info.get_entry_point(i)[h].is_empty() {
                    continue;
                }
                stages |= if ep.stage == ShaderStage::Compute {
                    2
                } else {
                    1
                };
            }
            let mut r = json!({"kind":kind,"name":name,"slot":slot,"binding":binding,"group":b.group,"original":b.binding,"stages":stages});
            match kind {
                "Uniform" | "Buffer" => {
                    let min = ty.size(module.to_ctx());
                    let bytes = u32::try_from(arg["bytes"].as_u64().unwrap_or(0))?;
                    let bytes = if bytes == 0 { min } else { bytes };
                    if bytes < min || bytes % 4 != 0 {
                        return Err(format!(
                            "'{name}' requires at least {min} bytes, aligned to four"
                        )
                        .into());
                    }
                    r["bytes"] = json!(bytes);
                    if kind == "Uniform" {
                        let data = words(arg["value"].as_str().unwrap_or(""), params)?;
                        if data.len() * 4 > bytes as usize {
                            return Err(format!("too many uniform values for '{name}'").into());
                        }
                        r["values"] = json!(data);
                    }
                    if ty.needs_host_buffer_byte_size(&module.types) {
                        out.sizes.push(bytes)
                    }
                }
                "Texture" => r["image"] = arg["image"].clone(),
                _ => (),
            }
            out.resources.push(r);
        }
        if let Some(name) = inputs.keys().next() {
            return Err(format!("no WGSL resource named '{name}'").into());
        }
        for d in dispatches {
            let (i, ep) = module
                .entry_points
                .iter()
                .enumerate()
                .find(|(_, e)| e.stage == ShaderStage::Compute && d["name"] == e.name)
                .ok_or_else(|| format!("unknown compute entry {}", d["name"]))?;
            used.insert(&ep.name);
            let mut memory = Vec::new();
            for (h, var) in module.global_variables.iter() {
                if var.space == AddressSpace::WorkGroup && !info.get_entry_point(i)[h].is_empty() {
                    let bytes = module.types[var.ty].inner.size(module.to_ctx());
                    memory.push((bytes + 15) & !15);
                }
            }
            out.kernels.push(
                json!({"entry":ep.name,"metal":ep.name,"threads":ep.workgroup_size,
                "groups":[d["x"],d["y"],d["z"]],"shared":memory}),
            );
        }
        for ep in &module.entry_points {
            if ep.stage == ShaderStage::Compute && !used.contains(&ep.name) {
                return Err(format!("missing <Compute entry=\"{}\" />", ep.name).into());
            }
        }
        Ok(out)
    }
    pub fn json(&self) -> Value {
        json!({"audio":self.audio,"fft":self.spectra != 0,"spectra":self.spectra,"discard":self.discard,"resources":self.resources,"kernels":self.kernels,"sizes":self.sizes})
    }
}
