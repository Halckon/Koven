//! 按项目文件和函数名称选定声明，再由该声明的 source unit 取得语法树。
use super::{Callee, Source, assemble, caller::CallerBody, message};
use crate::host::with_snapshot;
use koven_offline_kernel::return_origin::{self, Input, OriginUnit, UnitLengths, caller};
use lang_frontend::{
    analysis::{UnitNameSnapshot, UnitSourceDescriptor},
    name_resolution::{CompilationUnitNames, SourceUnitId, SymbolKind, UnitDeclaration},
    source::SourceMap,
    type_checking::{BuiltinType, CompilationUnitTypes, UnitTypeId},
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

fn function_in<'a>(
    names: &'a CompilationUnitNames,
    unit: SourceUnitId,
    path: &str,
    name: &str,
) -> Result<&'a UnitDeclaration, String> {
    let mut candidates = names.index().declarations().iter().filter(|d| {
        d.source_unit() == unit && d.kind() == SymbolKind::Function && d.name() == name
    });
    let decl = candidates
        .next()
        .ok_or_else(|| format!("missing function {name} in {path}"))?;
    if candidates.next().is_some() {
        return Err(format!("ambiguous function {name} in {path}"));
    }
    Ok(decl)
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
        let decl = function_in(names, unit.id(), path, name)?;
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

fn with_project_origin<T>(
    files: [(&str, &str); 2],
    leaf: (&str, &str),
    wrapper: (&str, &str),
    project: impl FnOnce(
        &Source<'_>,
        &Callee<'_>,
        Input<UnitLengths>,
        Vec<UnitTypeId>,
    ) -> Result<T, String>,
) -> Result<T, String> {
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
        let (input, types) = assemble(
            &leaf_source,
            &leaf_fn,
            &wrapper_source,
            &wrapper_fn,
            lengths,
        )?;
        project(&wrapper_source, &wrapper_fn, input, types)
    })
}

pub(crate) fn from_project(
    files: [(&str, &str); 2],
    leaf: (&str, &str),
    wrapper: (&str, &str),
) -> Result<ProjectInput, String> {
    with_project_origin(files, leaf, wrapper, |_, _, input, _| {
        Ok(ProjectInput {
            input,
            leaf_path: leaf.0.to_owned(),
            wrapper_path: wrapper.0.to_owned(),
        })
    })
}

enum ProjectCaller {
    StraightLine,
    Branch,
}

fn with_project_caller<T>(
    files: [(&str, &str); 2],
    leaf: (&str, &str),
    wrapper: (&str, &str),
    caller_name: &str,
    binding: &str,
    caller_kind: ProjectCaller,
    project: impl FnOnce(
        &Source<'_>,
        &Callee<'_>,
        &return_origin::Proof<'_, UnitLengths>,
        CallerBody<'_>,
    ) -> Result<T, String>,
) -> Result<T, String> {
    with_project_origin(
        files,
        leaf,
        wrapper,
        |facts, callee, mut origin, mut types| {
            let declaration = function_in(facts.names, facts.unit, wrapper.0, caller_name)?;
            let guard = match caller_kind {
                ProjectCaller::StraightLine => {
                    let signature = facts.caller_signature(declaration)?;
                    if !signature.parameters().is_empty()
                        || !signature.type_parameters().is_empty()
                        || facts.typed.types().builtin(BuiltinType::Unit)
                            != Some(signature.return_type())
                    {
                        return Err("requires a parameterless concrete Unit caller".into());
                    }
                    None
                }
                ProjectCaller::Branch => facts.caller_guard(declaration)?,
            };
            let prefix =
                facts.caller_prefix(declaration, binding, guard, &mut types, &mut origin.types)?;
            let proof =
                return_origin::prove_units(&origin).map_err(|e| format!("callee origin: {e:?}"))?;
            // 出现第三形参时，assemble 已确认它是双出口 wrapper 的 Boolean 条件。
            let binding_callee = Callee {
                project_proof: Some(&proof),
                ..*callee
            };
            let actuals = facts.binding_arguments(&binding_callee, &prefix.binding)?;
            project(facts, callee, &proof, prefix.into_body(facts, actuals)?)
        },
    )
}

pub(crate) fn project_caller_outcome(
    files: [(&str, &str); 2],
    leaf: (&str, &str),
    wrapper: (&str, &str),
    caller_name: &str,
    binding: &str,
) -> Result<caller::Outcome, String> {
    with_project_caller(
        files,
        leaf,
        wrapper,
        caller_name,
        binding,
        ProjectCaller::StraightLine,
        |facts, _, proof, body| {
            let (input, order) = body.straight_line(facts)?;
            caller::check_in_wrapper(proof, &input, order).map_err(|e| format!("caller: {e:?}"))
        },
    )
}

pub(crate) fn project_branch_outcomes(
    files: [(&str, &str); 2],
    leaf: (&str, &str),
    wrapper: (&str, &str),
    caller_name: &str,
    binding: &str,
) -> Result<[caller::Outcome; 2], String> {
    with_project_caller(
        files,
        leaf,
        wrapper,
        caller_name,
        binding,
        ProjectCaller::Branch,
        |facts, callee, proof, body| {
            if callee.signature.parameters().len() != 3 {
                return Err("project branch requires a guarded two-exit wrapper".into());
            }
            body.branch_paths(facts, true, |input, order, scope| {
                caller::check_in_wrapper_at_scope_exit(proof, input, order, scope)
            })
        },
    )
}
