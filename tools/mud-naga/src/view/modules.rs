//! Resolve local MUDX imports once. Component bodies retain their defining
//! module for diagnostics, callback scope, styles and asset resolution.
use super::{
    Param,
    parser::Module,
    schema,
    source::{self, Assets, Cursor},
    style::Sheet,
};
use crate::Result;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

// Local paths are canonical and absolute, so this module ID cannot shadow a file.
pub(super) const UI: &str = "mud/ui";
const UI_SOURCE: &str = include_str!("../../../../ui/library.mudx");

pub(super) struct Unit {
    pub path: PathBuf,
    pub source: String,
    pub module: Module,
    pub sheet: Sheet,
    pub offset: usize,
    imports: BTreeMap<String, (usize, String)>,
}

#[derive(Default)]
pub(super) struct Modules {
    pub units: Vec<Unit>,
    paths: BTreeMap<PathBuf, usize>,
    stack: Vec<PathBuf>,
    handlers: usize,
    fields: usize,
    slots: usize,
    styles: usize,
}

impl Modules {
    pub fn load(
        &mut self,
        path: &Path,
        params: &[Param],
        assets: &mut Assets<'_>,
        remaining: &mut usize,
    ) -> Result<usize> {
        if let Some(&id) = self.paths.get(path) {
            return Ok(id);
        }
        let source = if path == Path::new(UI) {
            *remaining = remaining.checked_sub(UI_SOURCE.len()).ok_or_else(|| {
                Cursor::new(path, UI_SOURCE).error("native view and CSS must fit in 1 MiB")
            })?;
            UI_SOURCE.to_owned()
        } else {
            source::read(path, remaining)?
        };
        let at = Cursor::new(path, &source);
        let mut parser = at;
        let module = parser.module(params)?;
        let mut sheet = Sheet::default();
        let mut imports = BTreeMap::new();
        self.stack.push(path.to_owned());
        for import in &module.imports {
            let here = Cursor {
                pos: import.pos,
                ..at
            };
            if import.names.is_empty() {
                self.styles += 1;
                if self.styles > 32 {
                    return Err(here.error("limit of 32 stylesheets per view"));
                }
                let css = assets.local(here, &import.file, "css")?;
                let text = source::read(&css, remaining)?;
                sheet.parse(Cursor::new(&css, &text))?;
                continue;
            }
            let child = if import.file == UI {
                PathBuf::from(UI)
            } else {
                assets.local(here, &import.file, "mudx")?
            };
            if self.stack.contains(&child) {
                return Err(here.error(format!("circular MUDX import of {}", import.file)));
            }
            if self.stack.len() >= 24
                || (self.units.len() + self.stack.len() >= 128 && !self.paths.contains_key(&child))
            {
                return Err(here.error("limit of 24 nested or 128 total MUDX files"));
            }
            let id = self.load(&child, params, assets, remaining)?;
            let target = &self.units[id].module;
            for (name, alias) in &import.names {
                let symbol = if name == "default" && !target.root.is_empty() {
                    &target.root
                } else if target.exports.contains(name) {
                    name
                } else {
                    return Err(here.error(format!("{} does not export {name}", import.file)));
                };
                if schema::builtin(alias)
                    || alias == "default"
                    || module.functions.contains_key(alias)
                    || module.program.defines(alias)
                    || imports
                        .insert(alias.clone(), (id, symbol.clone()))
                        .is_some()
                {
                    return Err(here.error(format!("duplicate or reserved import {alias}")));
                }
            }
        }
        self.stack.pop();
        let offset = self.handlers;
        self.handlers += module.program.handlers.len();
        let (fields, slots) = module.program.state_size();
        self.fields += fields;
        self.slots += slots;
        if self.fields > 256 || self.slots > 65536 {
            return Err(at.error("combined MUDX state exceeds 256 fields or 65536 numbers"));
        }
        let id = self.units.len();
        self.paths.insert(path.to_owned(), id);
        self.units.push(Unit {
            path: path.to_owned(),
            source,
            module,
            sheet,
            offset,
            imports,
        });
        Ok(id)
    }

    pub fn lookup<'a>(&'a self, scope: usize, name: &'a str) -> (&'a Unit, &'a str, usize) {
        let unit = &self.units[scope];
        match unit.imports.get(name) {
            Some((id, symbol)) => (&self.units[*id], symbol, *id),
            None => (unit, name, scope),
        }
    }

    pub fn usage(&self, id: usize) -> &super::behavior::Usage {
        // IDs are allocated consecutively as modules are loaded.
        let index = self.units.partition_point(|unit| unit.offset < id) - 1;
        let owner = &self.units[index];
        &owner.module.program.usage[id - owner.offset - 1]
    }

    // A local Canvas gets a private copy of all linked handler state, including
    // the defining modules of imported callbacks. Bound the aggregate storage.
    pub fn check_instances(&self, at: Cursor<'_>, local: usize) -> Result<()> {
        if (1 + local) * self.slots > 1_048_576 {
            return Err(at.error("local Canvas instances exceed 1048576 state values per editor"));
        }
        Ok(())
    }

    // Each module owns a private scope per opened editor. A diamond import
    // has a single scope and a single range of globally unique callback IDs.
    pub fn emit(&self, live: &BTreeSet<usize>) -> String {
        if live.is_empty() {
            return String::new();
        }
        let mut cpp =
            String::from("#define MUD_CANVAS 1\nnamespace mud {\nstruct CanvasProgram {\n");
        let mut cases = String::new();

        for (i, unit) in self.units.iter().enumerate() {
            let p = &unit.module.program;
            // Importing a dial must not allocate the spectrum's history arrays.
            let mut fields = BTreeSet::new();
            let mut visible = BTreeSet::new();
            let mut methods = String::new();
            for (k, body) in p.bodies.iter().enumerate() {
                let id = unit.offset + k + 1;
                if !live.contains(&id) {
                    continue;
                }
                fields.extend(&p.usage[k].fields);
                if p.usage[k].draws {
                    visible.extend(&p.usage[k].fields);
                }
                methods += &format!("template<class C> void f{id}([[maybe_unused]] C& c) {body}\n");
                cases += &format!("case {id}: m{i}.f{id}(c);break;\n");
            }
            if methods.is_empty() {
                continue;
            }
            cpp += &format!("struct Scope{i} {{\n");
            for name in fields {
                cpp += &p.declarations[name];
                let paints = visible.contains(name);
                cpp += &format!("static constexpr bool visible_{name}={paints};\n");
            }
            cpp += &format!("{methods}}} m{i};\n");
        }
        cpp +=
            &format!("template<class C> void run(int id,C& c){{ switch(id){{{cases}}} }}\n}};\n");
        cpp.push_str("}\n");
        cpp
    }
}
