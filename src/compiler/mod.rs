//! MUD's compiler. The parser produces declarations with source spans. Lowering
//! resolves names and dimensions before emitting a closed set of DSP operations.
//! No part of the generated C++ is copied from the user's source text.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;

mod analysis;
mod ast;
mod emit;
mod impulse;
mod instances;
mod ir;
mod lexer;
mod lower;
mod model;
pub use model::ModelInfo;
mod parser;
mod schedule;
mod stages;
pub use schedule::explain;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Choice {
    pub label: String,
    pub value: f32,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ParamMapping {
    pub logarithmic: bool,
    pub step: f32,
    pub version: u16,
}
impl ParamMapping {
    fn is_default(&self) -> bool {
        self == &Self::default()
    }
}
impl Default for ParamMapping {
    fn default() -> Self {
        Self {
            logarithmic: false,
            step: 0.,
            version: 1,
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Param {
    #[serde(flatten, skip_serializing_if = "ParamMapping::is_default")]
    pub mapping: ParamMapping,
    /// Stable automation and preset identifier.
    pub id: String,
    /// Optional host-facing name. Without it hosts display the identifier.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub unit: String,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    pub smooth_ms: f32,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<Choice>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum QualityValue {
    Fixed(usize),
    Param(String),
}
#[derive(Debug, Clone, Serialize)]
pub struct StageInfo {
    pub name: String,
    pub fft_size: usize,
    pub overlap: usize,
    pub hop_samples: usize,
    pub output: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fft_param: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overlap_param: Option<String>,
    pub latency_samples: usize,
    pub spread: bool,
    /// The kernel can share a proven symmetric mask across stereo lanes.
    pub linked_mask: bool,
}

/// Latency in host frames. Only the spectral part scales with sample rate.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Timing {
    fixed: usize,
    spectral: usize,
    max_expansion: usize,
}
impl Timing {
    pub fn expansion(self, rate: u32) -> usize {
        let scale = if rate > 100000 {
            4
        } else if rate > 50000 {
            2
        } else {
            1
        };
        scale.min(self.max_expansion)
    }
    pub fn at(self, rate: u32) -> usize {
        self.fixed + self.spectral * self.expansion(rate)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Compiled {
    #[serde(skip)]
    pub entry: Option<PathBuf>,
    #[serde(skip)]
    pub header: String,
    /// The processing body can read the opposite input channel, directly
    /// or through a reachable spectral helper. Used to select test stimuli.
    #[serde(skip)]
    pub reads_other: bool,
    #[serde(skip)]
    pub independent_channels: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub sidechain: bool,
    pub sidechains: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stems: Vec<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub midi: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub midi_output: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub sample: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub sample_bank: bool,
    pub name: String,
    pub code: String,
    pub params: Vec<Param>,
    pub observations: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<ModelInfo>,
    #[serde(skip)]
    pub impulses: Vec<PathBuf>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub analysis: std::collections::BTreeMap<String, analysis::Binding>,
    #[serde(skip)]
    pub scene: Option<serde_json::Value>,
    #[serde(skip)]
    pub view_dependencies: Vec<PathBuf>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub scripts: Vec<PathBuf>,
    pub view: Option<PathBuf>,
    pub tail_seconds: f64,
    pub latency_samples: usize,
    pub timing: Timing,
    pub oversample: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub oversample_param: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub oversample_offline: Option<usize>,
    pub fft_size: usize,
    /// One record per active call in evaluation order, including repeated calls.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub spectral_stages: Vec<StageInfo>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub offline_quality: std::collections::BTreeMap<String, QualityValue>,
    pub symbols: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Diagnostic {
    pub code: String,
    pub message: String,
    pub file: String,
    pub line: usize,
    pub column: usize,
    /// One-based, exclusive end of the token when its width is known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_column: Option<usize>,
    #[serde(flatten)]
    pub advice: Option<Box<Advice>>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Advice {
    pub fix_hint: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
}
impl Diagnostic {
    fn advise(mut self, fix_hint: String, replacement: Option<&str>) -> Self {
        self.advice = Some(Box::new(Advice {
            fix_hint,
            suggestion: replacement.map(str::to_owned),
        }));
        self
    }
    pub fn hint(&self) -> Option<&str> {
        if let Some(a) = &self.advice {
            return Some(&a.fix_hint);
        }
        include_str!("../diagnostics.tsv").lines().find_map(|line| {
            let (codes, record) = line.split_once('\t')?;
            codes
                .split_ascii_whitespace()
                .any(|c| c == self.code)
                .then(|| record.split_once('\t').unwrap().1)
        })
    }
}
impl std::fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}:{}:{} [{}] {}",
            self.file, self.line, self.column, self.code, self.message
        )
    }
}
impl std::error::Error for Diagnostic {}

type Result<T> = std::result::Result<T, Diagnostic>;

#[derive(Debug, Clone)]
struct Span {
    file: Arc<str>,
    line: usize,
    column: usize,
    start: usize,
    end: usize,
}
impl Span {
    fn initial(file: &Path) -> Self {
        Self {
            file: file.to_string_lossy().as_ref().into(),
            line: 1,
            column: 1,
            start: 0,
            end: 0,
        }
    }
    fn error(&self, code: &str, message: impl Into<String>) -> Diagnostic {
        Diagnostic {
            code: code.into(),
            message: message.into(),
            file: self.file.to_string(),
            line: self.line,
            column: self.column,
            end_column: None,
            advice: None,
        }
    }
}

/// Compile a plugin, resolving fragments and view paths relative to their owner.
pub fn compile(path: &Path) -> Result<Compiled> {
    let mut program = finish(parser::file(path)?)?;
    program.entry = Some(path.to_owned());
    Ok(program)
}

/// Check entry points together before packaging. AU subtypes and VST3
/// classes distinguish case, but their shared macOS bundle ID does not.
/// Only keep the identity table alive as each processor passes through.
pub fn check_collection<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Result<()> {
    let mut seen = std::collections::BTreeMap::new();
    for path in paths {
        let ast = parser::file(path)?;
        let mut ir = lower::lower(&ast)?;
        analysis::link(&ast, &mut ir)?;
        let code = &ast.code.text;
        if let Some(first) = seen.insert(code.to_ascii_lowercase(), path) {
            return Err(ast.code.span.error(
                "PLUGIN_CONFLICT",
                format!("plugin code {code} conflicts with {} (bundle IDs ignore case). Give a new effect its own code. Keep published IDs stable.", first.display()),
            ));
        }
    }
    Ok(())
}

/// Hermetic equivalent to compile. Includes and external views require a path.
pub fn compile_str(source: &str) -> Result<Compiled> {
    finish(parser::memory(source)?)
}

/// Compile a file whose unsaved contents replace its on-disk text.
pub fn compile_overlay(path: &Path, source: &str) -> Result<Compiled> {
    let path = path
        .canonicalize()
        .or_else(|_| std::path::absolute(path))
        .map_err(|e| Span::initial(path).error("IO", e.to_string()))?;
    compile_overlays(
        &path,
        &std::collections::HashMap::from([(path.clone(), source.to_owned())]),
    )
}

/// Resolve canonical file paths against the editor's unsaved buffers first.
pub fn compile_overlays(
    path: &Path,
    overlays: &std::collections::HashMap<PathBuf, String>,
) -> Result<Compiled> {
    finish(parser::overlays(path, overlays)?)
}

fn finish(ast: ast::Plugin) -> Result<Compiled> {
    finish_with(ast, None)
}
fn finish_with(
    ast: ast::Plugin,
    schedule: Option<&mut Vec<serde_json::Value>>,
) -> Result<Compiled> {
    let mut ir = lower::lower(&ast)?;
    let plan = analysis::link(&ast, &mut ir)?;
    if let Some(out) = schedule {
        schedule::collect(&ir, out);
    }
    let stage_info = |name: &str, kernel: &ir::Program| {
        let window = kernel.spectrum.as_ref().unwrap();
        StageInfo {
            name: name.to_owned(),
            fft_size: kernel.fft_size,
            fft_param: window.size.index.map(|i| ir.params[i].id.clone()),
            overlap: window.overlap.default,
            overlap_param: window.overlap.index.map(|i| ir.params[i].id.clone()),
            hop_samples: kernel.fft_size / window.overlap.default,
            output: match window.output {
                ir::SpectralOutput::Mask => "mask",
                ir::SpectralOutput::Complex => "complex",
                ir::SpectralOutput::Bells => "bellGain",
            },
            latency_samples: kernel.window_delay(),
            spread: kernel.spread,
            linked_mask: emit::linked_mask(kernel),
        }
    };
    let spectral_stages: Vec<_> = if ir.spectrum.is_some() {
        vec![stage_info("spectral", &ir)]
    } else {
        ir.stage_calls
            .iter()
            .map(|&i| {
                let stage = &ir.stages[i];
                stage_info(&stage.name, &stage.kernel)
            })
            .collect()
    };
    let offline_quality = ir
        .settings
        .iter()
        .filter_map(|(&i, &v)| {
            Some((
                ir.params[i].id.clone(),
                match v? {
                    ir::Bounce::Fixed(value) => QualityValue::Fixed(value),
                    ir::Bounce::Param(j) => QualityValue::Param(ir.params[j].id.clone()),
                },
            ))
        })
        .collect();
    Ok(Compiled {
        entry: None,
        header: emit::kernel(&ir),
        reads_other: ir.reads_other,
        independent_channels: ir.independent_channels(),
        sidechain: ir.sidechains > 0,
        sidechains: ir.sidechains,
        stems: ir
            .stems
            .iter()
            .map(|&i| ir.observations[i].clone())
            .collect(),
        midi: ir.midi,
        midi_output: ir.sends > 0,
        sample: ir.uses_sample(),
        sample_bank: ir.uses_bank(),
        name: ast.name.text,
        code: ast.code.text,
        latency_samples: ir.latency_samples(),
        timing: Timing {
            fixed: ir.fixed_latency(),
            spectral: ir.window_delay() + ir.path_latency,
            max_expansion: ir.expansion_limit(),
        },
        oversample: ir.oversample,
        oversample_param: ir.selector.map(|i| ir.params[i].id.clone()),
        oversample_offline: ir.selector.and_then(|i| match ir.settings[&i] {
            Some(ir::Bounce::Fixed(f)) => Some(f),
            _ => None,
        }),
        offline_quality,
        fft_size: spectral_stages
            .iter()
            .map(|stage| stage.fft_size)
            .max()
            .unwrap_or(ir.fft_size),
        spectral_stages,
        params: ir.params,
        observations: ir.observations,
        impulses: ir.impulses.iter().map(|ir| ir.path.clone()).collect(),
        models: ir.models.iter().map(|m| m.info.clone()).collect(),
        scripts: ast.scripts,
        analysis: plan.bindings,
        scene: plan.scene,
        view_dependencies: plan.dependencies,
        view: ast.view,
        tail_seconds: ast.tail_seconds.unwrap_or_default(),
        symbols: serde_json::Value::Array(ir.symbols),
    })
}

#[cfg(test)]
mod tests;
