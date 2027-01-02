//! Build-time WGSL shader bridge.
//! WGSL comes in on stdin. stdout is a line of SPIR-V
//! words in the editor's hex format, optional layer JSON, then Metal source.
//! Either part may be empty. No intermediate files or runtime shader tools.
mod layer;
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
    fmt::Write as _,
    fs,
    io::{self, Read, Write},
    process::ExitCode,
    sync::atomic::{AtomicUsize, Ordering},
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

struct CompileOutput {
    metal: String,
    words: Vec<u32>,
    plan_json: Option<String>,
}

fn compile_one(
    target: &str,
    lines: u32,
    entry: &str,
    constants_str: &str,
    config: &serde_json::Value,
    source: &str,
) -> Result<CompileOutput> {
    let capabilities = match target {
        "metal" => msl::supported_capabilities(),
        "spv" => spv::supported_capabilities(),
        "both" => msl::supported_capabilities() & spv::supported_capabilities(),
        _ => return Err("expected metal, spv or both".into()),
    };
    let values = constants(constants_str)?;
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
        Some(layer::Plan::link(&module, &info, config, group)?)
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
    let plan_json = plan.map(|p| p.json().to_string());
    Ok(CompileOutput {
        metal: code,
        words,
        plan_json,
    })
}

fn words_to_hex(words: &[u32]) -> String {
    let mut hex = String::with_capacity(words.len() * 8);
    for word in words {
        let _ = write!(hex, "{word:08x}");
    }
    hex
}

fn words_to_spv_bytes(words: &[u32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(words.len() * 4);
    for word in words {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    bytes
}

struct BatchJob {
    target: String,
    lines: u32,
    entry: String,
    constants: String,
    request: Option<String>,
    source: Option<String>,
    source_path: Option<String>,
    metal_out: Option<String>,
    spv_out: Option<String>,
}

fn opt_non_empty_str(obj: &serde_json::Map<String, serde_json::Value>, key: &str) -> Result<Option<String>> {
    match obj.get(key) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(s)) => {
            if s.is_empty() {
                Ok(None)
            } else {
                Ok(Some(s.clone()))
            }
        }
        Some(_) => Err(format!("batch job field '{key}' must be a string").into()),
    }
}

fn opt_str(obj: &serde_json::Map<String, serde_json::Value>, key: &str) -> Result<Option<String>> {
    match obj.get(key) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(format!("batch job field '{key}' must be a string").into()),
    }
}

fn parse_batch_jobs(input: &str) -> Result<Vec<BatchJob>> {
    let root: serde_json::Value = serde_json::from_str(input)?;
    let arr = root
        .as_array()
        .ok_or("batch input must be a JSON array of jobs")?;
    let mut jobs = Vec::with_capacity(arr.len());
    for item in arr {
        let obj = item
            .as_object()
            .ok_or("each batch job must be a JSON object")?;
        let target = obj
            .get("target")
            .and_then(|v| v.as_str())
            .ok_or("batch job missing string field 'target'")?
            .to_owned();
        let lines = match obj.get("lines") {
            None | Some(serde_json::Value::Null) => 0,
            Some(v) => u32::try_from(v.as_u64().ok_or("batch job 'lines' must be u32")?)?,
        };
        let entry = opt_str(obj, "entry")?.unwrap_or_default();
        let constants = opt_str(obj, "constants")?.unwrap_or_default();
        let request = opt_non_empty_str(obj, "request")?;
        let source = opt_str(obj, "source")?;
        let source_path = opt_non_empty_str(obj, "source_path")?;
        let metal_out = opt_non_empty_str(obj, "metal_out")?;
        let spv_out = opt_non_empty_str(obj, "spv_out")?;
        jobs.push(BatchJob {
            target,
            lines,
            entry,
            constants,
            request,
            source,
            source_path,
            metal_out,
            spv_out,
        });
    }
    Ok(jobs)
}

