//! In-process language server. Resolve unsaved includes against the same
//! compiler overlays as the CLI and keep a lexical index for incomplete edits.
mod completion;
mod document;
mod project;
use crate::compiler;
use anyhow::{Context, Result, ensure};
use document::*;
use project::Project;
use regex::Regex;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
    sync::LazyLock,
};

use mud::language;
/// CLI cursors count Unicode scalar values, starting at line 1, column 1.
pub(crate) fn completions(file: &Path, at: &str, entry: Option<&Path>) -> Result<Value> {
    let (line, column) = at
        .split_once(':')
        .context("Use --at LINE:COLUMN, starting at 1:1")?;
    let line = line.parse::<usize>()?;
    let column = column.parse::<usize>()?;
    ensure!(line > 0 && column > 0, "Lines and columns start at 1");
    let file = file.canonicalize()?;
    let root = entry.unwrap_or(&file).canonicalize()?;
    let mut project = Project::open(&root, &Buffers::new());
    let is_plan = project
        .docs
        .get(&file)
        .is_some_and(|doc| crate::measure::source_is_plan(&doc.text));
    if !is_plan {
        project.compile(&root, &HashMap::new());
    }
    let doc = project
        .docs
        .get(&file)
        .context("File is missing, too large or outside the entry's includes")?;
    let mut offset = 0;
    for _ in 1..line {
        offset += doc.text[offset..].find('\n').context("Line outside file")? + 1;
    }
    let text = doc.text[offset..].split(['\n', '\r']).next().unwrap();
    ensure!(column - 1 <= text.chars().count(), "Column outside line");
    offset += text
        .char_indices()
        .nth(column - 1)
        .map_or(text.len(), |(i, _)| i);
    let scope = if crate::measure::source_is_plan(&doc.text) {
        "measure"
    } else {
        doc.scope(offset)
            .map_or("plugin", |i| doc.symbols[i].role.as_str())
    };
    let items = project.complete(doc, offset, true);
    Ok(
        json!({"file":file,"line":line,"column":column,"context":scope,"count":items.as_array().unwrap().len(),"items":items}),
    )
}

