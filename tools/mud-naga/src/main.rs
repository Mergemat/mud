//! Build-time bridge. The view command lowers MUDX to native nodes and C++.
//! WGSL comes in on stdin. stdout is a line of SPIR-V
//! words in the editor's hex format, optional layer JSON, then Metal source.
//! Either part may be empty. No intermediate files or runtime shader tools.
mod layer;
mod view;
mod vulkan;
use naga::{
    AddressSpace, Module, Scalar, SourceLocation, StorageAccess, TypeInner, VectorSize,
    back::{PipelineConstants, msl, pipeline_constants::process_overrides, spv},
    proc::{BoundsCheckPolicies, BoundsCheckPolicy},
    valid::{ModuleInfo, ValidationFlags, Validator},
};
use std::{
    env,
    error::Error,
    io::{self, Read, Write},
    process::ExitCode,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn located(location: Option<SourceLocation>, error: &dyn Error) -> String {
    let (line, col) = location.map_or((1, 1), |l| (l.line_number, l.line_position));
    let mut text = format!("{line}\t{col}\t{error}");
    let mut cause = error.source();
    while let Some(inner) = cause {
        text.push_str(&format!(": {inner}"));
        cause = inner.source();
    }
    text
}

// WGSL may choose any bind group. Relocate the appended declarations to
// a free group before Naga validates collisions, using the parsed spans.
fn check_layer(module: &mut Module, source: &str, user_lines: u32) -> Result<u32> {
    if module
        .entry_points
        .iter()
        .filter(|e| e.stage != naga::ShaderStage::Compute)
        .count()
        != 2
    {
        return Err("MUD layers provide their own graphics entry points. Use fn mud and optional @compute kernels".into());
    }
    let mut groups = std::collections::HashSet::new();
    let mut wrapper = Vec::new();
    for (handle, var) in module.global_variables.iter() {
        if var.space == AddressSpace::Immediate {
            return Err("use a named uniform for immediate data in a layer".into());
        }
        if let Some(binding) = var.binding {
            if module
                .global_variables
                .get_span(handle)
                .location(source)
                .line_number
                > user_lines
            {
                wrapper.push(handle);
            } else {
                groups.insert(binding.group);
            }
        }
    }
    let system = (0..=u32::MAX)
        .find(|g| !groups.contains(g))
        .ok_or("no free bind group")?;
    for handle in wrapper {
        if let Some(binding) = &mut module.global_variables[handle].binding {
            binding.group = system;
        }
    }
    let vector = |ty, size| {
        module.types[ty].inner
            == TypeInner::Vector {
                size,
                scalar: Scalar::F32,
            }
    };
    let valid = module.functions.iter().any(|(_, f)| {
        f.name.as_deref() == Some("mud")
            && f.arguments.len() == 1
            && vector(f.arguments[0].ty, VectorSize::Bi)
            && f.result
                .as_ref()
                .is_some_and(|r| vector(r.ty, VectorSize::Quad))
    });
    if !valid {
        return Err("expected fn mud(uv: vec2f) -> vec4f".into());
    }
    Ok(system)
}

fn bounds() -> BoundsCheckPolicies {
    BoundsCheckPolicies {
        index: BoundsCheckPolicy::Restrict,
        buffer: BoundsCheckPolicy::Restrict,
        image_load: BoundsCheckPolicy::ReadZeroSkipWrite,
        binding_array: BoundsCheckPolicy::Restrict,
    }
}

fn reserve(slots: &mut [bool], preferred: u64) -> Result<u8> {
    let index = if preferred < slots.len() as u64 && !slots[preferred as usize] {
        preferred as usize
    } else {
        slots
            .iter()
            .position(|slot| !slot)
            .ok_or("Metal resource limit exceeded")?
    };
    slots[index] = true;
    Ok(index as u8)
}

fn metal(module: &Module, info: &ModuleInfo, mut plan: Option<&mut layer::Plan>) -> Result<String> {
    let mut options = msl::Options {
        lang_version: (2, 4),
        bounds_check_policies: bounds(),
        fake_missing_bindings: false,
        ..Default::default()
    };
    for (i, entry) in module.entry_points.iter().enumerate() {
        let mut map = msl::EntryPointResources {
            immediates_buffer: Some(29),
            sizes_buffer: Some(30),
            ..Default::default()
        };
        let mut buffers = [false; 30];
        let mut textures = [false; 128];
        let mut samplers = [false; 16];
        for (handle, var) in module.global_variables.iter() {
            let Some(binding) = var.binding else { continue };
            if info.get_entry_point(i)[handle].is_empty() {
                continue;
            }
            let mut ty = &module.types[var.ty].inner;
            if let TypeInner::BindingArray { base, .. } = *ty {
                ty = &module.types[base].inner;
            }
            let preferred = if let Some(p) = plan.as_ref() {
                p.slots[&binding].1 as u64
            } else {
                buffers[29] = true;
                binding.group as u64 * 8 + binding.binding as u64
            };
            let mut target = msl::BindTarget::default();
            match ty {
                TypeInner::Image {
                    class: naga::ImageClass::External,
                    ..
                } => {
                    target.external_texture = Some(msl::BindExternalTextureTarget {
                        planes: [
                            reserve(&mut textures, preferred)?,
                            reserve(&mut textures, preferred + 1)?,
                            reserve(&mut textures, preferred + 2)?,
                        ],
                        params: reserve(&mut buffers, preferred)?,
                    });
                }
                TypeInner::Image { .. } => {
                    target.texture = Some(reserve(&mut textures, preferred)?)
                }
                TypeInner::Sampler { .. } => {
                    target.sampler = Some(msl::BindSamplerTarget::Resource(reserve(
                        &mut samplers,
                        preferred,
                    )?))
                }
                _ => {
                    target.buffer = Some(reserve(&mut buffers, preferred)?);
                    target.mutable = matches!(var.space, AddressSpace::Storage { access } if access.contains(StorageAccess::STORE));
                }
            }
            map.resources.insert(binding, target);
        }
        options.per_entry_point_map.insert(entry.name.clone(), map);
    }
    let (output, translation) = msl::write_string(module, info, &options, &Default::default())?;
    for (ep, name) in module
        .entry_points
        .iter()
        .zip(translation.entry_point_names)
    {
        let name = name?;
        if let Some(p) = plan.as_mut() {
            if ep.stage == naga::ShaderStage::Compute {
                for k in &mut p.kernels {
                    if k["entry"] == ep.name {
                        k["metal"] = serde_json::json!(name)
                    }
                }
            } else if name != ep.name {
                return Err(
                    format!("Metal renamed required entry point {} to {name}", ep.name).into(),
                );
            }
        }
    }
    Ok(output)
}

fn spirv(module: &Module, info: &ModuleInfo, plan: Option<&layer::Plan>) -> Result<Vec<u32>> {
    let mut options = spv::Options {
        lang_version: (1, 3),
        fake_missing_bindings: false,
        bounds_check_policies: bounds(),
        ..Default::default()
    };
    for (_, var) in module.global_variables.iter() {
        if let Some(binding) = var.binding {
            options.binding_map.insert(
                binding,
                spv::BindingInfo {
                    descriptor_set: if plan.is_some() { 0 } else { binding.group },
                    binding: plan.map_or(binding.binding, |p| p.slots[&binding].0),
                    ..Default::default()
                },
            );
        }
    }
    vulkan::interface(spv::write_vec(module, info, &options, None)?)
}

fn constants(text: &str) -> Result<PipelineConstants> {
    let mut values = PipelineConstants::default();
    if text.is_empty() {
        return Ok(values);
    }
    for item in text.split(',') {
        let (name, value) = item
            .split_once('=')
            .ok_or("expected KEY=VALUE in --constants")?;
        let name = name.trim();
        let number = match value.trim() {
            "true" => 1.0,
            "false" => 0.0,
            s => s.parse::<f64>()?,
        };
        if !number.is_finite()
            || name.is_empty()
            || values.insert(name.to_owned(), number).is_some()
        {
            return Err(format!("invalid or duplicate override '{name}'").into());
        }
    }
    Ok(values)
}

fn run() -> Result<()> {
    let mut args = env::args().skip(1);
    let target = args.next().ok_or("expected metal, spv or both")?;
    if target == "view" {
        return view::compile(&args.next().ok_or("expected MUDX path")?);
    }
    let lines: u32 = args.next().ok_or("expected layer line count")?.parse()?;
    let entry = args.next().unwrap_or_default();
    let capabilities = match target.as_str() {
        "metal" => msl::supported_capabilities(),
        "spv" => spv::supported_capabilities(),
        "both" => msl::supported_capabilities() & spv::supported_capabilities(),
        _ => return Err("expected metal, spv or both".into()),
    };
    let mut source = String::new();
    io::stdin().read_to_string(&mut source)?;
    let (config, source) = if lines > 0 {
        let (req, wgsl) = source
            .split_once('\n')
            .ok_or("missing layer configuration")?;
        (serde_json::from_str::<serde_json::Value>(req)?, wgsl)
    } else {
        (serde_json::Value::Null, source.as_str())
    };
    let values = constants(&args.next().unwrap_or_default())?;
    let mut module =
        naga::front::wgsl::parse_str(source).map_err(|e| located(e.location(source), &e))?;
    let system = if lines > 0 {
        Some(check_layer(&mut module, source, lines)?)
    } else {
        None
    };
    if module.entry_points.is_empty() {
        return Err("no shader entry point".into());
    }
    let info = Validator::new(ValidationFlags::all(), capabilities)
        .validate(&module)
        .map_err(|e| located(e.location(source), &e))?;
    let selected = if entry.is_empty() {
        None
    } else {
        let ep = module
            .entry_points
            .iter()
            .find(|ep| ep.name == entry)
            .ok_or_else(|| format!("no entry point named '{entry}'"))?;
        Some((ep.stage, ep.name.as_str()))
    };
    let (module, info) = process_overrides(&module, &info, selected, &values)?;
    let mut plan = if let Some(group) = system {
        Some(layer::Plan::link(&module, &info, &config, group)?)
    } else {
        None
    };
    let code = if target != "spv" {
        metal(&module, &info, plan.as_mut())?
    } else {
        String::new()
    };
    let words = if target != "metal" {
        spirv(&module, &info, plan.as_ref())?
    } else {
        Vec::new()
    };
    let mut out = io::BufWriter::new(io::stdout().lock());
    for word in words {
        write!(out, "{word:08x}")?;
    }
    writeln!(out)?;
    if let Some(p) = plan {
        writeln!(out, "{}", p.json())?;
    }
    out.write_all(code.as_bytes())?;
    out.flush()?;
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
