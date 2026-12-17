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
}
@group(0) @binding(0) var<storage, read> u: MUD;
"#;
const SUFFIX: &str = r#"
@vertex fn mudVertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(select(-1., 3., i == 1u), select(-1., 3., i == 2u), 0., 1.);
}
@fragment fn mudFragment(@builtin(position) p: vec4f) -> @location(0) vec4f {
    let c = saturate(mud(p.xy / u.resolution));
    return vec4f(c.rgb * c.a, c.a);
}
"#;

pub(super) fn compile(path: &Path, source: &str) -> Result<(String, String, String)> {
    let at = Cursor::new(path, source);
    let web = format!("{PREFIX}{source}{SUFFIX}");
    let diagnostic = |location: Option<naga::SourceLocation>, reason: String| {
        let offset = location.map_or(0, |pos| pos.offset as usize);
        let pos = offset.saturating_sub(PREFIX.len());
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
            != 1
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
    options
        .per_entry_point_map
        .entry("mudFragment".into())
        .or_default()
        .resources
        .insert(
            naga::ResourceBinding {
                group: 0,
                binding: 0,
            },
            msl::BindTarget {
                buffer: Some(0),
                ..Default::default()
            },
        );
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
    vk.binding_map.insert(
        naga::ResourceBinding {
            group: 0,
            binding: 0,
        },
        spv::BindingInfo {
            descriptor_set: 0,
            binding: 0,
            binding_array_size: None,
            external_texture: false,
        },
    );
    let words = spv::write_vec(&module, &info, &vk, None)
        .map_err(|e| at.error(format!("WGSL to SPIR-V: {e}")))?;
    let mut spirv = String::with_capacity(words.len() * 8);
    for word in words {
        write!(spirv, "{word:08x}").unwrap();
    }
    Ok((format!("{MSL_HEADER}{metal}"), web, spirv))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translate_with_analyzer_buffer() {
        let (metal, web, spirv) = compile(Path::new("ok.wgsl"), "fn mud(uv: vec2f) -> vec4f { return vec4f(uv, u.params[0] + u.output[u32(uv.x * 2048.)], 1.); }").unwrap();
        assert!(spirv.starts_with("0723020300010000"));
        assert!(metal.starts_with(MSL_HEADER));
        assert!(metal.contains("[[buffer(0)]]"));
        assert!(web.contains("@fragment fn mudFragment"));
    }

    #[test]
    fn report_lines_in_the_authored_source() {
        let error = compile(
            Path::new("bad.wgsl"),
            "fn mud(uv: vec2f) -> vec4f {\n return unknown;\n}",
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
            assert!(compile(Path::new("bad.wgsl"), text).is_err(), "{text}");
        }
    }
}
