use super::*;

fn snippet(item: &mut Value, text: &str) {
    item["insertText"] = json!(text);
    item["insertTextFormat"] = json!(2);
}
fn pattern(pattern: &str, text: &str) -> bool {
    Regex::new(pattern).unwrap().is_match(text)
}

impl Project {
    pub fn complete(&self, d: &Doc, at: usize, snippets: bool) -> Value {
        let mut items = BTreeMap::<String, Value>::new();
        if at > 0
            && d.at(at - 1)
                .is_some_and(|i| d.token(i).starts_with("//") || d.token(i).starts_with('"'))
        {
            return json!([]);
        }
        let prefix = &d.text[..at];
        let line = prefix
            .rsplit([';', '{', '}'])
            .next()
            .unwrap_or_default()
            .trim_start();
        let suffix = &d.text[at..];
        let tail = suffix
            .trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '_')
            .trim_start();
        let scope = d.scope(at).filter(|&k| d.symbols[k].range.start < at);
        let current = scope.map(|k| &d.symbols[k]);
        let pure = current.is_some_and(|s| s.role == "fn");
        let spectral = current.is_some_and(|s| s.role == "spectral");
        let helper = pure && self.spectral();
        let inside = scope.is_some();
        let types = pattern(r":\s*\w*$", line);
        let param = types && line.starts_with("param ");
        let buffer = pattern(r"\b(read|write)\s*\(\s*\w*$", line);
        let has = |role: &str| self.items().any(|(_, s)| s.role == role);
        let global = |name: &str| {
            self.items()
                .any(|(doc, s)| !s.local() && doc.name(s) == name)
        };
        let os = has("oversample");
        let process = has("process");
        let bins = self.spectral();
        if !inside && pattern(r"^oversample\s+[0-9]*$", line) {
            let end = if tail.starts_with(';') { "" } else { ";" };
            return Value::Array([1,2,4,8,16,32].map(|n|json!({"label":n.to_string(),"kind":12,"insertText":format!("{n}{end}"),"detail":format!("Process at {n}× the host rate")})).to_vec());
        }
        if spectral {
            if pattern(r"\boverlap\s+\w*$", line) {
                return Value::Array(
                    [4, 8, 16]
                        .map(|n| json!({"label":n.to_string(),"kind":12}))
                        .to_vec(),
                );
            }
            if pattern(r"\boffline\s+\w*$", line) {
                return Value::Array(
                    self.items()
                        .filter(|(_, s)| s.role == "param" && s.header.contains("Choice"))
                        .map(|(doc, s)| json!({"label":doc.name(s),"kind":7}))
                        .collect(),
                );
            }
            if pattern(r"^spectral\s+(?:[a-zA-Z_]\w*\s+)?[0-9]*$", line) {
                return Value::Array([64,128,256,512,1024,2048,4096,8192].map(|n|json!({"label":n.to_string(),"kind":12,"sortText":format!("{n:04}"),"detail":format!("{} bins, {} samples per hop, {} samples of latency for resynthesis, zero for bellGain",n/2+1,n/4,n/2)})).to_vec());
            }
            if let Some(c) =
                Regex::new(r"^spectral\s+(?:[a-zA-Z_]\w*\s+)?(\d{2,4})\s+([A-Za-z_]*)$")
                    .unwrap()
                    .captures(line)
            {
                let n = c[1].parse::<usize>().unwrap();
                let mut picks = vec![];
                if "spread".starts_with(&c[2]) {
                    picks.push(json!({"label":"spread","kind":14,"detail":format!("{} samples of latency for resynthesis, zero for bellGain",n/2)}));
                }
                if c[2].is_empty() && !suffix.starts_with("spread") {
                    picks.push(json!({"label":"overlap","kind":14}));
                }
                return Value::Array(picks);
            }
        }
        let statement = line
            .lines()
            .filter(|v| !v.trim_start().starts_with("//"))
            .all(|s| s.trim().chars().all(|c| c.is_alphanumeric() || c == '_'));
        let written = |name: &str| {
            d.symbols.iter().any(|s| {
                s.owner == scope
                    && s.role == "output"
                    && d.name(s) == name
                    && !s.range.contains(&at)
            })
        };
        let (mask, real, imag) = (written("mask"), written("realOut"), written("imagOut"));
        let bells = written("bellGain") || written("bellHz") || written("bellQ");
        if param {
            items.insert(
                "Choice".into(),
                json!({"label":"Choice","kind":13,"detail":"Named numeric options"}),
            );
        }
        let mut vocabulary = vec![&LANG["VOCABULARY"]];
        if spectral || helper {
            vocabulary.push(&LANG["BIN_VOCABULARY"]);
        }
        if !buffer {
            for entries in vocabulary {
                for (name, row) in entries.as_object().unwrap() {
                    let k = name.as_str();
                    let kind = row[0].as_u64().unwrap();
                    if types && (kind != 7 || param && k == "Bool") {
                        continue;
                    }
                    if k == "mut" && line.trim() != "let"
                        || k == "for" && !inside
                        || matches!(k, "stem" | "sendNote" | "sendCC") && !inside
                    {
                        continue;
                    }
                    if inside
                        && kind == 14
                        && !matches!(
                            k,
                            "let" | "return" | "observe" | "output" | "for" | "mut" | "stem"
                        )
                        && !(spectral && k == "state" && d.name(current.unwrap()) != "spectral")
                    {
                        continue;
                    }
                    if !pure && k == "return" {
                        continue;
                    }
                    if (spectral || !inside && bins)
                        && matches!(
                            k,
                            "input"
                                | "other"
                                | "observe"
                                | "output"
                                | "process"
                                | "buffer"
                                | "read"
                                | "write"
                                | "phasor"
                        )
                    {
                        continue;
                    }
                    if k == "oversample" && os || k == "spectral" && process {
                        continue;
                    }
                    if matches!(k, "bpm" | "beat" | "hasTempo") && (!inside || global(k)) {
                        continue;
                    }
                    if matches!(
                        k,
                        "ppq"
                            | "barStart"
                            | "loopStart"
                            | "loopEnd"
                            | "meterTop"
                            | "meterBottom"
                            | "playing"
                            | "looping"
                            | "hasPosition"
                            | "midiNote"
                            | "midiCC"
                            | "midiKey"
                            | "midiVelocity"
                            | "midiChannel"
                            | "midiBend"
                            | "midiPressure"
                            | "midiPolyPressure"
                            | "midiSlide"
                    ) && (!inside || pure || spectral || global(k))
                    {
                        continue;
                    }
                    if matches!(
                        k,
                        "sampleRoot" | "sampleAt" | "sampleDuration" | "sampleVoice"
                    ) && (spectral || helper || global(k))
                    {
                        continue;
                    }
                    if matches!(
                        k,
                        "saw"
                            | "square"
                            | "lowpass"
                            | "bandpass"
                            | "highpass"
                            | "envelope"
                            | "compressorGain"
                            | "stem"
                            | "sendNote"
                            | "sendCC"
                    ) && (spectral || pure || global(k))
                    {
                        continue;
                    }
                    if kind == 5
                        && (!spectral
                            || !statement
                            || mask
                            || match k {
                                "mask" => real || imag || bells,
                                "realOut" => real || bells,
                                "imagOut" => imag || bells,
                                _ => real || imag || written(k),
                            })
                    {
                        continue;
                    }
                    if pure
                        && (matches!(k, "read" | "write" | "phasor")
                            || kind != 7
                                && kind != 3
                                && !(helper && !LANG["BIN_VOCABULARY"][k].is_null())
                                && !matches!(
                                    k,
                                    "bpm"
                                        | "beat"
                                        | "hasTempo"
                                        | "pi"
                                        | "tau"
                                        | "samplerate"
                                        | "true"
                                        | "false"
                                        | "return"
                                        | "let"
                                        | "for"
                                        | "mut"
                                ))
                    {
                        continue;
                    }
                    items.insert(
                        name.clone(),
                        json!({"label":name,"kind":kind,"detail":row[1],"documentation":row[2]}),
                    );
                }
            }
        }
        let mut aliases = vec![];
        if !types {
            for (doc, s) in self.items() {
                let role = s.role.as_str();
                if s.local() {
                    if doc.uri != d.uri || s.owner != scope || at < s.range.end {
                        continue;
                    }
                } else if !matches!(
                    role,
                    "fn" | "param" | "state" | "buffer" | "spectral" | "impulse"
                ) || pure && (role != "fn" || current.is_some_and(|x| std::ptr::eq(x, s)))
                {
                    continue;
                }
                if buffer && role != "buffer"
                    || spectral && matches!(role, "buffer" | "spectral" | "impulse")
                    || role == "spectral" && doc.name(s) == "spectral"
                {
                    continue;
                }
                let name = doc.name(s);
                let (detail, help) = self.describe(doc, s);
                let item = json!({"label":name,"kind":s.kind().1,"detail":detail,"documentation":help,"sortText":format!("0{name}")});
                if role != "fn" && items.get(name).is_some_and(|v| v["kind"] == 3) {
                    aliases.push(item);
                } else {
                    items.insert(name.to_owned(), item);
                }
            }
        }
        if snippets && !tail.starts_with('(') {
            for (name, item) in items.iter_mut() {
                let k = name.as_str();
                if item["kind"] == 3 {
                    let sig = item["detail"].as_str().unwrap();
                    let parts = sig
                        .split_once('(')
                        .and_then(|(_, s)| s.split_once(')'))
                        .map(|(s, _)| s.split('[').next().unwrap().trim())
                        .unwrap_or("signal");
                    let skip = usize::from(
                        line.rsplit_once("|>")
                            .is_some_and(|(_, v)| !v.contains('(')),
                    );
                    let args = parts
                        .split(',')
                        .filter(|s| !s.is_empty())
                        .skip(skip)
                        .enumerate()
                        .map(|(i, arg)| {
                            format!("${{{}:{}}}", i + 1, arg.split(':').next().unwrap().trim())
                        })
                        .collect::<Vec<_>>();
                    if skip == 0 || !args.is_empty() {
                        snippet(item, &format!("{k}({})$0", args.join(", ")))
                    }
                } else if k == "oversample" && !tail.starts_with(';') {
                    snippet(item, "oversample ${1|2,4,8,16,32|};$0")
                } else if k == "spectral" && !tail.starts_with('{') {
                    snippet(
                        item,
                        "spectral ${1|2048,64,128,256,512,1024,4096,8192|} {\n\tmask = ${2:1};\n}$0",
                    )
                } else if item["kind"] == 5 && !tail.starts_with('=') {
                    let (a, b) = match k {
                        "bellGain" => ("bellGain = ${1:select(magnitude > 0.1, -6dB, 0dB)};", ""),
                        "bellHz" => ("bellHz = ${1:peakHz};", ""),
                        "bellQ" => ("bellQ = ${1:4};", ""),
                        "mask" => ("mask = ${1:1};", ""),
                        "realOut" => ("realOut = ${1:real};", "\nimagOut = ${2:imag};"),
                        _ => ("imagOut = ${1:imag};", "\nrealOut = ${2:real};"),
                    };
                    snippet(item, &format!("{a}{}$0", if real || imag { "" } else { b }));
                }
            }
            if !inside && !types && !buffer && !process && !bins && statement {
                let mut add = |label: &str, text: &str| {
                    aliases.push(
                        json!({"label":label,"kind":15,"insertTextFormat":2,"insertText":text}),
                    )
                };
                if !os {
                    add(
                        "oversampledDrive",
                        "oversample ${1|2,4,8,16,32|};\nprocess {\n\toutput = tanh(input * ${2:2});\n}$0",
                    );
                    if !global("quality") && !has("buffer") {
                        add(
                            "qualityDrive",
                            "param quality \"Quality\": Choice = High { Eco=1, Normal=2, High=4, Ultra=8 };\noversample quality;\nprocess {\n\toutput = 0.5 * tanh(input * ${1:6});\n}$0",
                        );
                    }
                }
                if !global("beat") {
                    let fresh = |s: &str| {
                        (1..)
                            .map(|i| {
                                if i == 1 {
                                    s.to_owned()
                                } else {
                                    format!("{s}{i}")
                                }
                            })
                            .find(|v| !global(v))
                            .unwrap()
                    };
                    let tail = if self.docs.values().any(|doc| doc.text.contains("tail ")) {
                        ""
                    } else {
                        "tail 2s;\n"
                    };
                    add(
                        "beatDelay",
                        &format!(
                            "buffer ${{1:{}}} = 2s;\n{tail}process {{\n\tlet ${{2:{}}} = read($1, min(beat, 2s));\n\twrite($1, input);\n\toutput = lerp(input, $2, ${{3:0.35}});\n}}$0",
                            fresh("delayLine"),
                            fresh("echo")
                        ),
                    );
                }
            }
        }
        Value::Array(items.into_values().chain(aliases).collect())
    }
}
