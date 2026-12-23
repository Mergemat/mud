use super::*;
use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use std::ops::Range;

pub fn path(uri: &str) -> Option<PathBuf> {
    if uri.starts_with("untitled:") {
        // The compiler reads the overlay at this synthetic path. No file is created.
        return Some(
            std::env::temp_dir().join(format!("mud-buffer-{}.mud", blake3::hash(uri.as_bytes()))),
        );
    }
    let path = PathBuf::from(
        percent_decode_str(uri.strip_prefix("file://")?)
            .decode_utf8()
            .ok()?
            .as_ref(),
    );
    path.is_absolute()
        .then(|| path.canonicalize().unwrap_or(path))
}
pub fn uri(path: &Path) -> String {
    const CHARS: &percent_encoding::AsciiSet = &NON_ALPHANUMERIC
        .remove(b'/')
        .remove(b'.')
        .remove(b'-')
        .remove(b'_')
        .remove(b'~');
    format!(
        "file://{}",
        utf8_percent_encode(&path.to_string_lossy(), CHARS)
    )
}
pub fn offset(text: &str, pos: &Value) -> usize {
    let line = pos["line"].as_u64().unwrap_or_default() as usize;
    let mut column = pos["character"].as_u64().unwrap_or_default() as usize;
    let mut at = if line == 0 {
        0
    } else {
        text.match_indices('\n')
            .nth(line - 1)
            .map_or(text.len(), |(i, _)| i + 1)
    };
    for c in text[at..].chars() {
        if matches!(c, '\n' | '\r') || column < c.len_utf16() {
            break;
        }
        column -= c.len_utf16();
        at += c.len_utf8();
    }
    at
}
#[derive(Clone)]
pub struct Symbol {
    pub role: String,
    pub id: usize,
    pub owner: Option<usize>,
    pub range: Range<usize>,
    pub header: String,
}
impl Symbol {
    pub fn kind(&self) -> (i32, i32) {
        match self.role.as_str() {
            "plugin" => (2, 9),
            "fn" | "process" | "spectral" | "impulse" | "model" => (12, 3),
            "param" => (7, 10),
            "buffer" => (18, 6),
            "output" => (8, 5),
            "oversample" => (14, 14),
            _ => (13, 6),
        }
    }
    pub fn scope(&self) -> bool {
        matches!(self.role.as_str(), "fn" | "process" | "spectral")
    }
    pub fn local(&self) -> bool {
        matches!(self.role.as_str(), "observe" | "arg" | "let" | "stem")
            || (matches!(self.role.as_str(), "state" | "buffer") && self.owner.is_some())
    }
}
pub struct Doc {
    pub uri: String,
    pub text: String,
    pub tokens: Vec<Range<usize>>,
    pub symbols: Vec<Symbol>,
    pub links: BTreeMap<usize, PathBuf>,
    lines: Vec<usize>,
}
fn word(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
}
impl Doc {
    pub fn new(p: &Path, uri: String, text: String) -> Self {
        static LEX: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r#"//[^\n]*|"[^"\n]*"?|[A-Za-z_]\w*|(?:[0-9]+(?:\.[0-9]+)?|\.[0-9]+)(?:[eE][+-]?[0-9]+)?[a-zA-Z]*|->|\.\.|\|>|\S"#).unwrap()
        });
        let tokens = LEX.find_iter(&text).map(|m| m.range()).collect();
        let lines = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(i, _)| i + 1))
            .collect();
        let mut doc = Self {
            uri,
            text,
            tokens,
            lines,
            symbols: vec![],
            links: BTreeMap::new(),
        };
        doc.index(p);
        doc
    }
    fn index(&mut self, p: &Path) {
        let mut ends = vec![self.text.len(); self.tokens.len()];
        let mut stack = vec![];
        let mut boundary = self.text.len();
        for (i, t) in self.tokens.iter().enumerate().rev() {
            let s = self.token(i);
            if matches!(s, "{" | "}" | ";") {
                boundary = t.end;
            }
            if s == "}" {
                stack.push(t.end)
            }
            ends[i] = if s == "{" {
                stack.pop().unwrap_or(self.text.len())
            } else {
                boundary
            };
        }
        let mut scope: Option<(usize, usize, usize)> = None;
        for (i, t) in self.tokens.iter().enumerate() {
            let mut role = self.token(i);
            if !word(role) {
                continue;
            }
            if scope.is_some_and(|(_, end, _)| t.start >= end) {
                scope = None;
            }
            let next = self.token(i + 1);
            let after = self.token(i + 2);
            if matches!(role, "include" | "script" | "view") && next.starts_with('"') {
                let link = p
                    .parent()
                    .unwrap_or(Path::new("."))
                    .join(next.trim_matches('"'));
                self.links
                    .insert(i + 1, link.canonicalize().unwrap_or(link));
                continue;
            }
            let mut named = matches!(
                role,
                "plugin"
                    | "param"
                    | "fn"
                    | "state"
                    | "buffer"
                    | "let"
                    | "observe"
                    | "impulse"
                    | "model"
                    | "stem"
            ) || role == "spectral"
                && word(next)
                && !matches!(after, "spread" | "overlap" | "offline" | "{" | "");
            if scope.is_some_and(|(_, _, brace)| i < brace) && next == ":" {
                role = "arg";
                named = false;
            }
            if matches!(
                role,
                "mask" | "imagOut" | "realOut" | "bellGain" | "bellHz" | "bellQ"
            ) && next == "="
                && scope.is_some_and(|(id, _, _)| self.symbols[id].role == "spectral")
            {
                role = "output";
            }
            if named && !word(next)
                || !named
                    && !matches!(
                        role,
                        "oversample" | "spectral" | "output" | "arg" | "process"
                    )
                || role == "output" && next != "="
            {
                continue;
            }
            let mut id = i + usize::from(named);
            if role == "let" && next == "mut" {
                if !word(after) {
                    continue;
                }
                id += 1;
            }
            let mut sym = Symbol {
                role: role.to_string(),
                id,
                owner: scope.map(|(idx, _, _)| idx),
                range: t.start..ends[i],
                header: String::new(),
            };
            if sym.scope() || role == "plugin" {
                let brace = (i + 1..(i + 256).min(self.tokens.len()))
                    .find(|&j| matches!(self.token(j), "{" | "}" | ";"));
                let start = brace.map_or(self.text.len(), |b| self.tokens[b].start);
                if let Some(b) = brace {
                    sym.range.end = ends[b];
                }
                if role != "plugin" {
                    scope = Some((
                        self.symbols.len(),
                        sym.range.end,
                        brace.unwrap_or(usize::MAX),
                    ));
                }
                if matches!(role, "fn" | "spectral") {
                    sym.header = self.text[t.start..start]
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ");
                }
            } else if role == "oversample" || role == "param" {
                sym.header = self.text[sym.range.clone()]
                    .trim_end_matches(';')
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
            } else if role == "arg" {
                sym.range.end = self.tokens.get(i + 2).map_or(t.end, |r| r.end);
            }
            if matches!(role, "impulse" | "model") && after.starts_with('"') {
                let link = p
                    .parent()
                    .unwrap_or(Path::new("."))
                    .join(after.trim_matches('"'));
                self.links
                    .insert(i + 2, link.canonicalize().unwrap_or(link));
            }
            self.symbols.push(sym);
        }
    }
    pub fn name(&self, s: &Symbol) -> &str {
        self.token(s.id)
    }
    pub fn token(&self, i: usize) -> &str {
        self.tokens.get(i).map_or("", |r| &self.text[r.clone()])
    }
    pub fn at(&self, at: usize) -> Option<usize> {
        let i = self
            .tokens
            .partition_point(|r| r.start <= at)
            .checked_sub(1)?;
        (self.tokens[i].end > at || (self.tokens[i].end == at && word(self.token(i)))).then_some(i)
    }
    pub fn scope(&self, at: usize) -> Option<usize> {
        self.symbols.iter().position(|s| {
            s.scope()
                && (s.range.contains(&at)
                    || s.range.end == at && at == self.text.len() && !self.text.ends_with('}'))
        })
    }
    pub fn coords(&self, at: usize) -> (usize, usize) {
        let line = self.lines.partition_point(|&a| a <= at) - 1;
        (line, self.text[self.lines[line]..at].encode_utf16().count())
    }
    pub fn span(&self, r: &Range<usize>) -> Value {
        let pos = |i| {
            let (line, character) = self.coords(i);
            json!({"line":line,"character":character})
        };
        json!({"start":pos(r.start),"end":pos(r.end)})
    }
    pub fn location(&self, i: usize) -> Value {
        json!({"uri":self.uri,"range":self.span(&self.tokens[i])})
    }
    pub fn diagnostic(&self, err: &compiler::Diagnostic) -> Value {
        let start = self
            .lines
            .get(err.line.saturating_sub(1))
            .copied()
            .unwrap_or(self.text.len());
        let at = start
            + self.text[start..]
                .chars()
                .take(err.column.saturating_sub(1))
                .map(char::len_utf8)
                .sum::<usize>();
        let range = self.at(at).map_or(at..at, |i| self.tokens[i].clone());
        let message = err.hint().map_or_else(
            || err.message.clone(),
            |hint| format!("{}\n{hint}", err.message),
        );
        json!({"code":err.code,"message":message,"source":"mud","severity":1,"range":self.span(&range)})
    }
}
