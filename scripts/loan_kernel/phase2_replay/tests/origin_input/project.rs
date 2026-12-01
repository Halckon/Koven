//! 按项目文件和函数名称选定声明，再由该声明的 source unit 取得语法树。
use super::{Callee, Source, assemble, message};
use crate::host::with_snapshot;
use koven_offline_kernel::return_origin::{Input, OriginUnit, UnitLengths};
use lang_frontend::{
    analysis::{UnitNameSnapshot, UnitSourceDescriptor},
    name_resolution::SymbolKind,
    source::SourceMap,
    type_checking::CompilationUnitTypes,
};
use std::{ffi::OsStr, path::Path};

pub(crate) struct ProjectInput {
    pub(crate) input: Input<UnitLengths>,
    leaf_path: String,
    wrapper_path: String,
}

impl ProjectInput {
    pub(crate) fn path(&self, role: OriginUnit) -> &str {
        match role {
            OriginUnit::Leaf => &self.leaf_path,
            OriginUnit::Wrapper => &self.wrapper_path,
        }
    }
}

fn select<'a>(
    snap: &'a UnitNameSnapshot,
    typed: &'a CompilationUnitTypes,
    (path, name): (&str, &str),
) -> Result<(Source<'a>, Callee<'a>, usize), String> {
    let names = snap.names();
    for unit in names.index().source_units() {
        if snap
            .sources()
            .source_name(unit.source_id())
            .map_err(message)?
            != path
        {
            continue;
        }
        let mut candidates = names.index().declarations().iter().filter(|d| {
            d.source_unit() == unit.id() && d.kind() == SymbolKind::Function && d.name() == name
        });
        let decl = candidates
            .next()
            .ok_or_else(|| format!("missing function {name} in {path}"))?;
        if candidates.next().is_some() {
            return Err(format!("ambiguous function {name} in {path}"));
        }
        let parsed = snap
            .parsed_files()
            .get(decl.source_unit().index())
            .filter(|parsed| parsed.source_id() == unit.source_id())
            .ok_or("missing syntax for selected declaration")?;
        let source = Source {
            ast: parsed.ast(),
            names,
            typed,
            unit: decl.source_unit(),
        };
        let callee = source.callee(decl)?;
        let len = snap
            .sources()
            .source_text(parsed.source_id())
            .map_err(message)?
            .len();
        return Ok((source, callee, len));
    }
    Err(format!("missing project source {path}"))
}

pub(crate) fn from_project(
    files: [(&str, &str); 2],
    leaf: (&str, &str),
    wrapper: (&str, &str),
) -> Result<ProjectInput, String> {
    let mut sources = SourceMap::new();
    let mut descriptors = Vec::with_capacity(files.len());
    for (path, text) in files {
        let logical = path
            .strip_prefix("src/")
            .ok_or("expected a path under src/")?;
        if Path::new(logical).extension() != Some(OsStr::new("ko")) {
            return Err("expected a .ko project source".into());
        }
        let id = sources.add_source(path, text).map_err(message)?;
        descriptors.push(UnitSourceDescriptor::new("src", logical, id));
    }
    with_snapshot(sources, descriptors, |snap, typed| {
        let (leaf_source, leaf_fn, leaf_len) = select(snap, typed, leaf)?;
        let (wrapper_source, wrapper_fn, wrapper_len) = select(snap, typed, wrapper)?;
        if leaf_source.unit == wrapper_source.unit {
            return Err("leaf and wrapper must be declared in different files".into());
        }
        let lengths = UnitLengths {
            leaf: leaf_len,
            wrapper: wrapper_len,
        };
        let (input, _) = assemble(
            &leaf_source,
            &leaf_fn,
            &wrapper_source,
            &wrapper_fn,
            lengths,
        )?;
        Ok(ProjectInput {
            input,
            leaf_path: leaf.0.to_owned(),
            wrapper_path: wrapper.0.to_owned(),
        })
    })
}
