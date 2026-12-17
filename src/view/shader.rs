//! One WGSL module for WebGPU and Metal. Keep the host buffer layout in
//! sync with ShaderData.hpp and ui/wgsl.js. Storage arrays use a four-byte
//! stride so no per-bin padding or repacking is needed.
use super::source::Cursor;
use anyhow::Result;
use naga::back::{msl, spv};
use naga::proc::{BoundsCheckPolicies, BoundsCheckPolicy};
use naga::valid::{Capabilities, ValidationFlags, Validator};
use std::fmt::Write;
use std::path::Path;

pub(super) const MSL_HEADER: &str = "// MUD WGSL v1\n";
const PREFIX: &str = r#"struct MUD {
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
"#;
const SAMPLER: &str = "@group(0) @binding(4) var mudSampler: sampler;\n";
const PASSES: &str = r#"
struct PassInfo { index: u32, count: u32, frame: u32, dt: f32 }
@group(0) @binding(1) var<uniform> passInfo: PassInfo;
@group(0) @binding(2) var mudHistory: texture_2d<f32>;
@group(0) @binding(3) var mudInput: texture_2d<f32>;
fn mudPrevious(uv: vec2f) -> vec4f {
    return textureSampleLevel(mudHistory, mudSampler, uv, 0.);
}
fn mudSource(uv: vec2f) -> vec4f {
    return textureSampleLevel(mudInput, mudSampler, uv, 0.);
}
"#;
const IMAGE: &str = r#"
@group(0) @binding(5) var mudAsset: texture_2d<f32>;
fn mudImage(uv: vec2f) -> vec4f {
    return textureSampleLevel(mudAsset, mudSampler, uv, 0.);
}
"#;
const SUFFIX: &str = r#"
@vertex fn mudVertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(select(-1., 3., i == 1u), select(-1., 3., i == 2u), 0., 1.);
}
fn mudPixel(pixel: vec2f) -> vec4f {
    let c = saturate(mud(pixel / u.resolution));
    return vec4f(c.rgb * c.a, c.a);
}
@fragment fn mudFragment(@builtin(position) p: vec4f) -> @location(0) vec4f {
"#;

// Only the display pass is antialiased. Intermediate textures can store
// signed simulation data and require one exact sample per texel.
fn fragment(samples: u32) -> &'static str {
    match samples {
        2 => {
            r#"    let a = vec2f(0.25, 0.25);
    return (mudPixel(p.xy + a) + mudPixel(p.xy - a)) * 0.5;
}"#
        }
        4 => {
            r#"    let a = vec2f(0.375, 0.125);
    let b = vec2f(-0.125, 0.375);
    return (mudPixel(p.xy + a) + mudPixel(p.xy - a)
          + mudPixel(p.xy + b) + mudPixel(p.xy - b)) * 0.25;
}"#
        }
        _ => "    return mudPixel(p.xy);\n}",
    }
}

