use super::*;

#[derive(Default)]
pub struct Project {
    pub docs: BTreeMap<PathBuf, Doc>,
    pub meta: Value,
    pub bin_helpers: BTreeSet<String>,
    pub error: Option<compiler::Diagnostic>,
}
pub fn read(p: &Path) -> Option<String> {
    let m = p.metadata().ok()?;
    if !m.is_file() || m.len() > 1 << 20 {
        return None;
    }
    fs::read_to_string(p).ok()
}
impl Project {
    pub fn open(p: &Path, files: &Buffers) -> Self {
        let mut project = Self::default();
        project.include(p, files, 0);
        project
    }
    fn include(&mut self, p: &Path, files: &Buffers, depth: usize) {
        if self.docs.contains_key(p) || self.docs.len() >= 128 || depth > 24 {
            return;
        }
        let doc = if let Some(b) = files.get(p) {
            Doc::new(p, b.uri.clone(), b.text.clone())
        } else if let Some(text) = read(p) {
            Doc::new(p, uri(p), text)
        } else {
            return;
        };
        let links: Vec<_> = doc
            .links
            .iter()
            .filter(|(i, _)| doc.token(**i - 1) == "include")
            .map(|(_, path)| path.clone())
            .collect();
        self.docs.insert(p.to_owned(), doc);
        for path in links {
            self.include(&path, files, depth + 1)
        }
    }
    pub fn compile(&mut self, path: &Path, overlays: &HashMap<PathBuf, String>) {
        match compiler::compile_overlays(path, overlays) {
            Ok(c) => {
                self.bin_helpers = c
                    .symbols
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|s| s["uses_bins"] == true)
                    .filter_map(|s| s["name"].as_str().map(str::to_owned))
                    .collect();
                self.meta = json!({"symbols":c.symbols,"fft":c.fft_size,"factor":c.oversample,"latency":c.latency_samples,"stages":c.spectral_stages})
            }
            Err(error) => self.error = Some(error),
        }
    }
    pub fn items(&self) -> impl Iterator<Item = (&Doc, &Symbol)> {
        self.docs
            .values()
            .flat_map(|d| d.symbols.iter().map(move |s| (d, s)))
    }
    pub fn spectral(&self) -> bool {
        self.items()
            .any(|(d, s)| s.role == "spectral" && d.name(s) == "spectral")
    }
    pub fn resolve<'a>(&'a self, d: &'a Doc, i: usize) -> Option<(&'a Doc, &'a Symbol)> {
        let name = d.token(i);
        if let Some(sym) = d.symbols.iter().find(|s| s.id == i) {
            return Some((d, sym));
        }
        let at = d.tokens[i].start;
        let scope = d.scope(at);
        let call = d.token(i + 1) == "(" || i > 0 && d.token(i - 1) == "|>";
        if !call
            && let Some(sym) =
                d.symbols.iter().rev().find(|s| {
                    s.local() && s.owner == scope && d.name(s) == name && s.range.end <= at
                })
        {
            return Some((d, sym));
        }
        self.items().find(|(doc, s)| {
            !s.local()
                && doc.name(s) == name
                && if call {
                    matches!(s.role.as_str(), "fn" | "spectral" | "impulse" | "model")
                } else {
                    matches!(s.role.as_str(), "param" | "state" | "buffer")
                }
        })
    }
    pub fn describe(&self, d: &Doc, s: &Symbol) -> (String, String) {
        let name = d.name(s);
        let role = s.role.as_str();
        let data = self.meta["symbols"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|r| {
                r["name"] == name
                    && r["byte_start"].as_u64() == Some(d.tokens[s.id].start as u64)
                    && path(&d.uri)
                        .is_some_and(|p| r["file"].as_str().is_some_and(|v| Path::new(v) == p))
            });
        let mut detail = if !s.header.is_empty() {
            s.header.clone()
        } else if matches!(role, "arg" | "process" | "output") {
            name.into()
        } else {
            format!("{role} {name}")
        };
        if s.header.is_empty() {
            let ty = data.and_then(|r| r["type"].as_str()).or_else(|| {
                if d.token(s.id + 1) == ":" {
                    Some(d.token(s.id + 2))
                } else {
                    None
                }
            });
            if let Some(ty) =
                ty.or_else(|| matches!(role, "observe" | "output" | "stem").then_some("Float"))
            {
                detail += &format!(": {ty}");
            }
        }
        let mut notes = if role == "observe" {
            format!("Read this local later in process. Render it separately with --tap {name}.")
        } else {
            language::lookup(role).map_or_else(String::new, |e| e.description.to_owned())
        };
        if let Some(deps) = data
            .and_then(|r| r["deps"].as_array())
            .filter(|a| !a.is_empty())
        {
            notes += &format!(
                " Depends on {}.",
                deps.iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        if matches!(role, "plugin" | "oversample" | "process" | "spectral") {
            if let Some((_, os)) = self.items().find(|(_, x)| x.role == "oversample") {
                notes += &format!(" {}.", os.header);
            }
            let stage = self.meta["stages"].as_array().and_then(|a| {
                a.iter()
                    .find(|v| v["name"] == if role == "spectral" { name } else { "spectral" })
            });
            if (self.spectral() || role == "spectral")
                && let Some(n) = stage
                    .and_then(|v| v["fft_size"].as_u64())
                    .or_else(|| self.meta["fft"].as_u64())
            {
                let hop = stage
                    .and_then(|v| v["hop_samples"].as_u64())
                    .unwrap_or(n / 4);
                let bins = n * self.meta["factor"].as_u64().unwrap_or(1) / 2 + 1;
                notes += &format!(
                    " {bins} bins per channel, {hop} samples per hop. At 48 kHz this visits {:.0} bins/s/channel.",
                    bins as f64 * 48000.0 / hop as f64
                );
                if stage.is_some_and(|s| s["linked_mask"] == true) {
                    notes += " MUD can share this mask between stereo channels.";
                }
            }
            if let Some(n) = self.meta["latency"].as_u64() {
                notes += &format!(" {n} samples of latency at 48 kHz.");
            }
        }
        (detail, notes)
    }
    pub fn info(&self, d: &Doc, s: &Symbol, hierarchy: bool) -> Value {
        let name = d.name(s);
        if !hierarchy {
            return json!({"name":name,"kind":s.kind().0,"location":d.location(s.id)});
        }
        let mut node = json!({"name":name,"kind":s.kind().0,"detail":self.describe(d,s).0,"range":d.span(&s.range),"selectionRange":d.span(&d.tokens[s.id])});
        if s.role == "plugin" || s.scope() {
            let children = d
                .symbols
                .iter()
                .filter(|other| {
                    if s.role == "plugin" {
                        other.owner.is_none() && other.role != "plugin"
                    } else {
                        other.owner.is_some_and(|id| d.symbols[id].id == s.id)
                    }
                })
                .map(|sym| self.info(d, sym, true))
                .collect::<Vec<_>>();
            node["children"] = Value::Array(children);
        }
        node
    }
    pub fn query(&self, d: &Doc, method: &str, p: &Value, options: &Options) -> Value {
        if method == "textDocument/documentSymbol" {
            let hierarchy = options.hierarchy;
            let plugin = d.symbols.iter().any(|s| s.role == "plugin");
            return Value::Array(
                d.symbols
                    .iter()
                    .filter(|s| {
                        !hierarchy || (s.owner.is_none() && (!plugin || s.role == "plugin"))
                    })
                    .map(|s| self.info(d, s, hierarchy))
                    .collect(),
            );
        }
        if method == "textDocument/semanticTokens/full" {
            let (mut line, mut col) = (0, 0);
            let mut data = vec![];
            let spectral = self.spectral();
            for (i, t) in d.tokens.iter().enumerate() {
                let name = d.token(i);
                let bin = language::lookup(name).filter(|e| e.bin_only() || e.name == "channel");
                let tempo = matches!(name, "bpm" | "beat" | "hasTempo");
                if !tempo && bin.is_none_or(|e| e.family == "output") {
                    continue;
                }
                let Some(scope) = d.scope(t.start) else {
                    continue;
                };
                if !tempo
                    && !(d.symbols[scope].role == "spectral"
                        || d.symbols[scope].role == "fn"
                            && (spectral || self.bin_helpers.contains(d.name(&d.symbols[scope]))))
                {
                    continue;
                }
                let function = bin.is_some_and(|e| e.callable());
                if function != (d.token(i + 1) == "(") || self.resolve(d, i).is_some() {
                    continue;
                }
                let (y, x) = d.coords(t.start);
                data.extend([
                    y - line,
                    if line == y { x - col } else { x },
                    name.len(),
                    usize::from(function),
                    if function { 2 } else { 3 },
                ]);
                (line, col) = (y, x);
            }
            return json!({"data":data});
        }
        if method == "textDocument/codeAction" {
            // Use only the active compiler diagnostic, never an edit supplied
            // in a request. Ignore fixes for another include or cursor range.
            let Some(err) = &self.error else {
                return json!([]);
            };
            let Some(replacement) = err.advice.as_ref().and_then(|a| a.suggestion.as_deref())
            else {
                return json!([]);
            };
            if path(&d.uri).as_deref() != Some(Path::new(&err.file)) {
                return json!([]);
            }
            let diag = d.diagnostic(err);
            let range = &diag["range"];
            if offset(&d.text, &p["range"]["end"]) < offset(&d.text, &range["start"])
                || offset(&d.text, &p["range"]["start"]) > offset(&d.text, &range["end"])
            {
                return json!([]);
            }
            return json!([{"title":format!("Use {replacement}"),"kind":"quickfix","diagnostics":[diag],
                "edit":{"changes":{(d.uri.clone()):[{"range":range,"newText":replacement}]}}}]);
        }
        let at = offset(&d.text, &p["position"]);
        let lookup = |name: &str| {
            if crate::measure::source_is_plan(&d.text) {
                language::MEASUREMENTS.get(name)
            } else {
                language::lookup(name)
            }
        };
        if method == "textDocument/signatureHelp" {
            let mut depth = 0;
            let mut argument = 0;
            let before = d.tokens.partition_point(|t| t.end <= at);
            for i in (0..before).rev() {
                match d.token(i) {
                    ")" => depth += 1,
                    "(" if depth > 0 => depth -= 1,
                    "(" if i > 0 => {
                        let name = d.token(i - 1);
                        let skip = usize::from(i >= 2 && d.token(i - 2) == "|>");
                        let (detail, notes) = if let Some((doc, s)) = self.resolve(d, i - 1) {
                            self.describe(doc, s)
                        } else if let Some(e) = lookup(name).filter(|e| e.callable()) {
                            (e.signature.to_owned(), e.description.to_owned())
                        } else {
                            continue;
                        };
                        let Some((_, args)) = detail.split_once('(') else {
                            return Value::Null;
                        };
                        let params = args
                            .split(')')
                            .next()
                            .unwrap()
                            .split(',')
                            .filter(|s| !s.trim().is_empty())
                            .map(|s| json!({"label":s.trim_matches([' ', '[',']'])}))
                            .collect::<Vec<_>>();
                        return json!({"signatures":[{"label":detail,"documentation":notes,"parameters":params}],
                            "activeSignature":0,"activeParameter":(argument+skip).min(params.len().saturating_sub(1))});
                    }
                    "," if depth == 0 => argument += 1,
                    ";" | "{" | "}" => break,
                    _ => {}
                }
            }
            return Value::Null;
        }
        if method == "textDocument/completion" {
            return self.complete(d, at, options.snippets);
        }
        let Some(i) = d.at(at) else {
            return Value::Null;
        };
        let name = d.token(i);
        let target = self.resolve(d, i);
        if method == "textDocument/definition" {
            if let Some(link) = d.links.get(&i).filter(|path| path.is_file()) {
                return json!({"uri":uri(link),"range":d.span(&(0..0))});
            }
            return target.map_or(Value::Null, |(doc, s)| doc.location(s.id));
        }
        if method == "textDocument/references" {
            let mut hits = vec![];
            let key = target.map(|(doc, s)| (&doc.uri, s.id));
            for doc in self.docs.values() {
                for j in 0..doc.tokens.len() {
                    if doc.token(j) == name
                        && self.resolve(doc, j).map(|(doc, s)| (&doc.uri, s.id)) == key
                        && (p["context"]["includeDeclaration"] == true
                            || key != Some((&doc.uri, j)))
                    {
                        hits.push(doc.location(j))
                    }
                }
            }
            return Value::Array(hits);
        }
        let (detail, notes) = if let Some((doc, s)) = target {
            self.describe(doc, s)
        } else {
            let Some(entry) = lookup(name) else {
                return Value::Null;
            };
            (
                entry.signature.into(),
                format!(
                    "{} {} Example: {}",
                    entry.description,
                    entry.execution(),
                    entry.example
                ),
            )
        };
        let (kind, text) = if options.markdown {
            ("markdown", format!("```mud\n{detail}\n```\n\n{notes}"))
        } else {
            ("plaintext", format!("{detail}\n{notes}"))
        };
        json!({"contents":{"kind":kind,"value":text},"range":d.span(&d.tokens[i])})
    }
}