struct Buffer {
    uri: String,
    text: String,
    version: i64,
}
type Buffers = BTreeMap<PathBuf, Buffer>;
#[derive(Default)]
struct Options {
    snippets: bool,
    hierarchy: bool,
    markdown: bool,
}
#[derive(Default)]
struct Server {
    options: Options,
    folders: BTreeSet<PathBuf>,
    files: Buffers,
    projects: Vec<Project>,
    errors: BTreeSet<PathBuf>,
}
fn send(v: Value) -> Result<()> {
    let bytes = serde_json::to_vec(&v)?;
    let mut out = io::stdout().lock();
    write!(out, "Content-Length: {}\r\n\r\n", bytes.len())?;
    out.write_all(&bytes)?;
    out.flush()?;
    Ok(())
}
fn error(id: &Value, code: i32, message: &str) -> Result<()> {
    send(json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}}))
}
fn publish(uri: &str, version: Option<i64>, errors: Vec<Value>) -> Result<()> {
    send(
        json!({"jsonrpc":"2.0","method":"textDocument/publishDiagnostics","params":{"uri":uri,"version":version,"diagnostics":errors}}),
    )
}
fn roots(list: &Value) -> impl Iterator<Item = PathBuf> + '_ {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| path(item["uri"].as_str()?))
}
impl Server {
    fn init(&mut self, p: &Value) -> Value {
        let caps = &p["capabilities"]["textDocument"];
        self.options = Options {
            hierarchy: caps["documentSymbol"]["hierarchicalDocumentSymbolSupport"] == true,
            snippets: caps["completion"]["completionItem"]["snippetSupport"] == true,
            markdown: caps["hover"]["contentFormat"]
                .as_array()
                .is_some_and(|v| v.contains(&json!("markdown"))),
        };
        self.folders.extend(roots(&p["workspaceFolders"]));
        if let Some(root) = p["rootUri"].as_str().and_then(path) {
            self.folders.insert(root);
        }
        json!({"capabilities":{"positionEncoding":"utf-16","textDocumentSync":{"openClose":true,"change":2,"save":{"includeText":true}},
        "codeActionProvider":true,"signatureHelpProvider":{"triggerCharacters":["(",","]},
        "completionProvider":{"triggerCharacters":[":","(","|"]},"definitionProvider":true,"referencesProvider":true,"hoverProvider":true,
        "documentSymbolProvider":true,"workspaceSymbolProvider":true,
        "semanticTokensProvider":{"legend":{"tokenTypes":["variable","function"],"tokenModifiers":["readonly","defaultLibrary"]},"full":true},
        "workspace":{"workspaceFolders":{"supported":true,"changeNotifications":true}}},"serverInfo":{"name":"MUD","version":env!("MUD_BUILD_VERSION")}})
    }
    fn discover(&self, p: &Path) -> Option<(PathBuf, Project)> {
        let root = self
            .folders
            .iter()
            .filter(|f| p.starts_with(f))
            .max_by_key(|f| f.components().count())?;
        for dir in p
            .ancestors()
            .skip(1)
            .take_while(|d| d.starts_with(root))
            .take(12)
        {
            let mut paths = fs::read_dir(dir)
                .ok()?
                .flatten()
                .map(|e| e.path())
                .filter(|f| f.extension().is_some_and(|e| e == "mud") && !f.is_symlink() && f != p)
                .take(128)
                .collect::<Vec<_>>();
            paths.sort();
            for candidate in paths {
                if self.files.contains_key(&candidate)
                    || !project::read(&candidate)
                        .is_some_and(|s| s.contains("plugin") && s.contains("include"))
                {
                    continue;
                }
                let project = Project::open(&candidate, &self.files);
                if project.docs.contains_key(p) {
                    return Some((candidate, project));
                }
            }
        }
        None
    }
    fn refresh(&mut self) -> Result<()> {
        let overlays = self
            .files
            .iter()
            .map(|(k, v)| (k.clone(), v.text.clone()))
            .collect::<HashMap<_, _>>();
        let mut diagnostics = BTreeMap::<PathBuf, Vec<Value>>::new();
        self.projects.clear();
        let mut entries = vec![];
        let mut fragments = vec![];
        for (file, b) in &self.files {
            let doc = Doc::new(file, b.uri.clone(), b.text.clone());
            if crate::measure::source_is_plan(&doc.text) {
                if let Err(e) = crate::measure::check_source(file, &doc.text)
                    && let Some(err) = e.downcast_ref::<compiler::Diagnostic>()
                {
                    diagnostics
                        .entry(file.clone())
                        .or_default()
                        .push(doc.diagnostic(err));
                }
                self.projects.push(Project::open(file, &self.files));
                continue;
            }
            if doc.symbols.iter().any(|s| s.role == "plugin") {
                entries.push(file)
            } else {
                fragments.push(file)
            }
        }
        for file in entries.iter().chain(fragments.iter()) {
            if self
                .projects
                .iter()
                .any(|project| project.docs.contains_key(*file))
            {
                continue;
            }
            let (root, mut project) = if entries.contains(file) {
                ((*file).clone(), Project::open(file, &self.files))
            } else if let Some(entry) = self.discover(file) {
                entry
            } else {
                self.projects.push(Project::open(file, &self.files));
                continue;
            };
            project.compile(&root, &overlays);
            if let Some(err) = &project.error {
                let file = PathBuf::from(&err.file);
                let file = file.canonicalize().unwrap_or(file);
                let other;
                let doc = if let Some(d) = project.docs.get(&file) {
                    d
                } else if let Some(text) = project::read(&file) {
                    other = Doc::new(&file, uri(&file), text);
                    &other
                } else {
                    &project.docs[&root]
                };
                diagnostics
                    .entry(path(&doc.uri).unwrap_or(root))
                    .or_default()
                    .push(doc.diagnostic(err));
            }
            self.projects.push(project);
        }
        let keys = self
            .files
            .keys()
            .chain(diagnostics.keys())
            .chain(self.errors.iter())
            .collect::<BTreeSet<_>>();
        for file in keys {
            let buf = self.files.get(file);
            let dest = buf.map_or_else(|| uri(file), |b| b.uri.clone());
            publish(
                &dest,
                buf.map(|b| b.version),
                diagnostics.get(file).cloned().unwrap_or_default(),
            )?;
        }
        self.errors = diagnostics.into_keys().collect();
        Ok(())
    }
    fn notify(&mut self, method: &str, p: &Value) -> Result<()> {
        if method == "workspace/didChangeWatchedFiles" {
            return self.refresh();
        }
        if method == "workspace/didChangeWorkspaceFolders" {
            for folder in roots(&p["event"]["removed"]) {
                self.folders.remove(&folder);
            }
            self.folders.extend(roots(&p["event"]["added"]));
            return self.refresh();
        }
        let desc = &p["textDocument"];
        let Some(uri) = desc["uri"].as_str() else {
            return Ok(());
        };
        let Some(path) = path(uri) else { return Ok(()) };
        let version = desc["version"].as_i64().unwrap_or(0);
        match method {
            "textDocument/didOpen" => {
                self.files.insert(
                    path,
                    Buffer {
                        uri: uri.into(),
                        text: desc["text"].as_str().unwrap_or_default().into(),
                        version,
                    },
                );
            }
            "textDocument/didChange" => {
                let Some(buf) = self.files.get_mut(&path) else {
                    return Ok(());
                };
                if buf.version >= version {
                    return Ok(());
                }
                for change in p["contentChanges"].as_array().into_iter().flatten() {
                    let s = change["text"].as_str().unwrap_or_default();
                    if let Some(range) = change.get("range") {
                        let a = offset(&buf.text, &range["start"]);
                        let b = offset(&buf.text, &range["end"]);
                        if a <= b {
                            buf.text.replace_range(a..b, s);
                        }
                    } else {
                        buf.text = s.to_owned();
                    }
                }
                buf.version = version;
                return Ok(());
            }
            "textDocument/didSave" => {
                if let (Some(buf), Some(text)) = (self.files.get_mut(&path), p["text"].as_str()) {
                    buf.text = text.to_owned();
                }
            }
            "textDocument/didClose" => {
                self.files.remove(&path);
                self.errors.remove(&path);
                publish(uri, None, vec![])?;
            }
            _ => return Ok(()),
        }
        self.refresh()
    }
    fn query(&self, method: &str, p: &Value) -> Option<Value> {
        if method == "workspace/symbol" {
            let q = p["query"].as_str().unwrap_or_default().to_lowercase();
            return Some(Value::Array(
                self.projects
                    .iter()
                    .flat_map(|project| {
                        project
                            .items()
                            .filter(|(d, s)| d.name(s).to_lowercase().contains(&q))
                            .map(|(d, s)| project.info(d, s, false))
                    })
                    .collect(),
            ));
        }
        if !matches!(
            method,
            "textDocument/hover"
                | "textDocument/signatureHelp"
                | "textDocument/codeAction"
                | "textDocument/completion"
                | "textDocument/definition"
                | "textDocument/references"
                | "textDocument/documentSymbol"
                | "textDocument/semanticTokens/full"
        ) {
            return None;
        }
        if let Some(path) = p["textDocument"]["uri"].as_str().and_then(path) {
            for project in &self.projects {
                if let Some(d) = project.docs.get(&path) {
                    return Some(project.query(d, method, p, &self.options));
                }
            }
        }
        Some(Value::Null)
    }
}
fn frame(input: &mut impl BufRead) -> Result<Option<Vec<u8>>> {
    let mut length = None;
    let mut header = String::new();
    loop {
        header.clear();
        if input.read_line(&mut header)? == 0 {
            return Ok(None);
        }
        if header.trim().is_empty() {
            break;
        }
        if let Some((key, value)) = header.split_once(':')
            && key.eq_ignore_ascii_case("content-length")
        {
            length = Some(value.trim().parse::<usize>()?);
        }
    }
    let n = length.context("Missing Content-Length")?;
    ensure!(n <= 16 * 1024 * 1024, "LSP request exceeds 16 MiB");
    let mut bytes = vec![0; n];
    std::io::Read::read_exact(input, &mut bytes)?;
    Ok(Some(bytes))
}