fn execute_batch_job(job: &BatchJob) -> serde_json::Value {
    let run_job = || -> Result<(String, String, String)> {
        let owned_source;
        let source: &str = match (&job.source, &job.source_path) {
            (Some(s), None) => s.as_str(),
            (None, Some(path)) => {
                owned_source = fs::read_to_string(path)
                    .map_err(|e| format!("cannot read '{path}': {e}"))?;
                owned_source.as_str()
            }
            (Some(_), Some(_)) => {
                return Err("batch job must set either 'source' or 'source_path', not both".into());
            }
            (None, None) => return Err("batch job missing 'source' or 'source_path'".into()),
        };
        let config = if job.lines > 0 {
            let req = job
                .request
                .as_deref()
                .ok_or("missing layer configuration")?;
            serde_json::from_str::<serde_json::Value>(req)?
        } else {
            serde_json::Value::Null
        };
        let out = compile_one(
            &job.target,
            job.lines,
            &job.entry,
            &job.constants,
            &config,
            source,
        )?;
        let metal_str = if let Some(path) = &job.metal_out {
            fs::write(path, out.metal.as_bytes())
                .map_err(|e| format!("cannot write '{path}': {e}"))?;
            String::new()
        } else {
            out.metal
        };
        let spirv_str = if let Some(path) = &job.spv_out {
            fs::write(path, words_to_spv_bytes(&out.words))
                .map_err(|e| format!("cannot write '{path}': {e}"))?;
            String::new()
        } else {
            words_to_hex(&out.words)
        };
        let gpu_str = out.plan_json.unwrap_or_else(|| "{}".to_owned());
        Ok((metal_str, spirv_str, gpu_str))
    };
    match run_job() {
        Ok((metal, spirv, gpu)) => serde_json::json!({
            "ok": true,
            "metal": metal,
            "spirv": spirv,
            "gpu": gpu,
            "error": "",
        }),
        Err(e) => serde_json::json!({
            "ok": false,
            "metal": "",
            "spirv": "",
            "gpu": "",
            "error": e.to_string(),
        }),
    }
}

fn execute_batch(jobs: &[BatchJob]) -> Vec<serde_json::Value> {
    if jobs.len() <= 1 {
        return jobs.iter().map(execute_batch_job).collect();
    }
    let workers = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .min(jobs.len());
    if workers <= 1 {
        return jobs.iter().map(execute_batch_job).collect();
    }
    let next = AtomicUsize::new(0);
    let slots: Vec<std::sync::Mutex<Option<serde_json::Value>>> =
        (0..jobs.len()).map(|_| std::sync::Mutex::new(None)).collect();
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let idx = next.fetch_add(1, Ordering::Relaxed);
                    if idx >= jobs.len() {
                        break;
                    }
                    let res = execute_batch_job(&jobs[idx]);
                    *slots[idx].lock().unwrap() = Some(res);
                }
            });
        }
    });
    slots
        .into_iter()
        .map(|slot| slot.into_inner().unwrap().unwrap())
        .collect()
}

fn run_batch() -> Result<bool> {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    let jobs = parse_batch_jobs(&input)?;
    let results = execute_batch(&jobs);
    let mut all_ok = true;
    for res in &results {
        if !res["ok"].as_bool().unwrap_or(false) {
            all_ok = false;
            if let Some(err) = res["error"].as_str() {
                eprintln!("{err}");
            }
        }
    }
    let mut out = io::BufWriter::new(io::stdout().lock());
    serde_json::to_writer(&mut out, &results)?;
    writeln!(out)?;
    out.flush()?;
    Ok(all_ok)
}

fn run() -> Result<bool> {
    let mut args = env::args().skip(1);
    let target = args.next().ok_or("expected metal, spv, both or batch")?;
    if target == "batch" {
        return run_batch();
    }
    let lines: u32 = args.next().ok_or("expected layer line count")?.parse()?;
    let entry = args.next().unwrap_or_default();
    let constants_str = args.next().unwrap_or_default();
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
    let compiled = compile_one(&target, lines, &entry, &constants_str, &config, source)?;
    let mut out = io::BufWriter::new(io::stdout().lock());
    out.write_all(words_to_hex(&compiled.words).as_bytes())?;
    writeln!(out)?;
    if let Some(json) = compiled.plan_json {
        writeln!(out, "{json}")?;
    }
    out.write_all(compiled.metal.as_bytes())?;
    out.flush()?;
    Ok(true)
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_COMPUTE: &str = r#"
@group(0) @binding(0) var<storage, read_write> out: array<u32>;
@compute @workgroup_size(1)
fn main() {
    out[0] = 42u;
}
"#;

    const SAMPLE_LAYER: &str = r#"fn mud(uv: vec2f) -> vec4f {
    return vec4f(uv.x, uv.y, u.rms, 1.0);
}

struct MUD {
    resolution: vec2f,
    time: f32, rate: f32,
    paramCount: u32, live: u32,
    rms: f32, peak: f32, correlation: f32, monoLoss: f32, peakHz: f32,
    params: array<f32, 256>,
    input: array<f32, 2049>,
    output: array<f32, 2049>,
    delta: array<f32, 2049>,
    custom: array<f32, 64>,
}
@group(0) @binding(0) var<storage, read> u: MUD;

