//! Shared DSP vocabulary. The compiler consumes signatures, the editor also
//! uses availability and the CLI exposes the same records without a project.
use serde::Serialize;
use std::{collections::BTreeMap, sync::LazyLock};

#[derive(Serialize)]
pub struct Parameter {
    pub name: &'static str,
    pub unit: Option<&'static str>,
    pub optional: bool,
}

#[derive(Serialize)]
pub struct Entry {
    pub name: &'static str,
    pub family: &'static str,
    pub contexts: Vec<&'static str>,
    pub signature: &'static str,
    pub example: &'static str,
    pub description: &'static str,
    pub parameters: Vec<Parameter>,
    pub result: Option<&'static str>,
}

impl Entry {
    pub fn available(&self, context: &str) -> bool {
        self.contexts.contains(&context)
    }
    pub fn callable(&self) -> bool {
        self.family != "operator" && self.signature.contains('(')
    }
    pub fn bin_only(&self) -> bool {
        self.available("spectral") && !self.available("process") && !self.available("plugin")
    }
    pub fn execution(&self) -> &'static str {
        if self.name == "|>" {
            return "Same calls and evaluation order as nested functions. See mud search --docs Pipes.";
        }
        if self.available("measure") {
            return "Offline only. Run a measure block with mud analyze Checks.mud. See mud search --docs \"Measurement plans\".";
        }
        match self.name {
            "spectral" => {
                "Each call owns a stereo FFT and history. Reuse a let for multiple consumers. Inspect the selected hop and latency with mud explain."
            }
            "spread" => {
                "Distributes transform work over samples when the hop is at least 8 samples. Enabled automatically when the largest declared FFT is at least 2048. Check the selected path with mud explain."
            }
            "overlap" => {
                "At a fixed FFT size, doubling overlap doubles the hop rate and the number of bin visits per second."
            }
            "samplerate" => {
                "Host rate times oversampling. For per-hop time constants use hop in ms instead."
            }
            "process" => {
                "One pass per internal frame. Independent per-channel expressions run for each channel."
            }
            "state" | "fn" => {
                "Persistent state is private to each call site and channel, and to each bin in spectral code."
            }
            "select" => {
                "Both arms are evaluated. Move shared work into a let. A condition alone does not guarantee a CPU saving."
            }
            "fftSize" | "hop" | "resolution" | "hopSamples" => {
                "The grid is constant for a given transform setting. Use it to prepare coefficients outside the bin loop."
            }
            "lowpass" | "highpass" | "bandpass" | "envelope" | "compressorGain" => {
                "Per-channel history at each call. Independent control coefficients can run outside the channel loop."
            }
            "phasor" | "saw" | "square" => {
                "Phase advances per internal frame, separately per channel for channel-dependent rates."
            }
            "param" | "smooth" => {
                "A moving ramp updates at the internal sample rate. Spectral processing captures controls at each hop."
            }
            "buffer" | "read" | "write" => {
                "A private ring per channel. Write exactly once per sample."
            }
            "for" => "Expanded at compile time. Each iteration adds its own work and state.",
            "oversample" => {
                "Multiplies the internal frame rate. Check the live and offline settings separately."
            }
            _ if self.bin_only() => {
                "Per bin at each hop. Channel-dependent operations can require separate work on the two channels."
            }
            _ if self.family == "builtin" || self.name == "nearestNote" => {
                "Follows the fastest operand. A bin-dependent argument moves the calculation into the bin loop."
            }
            _ if self.available("process") => {
                "Depends on the enclosing processor and inputs. Use mud explain for the compiled schedule."
            }
            _ => "Part of the plugin declaration or type system.",
        }
    }
}

// Optional parameters use square brackets in the displayed signature.
fn parse(line: &'static str) -> Entry {
    let [name, family, contexts, signature, example, description]: [&str; 6] = line
        .split('\t')
        .collect::<Vec<_>>()
        .try_into()
        .expect("language.tsv columns");
    let mut parameters = Vec::new();
    let result = if family == "operator" {
        None
    } else if let Some((_, args)) = signature.split_once('(') {
        let (args, suffix) = args.split_once(')').expect("closed signature");
        let mut optional = false;
        for arg in args.split(',') {
            let arg = arg.trim();
            optional |= arg.starts_with('[');
            let label = arg.trim_matches(['[', ']', ' ']);
            if !label.is_empty() {
                let (name, unit) = label
                    .split_once(": ")
                    .map_or((label, None), |(k, v)| (k, Some(v)));
                parameters.push(Parameter {
                    name,
                    unit,
                    optional,
                });
            }
            optional |= arg.contains('[');
            if arg.ends_with(']') {
                optional = false;
            }
        }
        suffix.strip_prefix(" -> ")
    } else {
        signature.split_once(": ").map(|(_, unit)| unit)
    };
    Entry {
        name,
        family,
        contexts: contexts.split_ascii_whitespace().collect(),
        signature,
        example,
        description,
        parameters,
        result,
    }
}

pub static ENTRIES: LazyLock<BTreeMap<&str, Entry>> =
    LazyLock::new(|| table(include_str!("language.tsv")));
pub static MEASUREMENTS: LazyLock<BTreeMap<&str, Entry>> =
    LazyLock::new(|| table(include_str!("measurement.tsv")));

fn table(source: &'static str) -> BTreeMap<&'static str, Entry> {
    let mut map = BTreeMap::new();
    for line in source.lines().filter(|l| !l.starts_with('#')) {
        let e = parse(line);
        assert!(map.insert(e.name, e).is_none(), "duplicate language entry");
    }
    map
}

pub fn lookup(name: &str) -> Option<&'static Entry> {
    ENTRIES.get(name)
}

// Bounded edit distance for identifiers, including adjacent transpositions.
// Don't guess when the best correction is ambiguous.
pub fn suggestion<'a>(name: &str, candidates: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    if name.len() > 64 || !name.is_ascii() {
        return None;
    }
    let mut best = if name.len() < 6 { 1 } else { 2 };
    let mut found = None;
    let mut tied = false;
    for candidate in candidates {
        if candidate.len().abs_diff(name.len()) > best || candidate == name {
            continue;
        }
        if candidate.eq_ignore_ascii_case(name) {
            return Some(candidate);
        }
        let mut prev: Vec<_> = (0..=name.len()).collect();
        let mut old = prev.clone();
        let mut next = prev.clone();
        for (i, b) in candidate.bytes().enumerate() {
            next[0] = i + 1;
            for (j, a) in name.bytes().enumerate() {
                next[j + 1] = (prev[j] + usize::from(a != b)).min(1 + prev[j + 1].min(next[j]));
                if i > 0 && j > 0 && a == candidate.as_bytes()[i - 1] && b == name.as_bytes()[j - 1]
                {
                    next[j + 1] = next[j + 1].min(old[j - 1] + 1);
                }
            }
            std::mem::swap(&mut old, &mut prev);
            std::mem::swap(&mut prev, &mut next);
        }
        let distance = prev[name.len()];
        if distance <= best {
            tied = distance == best && found.is_some_and(|s| s != candidate);
            found = Some(candidate);
            best = distance;
        }
    }
    found.filter(|_| !tied)
}