pub fn run() -> Result<()> {
    use std::sync::mpsc::{RecvTimeoutError, sync_channel};
    use std::time::Duration;
    let mut server = Server::default();
    let (mut initialized, mut shutdown, mut dirty) = (false, false, false);
    // Bound queued input. Consecutive changes share a single compiler pass,
    // while queries always see the newest version already received.
    let (tx, rx) = sync_channel(8);
    std::thread::spawn(move || {
        let mut input = io::stdin().lock();
        loop {
            match frame(&mut input) {
                Ok(Some(bytes)) => {
                    if tx.send(Ok(bytes)).is_err() {
                        break;
                    }
                }
                Err(e) => {
                    let _ = tx.send(Err(e));
                    break;
                }
                Ok(None) => break,
            }
        }
    });
    loop {
        let bytes = if dirty {
            match rx.recv_timeout(Duration::from_millis(25)) {
                Ok(bytes) => bytes?,
                Err(RecvTimeoutError::Timeout) => {
                    server.refresh()?;
                    dirty = false;
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            }
        } else if let Ok(bytes) = rx.recv() {
            bytes?
        } else {
            return Ok(());
        };
        let Ok(msg) = serde_json::from_slice::<Value>(&bytes) else {
            error(&Value::Null, -32700, "Invalid JSON")?;
            continue;
        };
        let method = msg["method"].as_str().unwrap_or_default();
        let p = &msg["params"];
        if method == "exit" {
            return Ok(());
        }
        let Some(id) = msg.get("id") else {
            if initialized && !shutdown {
                server.notify(method, p)?;
                if method == "textDocument/didChange" {
                    dirty = true
                } else if matches!(
                    method,
                    "textDocument/didOpen"
                        | "textDocument/didClose"
                        | "textDocument/didSave"
                        | "workspace/didChangeWatchedFiles"
                        | "workspace/didChangeWorkspaceFolders"
                ) {
                    dirty = false
                }
            }
            continue;
        };
        if dirty {
            server.refresh()?;
            dirty = false;
        }
        let result = match method {
            "initialize" if !initialized => {
                initialized = true;
                server.init(p)
            }
            _ if !initialized => {
                error(id, -32002, "Server not initialized")?;
                continue;
            }
            "shutdown" => {
                shutdown = true;
                Value::Null
            }
            _ if shutdown => {
                error(id, -32600, "Server shut down")?;
                continue;
            }
            _ => {
                if let Some(v) = server.query(method, p) {
                    v
                } else {
                    error(id, -32601, "Unknown method")?;
                    continue;
                }
            }
        };
        send(json!({"jsonrpc":"2.0","id":id,"result":result}))?;
    }
}