@vertex fn mudVertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(select(-1., 3., i == 1u), select(-1., 3., i == 2u), 0., 1.);
}
fn mudPixel(pixel: vec2f) -> vec4f {
    let c = saturate(mud(pixel / u.resolution));
    return vec4f(c.rgb * c.a, c.a);
}
@fragment fn mudFragment(@builtin(position) p: vec4f) -> @location(0) vec4f {
    return mudPixel(p.xy);
}
"#;

    #[test]
    fn batch_matches_single_compile_for_standalone_and_layer() {
        let single_compute =
            compile_one("both", 0, "", "", &serde_json::Value::Null, SAMPLE_COMPUTE).unwrap();
        let layer_cfg = serde_json::json!({"params": ["gain"], "args": []});
        let single_layer = compile_one("both", 3, "", "", &layer_cfg, SAMPLE_LAYER).unwrap();

        let jobs = parse_batch_jobs(
            &serde_json::json!([
                {
                    "target": "both",
                    "lines": 0,
                    "source": SAMPLE_COMPUTE,
                },
                {
                    "target": "both",
                    "lines": 3,
                    "request": layer_cfg.to_string(),
                    "source": SAMPLE_LAYER,
                },
            ])
            .to_string(),
        )
        .unwrap();

        let results = execute_batch(&jobs);
        assert_eq!(results.len(), 2);

        assert_eq!(results[0]["ok"], true);
        assert_eq!(results[0]["metal"], single_compute.metal);
        assert_eq!(results[0]["spirv"], words_to_hex(&single_compute.words));
        assert_eq!(results[0]["gpu"], "{}");

        assert_eq!(results[1]["ok"], true);
        assert_eq!(results[1]["metal"], single_layer.metal);
        assert_eq!(results[1]["spirv"], words_to_hex(&single_layer.words));
        assert_eq!(results[1]["gpu"], single_layer.plan_json.unwrap());
    }

    #[test]
    fn batch_writes_binary_spv_and_metal_files_identically() {
        let dir = env::temp_dir().join(format!("mud-naga-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let src_path = dir.join("compute.wgsl");
        let metal_path = dir.join("compute.metal");
        let spv_path = dir.join("compute.spv");
        fs::write(&src_path, SAMPLE_COMPUTE).unwrap();

        let single_metal =
            compile_one("metal", 0, "", "", &serde_json::Value::Null, SAMPLE_COMPUTE).unwrap();
        let single_spv =
            compile_one("spv", 0, "", "", &serde_json::Value::Null, SAMPLE_COMPUTE).unwrap();

        let jobs = parse_batch_jobs(
            &serde_json::json!([
                {
                    "target": "metal",
                    "source_path": src_path.to_str().unwrap(),
                    "metal_out": metal_path.to_str().unwrap(),
                },
                {
                    "target": "spv",
                    "source_path": src_path.to_str().unwrap(),
                    "spv_out": spv_path.to_str().unwrap(),
                },
            ])
            .to_string(),
        )
        .unwrap();

        let results = execute_batch(&jobs);
        assert_eq!(results[0]["ok"], true);
        assert_eq!(results[0]["metal"], "");
        assert_eq!(results[1]["ok"], true);
        assert_eq!(results[1]["spirv"], "");

        let written_metal = fs::read_to_string(&metal_path).unwrap();
        assert_eq!(written_metal, single_metal.metal);

        let written_spv = fs::read(&spv_path).unwrap();
        assert_eq!(written_spv, words_to_spv_bytes(&single_spv.words));
        // SPIR-V little-endian magic 0x07230203 -> [0x03, 0x02, 0x23, 0x07]
        assert_eq!(&written_spv[..4], &[0x03, 0x02, 0x23, 0x07]);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn batch_reports_per_item_errors_in_order() {
        let jobs = parse_batch_jobs(
            &serde_json::json!([
                { "target": "spv", "source": SAMPLE_COMPUTE },
                { "target": "spv", "source": "fn broken( { }" },
                { "target": "metal", "source": SAMPLE_COMPUTE },
            ])
            .to_string(),
        )
        .unwrap();

        let results = execute_batch(&jobs);
        assert_eq!(results.len(), 3);
        assert_eq!(results[0]["ok"], true);
        assert_eq!(results[1]["ok"], false);
        let err = results[1]["error"].as_str().unwrap();
        let fields: Vec<&str> = err.split('\t').collect();
        assert!(fields.len() >= 3, "expected line\\tcol\\tmsg, got: {err}");
        assert!(fields[0].parse::<u32>().is_ok());
        assert!(fields[1].parse::<u32>().is_ok());
        assert_eq!(results[2]["ok"], true);
    }
}
