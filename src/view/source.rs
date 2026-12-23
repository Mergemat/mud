use crate::compiler::Diagnostic;
use anyhow::Result;
use std::io::Read;
use std::path::Path;

pub(super) fn read(path: &Path, remaining: &mut usize) -> Result<String> {
    let text = read_limited(path, *remaining, "native view and CSS must fit in 1 MiB")?;
    *remaining -= text.len();
    Ok(text)
}

fn read_limited(path: &Path, limit: usize, exceeded: &str) -> Result<String> {
    let at = Cursor::new(path, "");
    if !path.is_file() {
        return Err(at.error("expected a regular file"));
    }
    let mut text = String::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(limit as u64 + 1).read_to_string(&mut text))
        .map_err(|e| at.error(e))?;
    if text.len() > limit {
        return Err(at.error(exceeded));
    }
    if text.contains('\0') {
        return Err(at.error("expected UTF-8 without NUL"));
    }
    Ok(text)
}

pub(super) struct Assets<'a> {
    pub dir: &'a Path,
    pub dependencies: Vec<String>,
    pub shaders: usize,
}

impl Assets<'_> {
    pub fn local(
        &mut self,
        at: Cursor<'_>,
        name: &str,
        extension: &str,
    ) -> Result<std::path::PathBuf> {
        let path = Path::new(name);
        if path.is_absolute() || !path.extension().is_some_and(|ext| ext == extension) {
            return Err(at.error(format!("expected a relative .{extension} file")));
        }
        let path = at
            .path
            .parent()
            .unwrap_or(self.dir)
            .join(path)
            .canonicalize()
            .map_err(|e| at.error(format!("{name}: {e}")))?;
        if !path.starts_with(self.dir) || !path.extension().is_some_and(|ext| ext == extension) {
            return Err(at.error(format!(
                ".{extension} files must stay inside the view folder"
            )));
        }
        let canonical = path
            .to_str()
            .ok_or_else(|| at.error("view dependency path must be UTF-8"))?;
        if !self.dependencies.iter().any(|dep| dep == canonical) {
            self.dependencies.push(canonical.to_owned());
        }
        Ok(path)
    }

    pub fn shader(&mut self, at: Cursor<'_>, name: &str) -> Result<(std::path::PathBuf, String)> {
        self.shaders += 1;
        if self.shaders > 4 {
            return Err(at.error("limit of 4 Shader elements per view"));
        }
        let ext = match Path::new(name).extension().and_then(|x| x.to_str()) {
            Some(ext @ ("metal" | "wgsl")) => ext,
            _ => return Err(at.error("expected a relative .metal or .wgsl file")),
        };
        let path = self.local(at, name, ext)?;
        let text = read_limited(&path, 128 * 1024, "shader source exceeds 128 KiB")?;
        if ext == "metal" && text.starts_with(super::shader::MSL_HEADER) {
            return Err(at.error("reserved generated shader header"));
        }
        Ok((path, text))
    }
}

#[derive(Clone, Copy)]
pub(super) struct Cursor<'a> {
    pub path: &'a Path,
    pub source: &'a str,
    pub pos: usize,
}

impl<'a> Cursor<'a> {
    pub fn new(path: &'a Path, source: &'a str) -> Self {
        Self {
            path,
            source,
            pos: 0,
        }
    }

    pub fn relocate(&self, err: &mut Diagnostic) {
        let prefix = &self.source[..self.pos];
        err.file = self.path.display().to_string();
        err.line = prefix.bytes().filter(|&c| c == b'\n').count() + 1;
        err.column = prefix.rsplit('\n').next().unwrap().chars().count() + 1;
    }

    pub fn error(&self, message: impl ToString) -> anyhow::Error {
        let mut err = Diagnostic {
            code: "VIEW".into(),
            file: String::new(),
            line: 1,
            end_column: None,
            advice: None,
            column: 1,
            message: message.to_string(),
        };
        self.relocate(&mut err);
        err.into()
    }

    pub fn rest(&self) -> &'a str {
        &self.source[self.pos..]
    }

    pub fn eat(&mut self, literal: &str) -> bool {
        if self.rest().starts_with(literal) {
            self.pos += literal.len();
            true
        } else {
            false
        }
    }

    pub fn expect(&mut self, literal: &str) -> Result<()> {
        if !self.eat(literal) {
            return Err(self.error(format!("expected `{literal}`")));
        }
        Ok(())
    }

    pub fn skip(&mut self) -> Result<()> {
        loop {
            self.pos = self.source.len() - self.rest().trim_start().len();
            if self.eat("/*") {
                self.pos += self
                    .rest()
                    .find("*/")
                    .ok_or_else(|| self.error("unterminated comment"))?
                    + 2;
            } else if self.eat("//") {
                self.pos += self.rest().find('\n').unwrap_or(self.rest().len());
            } else {
                return Ok(());
            }
        }
    }

    pub fn name(&mut self) -> Result<&'a str> {
        let start = self.pos;
        let Some(b'a'..=b'z' | b'A'..=b'Z' | b'_') = self.rest().as_bytes().first() else {
            return Err(self.error("expected an identifier"));
        };
        self.pos += self
            .rest()
            .bytes()
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
            .count();
        if self.pos - start > 128 {
            return Err(self.error("identifier exceeds 128 bytes"));
        }
        Ok(&self.source[start..self.pos])
    }

    pub fn quoted(&mut self) -> Result<&'a str> {
        let quote = match self.rest().chars().next() {
            Some(q @ ('\'' | '"')) => q,
            _ => return Err(self.error("expected a quoted string")),
        };
        self.pos += 1;
        let value = &self.rest()[..self
            .rest()
            .find(quote)
            .ok_or_else(|| self.error("unterminated string"))?];
        self.pos += value.len() + 1;
        Ok(value)
    }
}