pub(super) fn compile(
    path: &Path,
    source: &str,
    samples: u32,
    passes: u32,
    image: bool,
) -> Result<(String, String, String)> {
    let at = Cursor::new(path, source);
    let mut prefix = PREFIX.to_owned();
    let mut bindings = vec![0];
    if passes > 1 || image {
        prefix.push_str(SAMPLER);
        bindings.push(4);
    }
    if passes > 1 {
        prefix.push_str(PASSES);
        bindings.extend([1, 2, 3]);
    }
    if image {
        prefix.push_str(IMAGE);
        bindings.push(5);
    }
    let mut web = format!("{prefix}{source}{SUFFIX}");
    if passes > 1 {
        web.push_str(
            "    if (passInfo.index + 1u < passInfo.count) { return mud(p.xy / u.resolution); }\n",
        );
    }
    web.push_str(fragment(samples));
    let diagnostic = |location: Option<naga::SourceLocation>, reason: String| {
        let offset = location.map_or(0, |pos| pos.offset as usize);
        let pos = offset.saturating_sub(prefix.len());
        if pos > source.len() {
            return at.error(format!("expected fn mud(uv: vec2f) -> vec4f ({reason})"));
        }
        Cursor { pos, ..at }.error(format!("WGSL: {reason}"))
    };
    let module = naga::front::wgsl::parse_str(&web)
        .map_err(|e| diagnostic(e.location(&web), e.message().to_string()))?;
    if module.entry_points.len() != 2
        || module
            .global_variables
            .iter()
            .filter(|(_, v)| v.binding.is_some())
            .count()
            != bindings.len()
        || !module.overrides.is_empty()
    {
        return Err(at.error("WGSL layers cannot add entry points, bindings or overrides"));
    }
    let info = Validator::new(ValidationFlags::all(), Capabilities::empty())
        .validate(&module)
        .map_err(|e| diagnostic(e.location(&web), format!("{e:#}")))?;

    let mut options = msl::Options {
        lang_version: (2, 3),
        fake_missing_bindings: false,
        bounds_check_policies: BoundsCheckPolicies {
            index: BoundsCheckPolicy::Restrict,
            buffer: BoundsCheckPolicy::Restrict,
            ..Default::default()
        },
        ..Default::default()
    };
    let resources = &mut options
        .per_entry_point_map
        .entry("mudFragment".into())
        .or_default()
        .resources;
    for &binding in &bindings {
        let mut target = msl::BindTarget::default();
        match binding {
            0 | 1 => target.buffer = Some(binding as u8),
            4 => target.sampler = Some(msl::BindSamplerTarget::Resource(4)),
            _ => target.texture = Some(binding as u8),
        }
        resources.insert(naga::ResourceBinding { group: 0, binding }, target);
    }
    let (metal, translation) = msl::write_string(&module, &info, &options, &Default::default())
        .map_err(|e| at.error(format!("WGSL to Metal: {e}")))?;
    for (entry, result) in module
        .entry_points
        .iter()
        .zip(translation.entry_point_names)
    {
        let name = result.map_err(|e| at.error(format!("WGSL to Metal: {e}")))?;
        if name != entry.name {
            return Err(at.error(format!(
                "name collision with reserved WGSL entry {}",
                entry.name
            )));
        }
    }
    // One SPIR-V 1.0 module with both entry points. Encode 32-bit words
    // directly to keep the scene independent of the compiler CPU's endian.
    let mut vk = spv::Options {
        bounds_check_policies: options.bounds_check_policies,
        fake_missing_bindings: false,
        ..Default::default()
    };
    vk.flags.remove(spv::WriterFlags::DEBUG);
    for binding in bindings {
        vk.binding_map.insert(
            naga::ResourceBinding { group: 0, binding },
            spv::BindingInfo {
                descriptor_set: 0,
                binding,
                binding_array_size: None,
                external_texture: false,
            },
        );
    }
    let words = spv::write_vec(&module, &info, &vk, None)
        .map_err(|e| at.error(format!("WGSL to SPIR-V: {e}")))?;
    let mut spirv = String::with_capacity(words.len() * 8);
    for word in words {
        write!(spirv, "{word:08x}").unwrap();
    }
    let marker = if passes > 1 { "// MUD feedback\n" } else { "" };
    Ok((format!("{MSL_HEADER}{marker}{metal}"), web, spirv))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translate_with_analyzer_buffer() {
        let (metal, web, spirv) = compile(Path::new("ok.wgsl"), "fn mud(uv: vec2f) -> vec4f { return vec4f(uv, u.params[0] + u.output[u32(uv.x * 2048.)], 1.); }", 1, 1, false).unwrap();
        assert!(spirv.starts_with("0723020300010000"));
        assert!(metal.starts_with(MSL_HEADER));
        assert!(metal.contains("[[buffer(0)]]"));
        assert!(web.contains("@fragment fn mudFragment"));
    }

    #[test]
    fn translate_feedback_and_texture_variants() {
        let source = r#"fn mud(uv: vec2f) -> vec4f {
            if (passInfo.index == 0u) {
                return mudPrevious(uv) + vec4f(passInfo.dt, u.custom[63], 0., 1.);
            }
            return mudSource(uv) + mudImage(uv);
        }"#;
        let path = Path::new("feedback.wgsl");
        let (metal, web, _) = compile(path, source, 4, 3, true).unwrap();
        for binding in [
            "buffer(1)",
            "texture(2)",
            "texture(3)",
            "texture(5)",
            "sampler(4)",
        ] {
            assert!(metal.contains(binding), "{binding}");
        }
        assert!(web.contains("0.375"));
        assert!(compile(path, source, 1, 1, true).is_err());
        assert!(compile(path, source, 1, 2, false).is_err());
        let image = "fn mud(uv: vec2f) -> vec4f { return mudImage(uv); }";
        assert!(compile(path, image, 2, 1, true).is_ok());
        assert!(compile(path, image, 2, 1, false).is_err());
    }

    #[test]
    fn report_lines_in_the_authored_source() {
        let error = compile(
            Path::new("bad.wgsl"),
            "fn mud(uv: vec2f) -> vec4f {\n return unknown;\n}",
            1,
            1,
            false,
        )
        .unwrap_err();
        let diagnostic = error.downcast_ref::<crate::compiler::Diagnostic>().unwrap();
        assert_eq!(diagnostic.file, "bad.wgsl");
        assert_eq!(diagnostic.line, 2);
        assert!(diagnostic.message.contains("unknown"));
    }

    #[test]
    fn reject_invalid_contracts() {
        for text in [
            "",
            "fn mud() -> vec4f { return vec4f(); }",
            "@compute @workgroup_size(1) fn other() {} fn mud(uv: vec2f) -> vec4f { return vec4f(); }",
            "@group(1) @binding(0) var<storage> extra: f32; fn mud(uv: vec2f) -> vec4f { return vec4f(); }",
        ] {
            assert!(
                compile(Path::new("bad.wgsl"), text, 1, 1, false).is_err(),
                "{text}"
            );
        }
    }
}
