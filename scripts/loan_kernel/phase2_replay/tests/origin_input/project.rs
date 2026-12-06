//! 按项目文件和函数名称选定声明，再由该声明的 source unit 取得语法树。
use super::{Callee, Source, assemble, caller::CallerBody, message};
use crate::host::with_snapshot;
use koven_offline_kernel::return_origin::{self, Input, OriginUnit, UnitLengths, caller};
use lang_frontend::{
    analysis::{UnitNameSnapshot, UnitSourceDescriptor},
    name_resolution::{CompilationUnitNames, SourceUnitId, SymbolKind, UnitDeclaration},
    source::SourceMap,
    type_checking::{CompilationUnitTypes, UnitTypeId},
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
) -> Result<(Source<'a>, &'a UnitDeclaration, usize), String> {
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
        let len = snap
            .sources()
            .source_text(parsed.source_id())
            .map_err(message)?
            .len();
        return Ok((source, decl, len));
    }
    Err(format!("missing project source {path}"))
}

fn with_project_origin<T, const N: usize>(
    files: [(&str, &str); N],
    leaf: (&str, &str),
    wrapper: (&str, &str),
    project: impl FnOnce(
        &UnitNameSnapshot,
        &CompilationUnitTypes,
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
        let (leaf_source, leaf_decl, leaf_len) = select(snap, typed, leaf)?;
        let leaf_fn = leaf_source.callee(leaf_decl)?;
        let (wrapper_source, wrapper_decl, wrapper_len) = select(snap, typed, wrapper)?;
        let wrapper_fn = wrapper_source.callee(wrapper_decl)?;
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
        project(snap, typed, &wrapper_fn, input, types)
    })
}

pub(crate) fn from_project(
    files: [(&str, &str); 2],
    leaf: (&str, &str),
    wrapper: (&str, &str),
) -> Result<ProjectInput, String> {
    with_project_origin(files, leaf, wrapper, |_, _, _, input, _| {
        Ok(ProjectInput {
            input,
            leaf_path: leaf.0.to_owned(),
            wrapper_path: wrapper.0.to_owned(),
        })
    })
}

pub(crate) fn project_caller_outcome(
    files: [(&str, &str); 2],
    leaf: (&str, &str),
    wrapper: (&str, &str),
    caller_name: &str,
    binding: &str,
) -> Result<caller::Outcome, String> {
    project_caller_in(files, leaf, wrapper, (wrapper.0, caller_name), binding)
}

/// 两文件时调用方位于 wrapper。三文件时各角色独占一份源码，消费形参和事件同属调用方。
pub(crate) fn project_caller_in<const N: usize>(
    files: [(&str, &str); N],
    leaf: (&str, &str),
    wrapper: (&str, &str),
    caller: (&str, &str),
    binding: &str,
) -> Result<caller::Outcome, String> {
    match N {
        2 if caller.0 == wrapper.0 => (),
        3 if caller.0 != leaf.0 && caller.0 != wrapper.0 => (),
        _ => return Err("expected the caller in the wrapper or a separate third file".into()),
    }
    with_project_caller(
        files,
        leaf,
        wrapper,
        caller,
        binding,
        true,
        |facts, _, proof, body, caller_len| {
            let (input, order) = body.straight_input(facts)?;
            caller::check_in_caller_file(proof, &input, order, caller_len)
                .map_err(|e| format!("caller: {e:?}"))
        },
    )
}

/// 调用方位于双出口 wrapper 所在文件，借用绑定之后只有一个显式 if/else，两条路径都延续到调用方作用域出口。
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
        (wrapper.0, caller_name),
        binding,
        false,
        |facts, callee, proof, body, _| {
            if callee.signature.parameters().len() != 3 {
                return Err("project branch requires a guarded two-exit wrapper".into());
            }
            body.branch_paths(facts, true, |input, order, scope| {
                caller::check_in_wrapper_at_scope_exit(proof, input, order, scope)
            })
        },
    )
}

/// 先由被调方建立项目证明，再从所选调用方文件取得借用绑定之后的语句，交给具体路径形态核对。
/// 直线调用方在读取函数体和建立证明之前先拒绝带条件形参的签名。
fn with_project_caller<const N: usize, T>(
    files: [(&str, &str); N],
    leaf: (&str, &str),
    wrapper: (&str, &str),
    caller: (&str, &str),
    binding: &str,
    straight: bool,
    project: impl FnOnce(
        &Source<'_>,
        &Callee<'_>,
        &return_origin::Proof<'_, UnitLengths>,
        CallerBody<'_>,
        usize,
    ) -> Result<T, String>,
) -> Result<T, String> {
    with_project_origin(
        files,
        leaf,
        wrapper,
        |snap, typed, callee, mut origin, mut types| {
            let (facts, declaration, caller_len) = select(snap, typed, caller)?;
            if straight && facts.caller_guard(declaration)?.is_some() {
                return Err("requires a parameterless straight-line caller".into());
            }
            let prefix =
                facts.caller_prefix(declaration, binding, &mut types, &mut origin.types)?;
            let proof =
                return_origin::prove_units(&origin).map_err(|e| format!("callee origin: {e:?}"))?;
            // 出现第三形参时，assemble 已确认它是双出口 wrapper 的 Boolean 条件。
            let binding_callee = Callee {
                project_proof: Some(&proof),
                ..*callee
            };
            let body = prefix.into_body(&facts, &binding_callee)?;
            project(&facts, callee, &proof, body, caller_len)
        },
    )
}
