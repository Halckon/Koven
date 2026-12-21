//! 读取同一份通过语法、名称及基础 Phase 2 校验的源码快照。
mod entry;
pub(crate) mod standard;

use lang_frontend::{
    analysis::{UnitNameSnapshot, UnitSourceDescriptor, analyze_unit_names},
    name_resolution::{CompilationUnitNames, SymbolKind, UnitDeclaration},
    parser::SyntaxAst,
    source::{SourceId, SourceMap, Span as SourceSpan},
    type_checking::{
        CompilationUnitTypes, Copyability, TypeEnvironment, UnitConstantFacts, UnitTypeId,
        check_compilation_unit_types, standard_environments,
    },
};
use lang_frontend_kernel::input::{Span, TypeClass};
use std::path::Path;

pub(super) fn message(error: impl std::fmt::Display) -> String {
    error.to_string()
}

pub(super) fn bytes(span: SourceSpan) -> Span {
    Span {
        start: span.start(),
        end: span.end(),
    }
}

pub(super) fn type_class(
    typed: &CompilationUnitTypes,
    ty: UnitTypeId,
) -> Result<TypeClass, String> {
    match typed.copyability(ty) {
        Copyability::Copyable => Ok(TypeClass::Copyable),
        Copyability::MoveOnly => match typed.is_resource_type(ty) {
            Some(true) => Ok(TypeClass::LexicalResource),
            Some(false) => Ok(TypeClass::PureMoveOnly),
            None => Err("unresolved MoveOnly resource classification".into()),
        },
        _ => Err("unresolved value type".into()),
    }
}

pub(super) fn function<'a>(
    names: &'a CompilationUnitNames,
    name: &str,
) -> Result<&'a UnitDeclaration, String> {
    let [user] = names.index().source_units() else {
        return Err("function lookup requires a single source unit".into());
    };
    function_in_source(names, user.source_id(), name)
}

pub(super) fn function_in_source<'a>(
    names: &'a CompilationUnitNames,
    user: SourceId,
    name: &str,
) -> Result<&'a UnitDeclaration, String> {
    let mut candidates = names.index().declarations().iter().filter(|d| {
        d.name_span().source_id() == user && d.kind() == SymbolKind::Function && d.name() == name
    });
    let decl = candidates
        .next()
        .ok_or_else(|| format!("missing function {name}"))?;
    if candidates.next().is_some() {
        return Err(format!("ambiguous function {name}"));
    }
    Ok(decl)
}

pub(super) fn with_source<T>(
    source: &str,
    project: impl FnOnce(&SyntaxAst, &CompilationUnitNames, &CompilationUnitTypes) -> Result<T, String>,
) -> Result<T, String> {
    with_source_at(source, None, project)
}

pub(super) fn with_source_at<T>(
    source: &str,
    entry_path: Option<&Path>,
    project: impl FnOnce(&SyntaxAst, &CompilationUnitNames, &CompilationUnitTypes) -> Result<T, String>,
) -> Result<T, String> {
    let mut sources = SourceMap::new();
    let id = sources
        .add_source("phase2-replay.ko", source)
        .map_err(message)?;
    let project_user = |snap: &UnitNameSnapshot, typed: &CompilationUnitTypes| {
        let parsed = snap
            .parsed_files()
            .iter()
            .find(|p| p.source_id() == id)
            .ok_or("missing user source in the analyzed snapshot")?;
        project(parsed.ast(), snap.names(), typed)
    };
    if let Some(path) = entry_path {
        let (name_env, type_env) = standard_environments();
        let snap = entry::snapshot(sources, id, path, name_env)?;
        return with_validated_types(snap, &type_env, project_user);
    }
    with_snapshot(
        sources,
        vec![UnitSourceDescriptor::memory_document(id)],
        project_user,
    )
}

/// 带标准源码的单元中，被分析文件的语法树、名称与基础类型（见 `standard`）。
#[allow(dead_code)]
pub(super) fn with_standard_source<T>(
    source: &str,
    file_name: &str,
    project: impl FnOnce(
        &SyntaxAst,
        &CompilationUnitNames,
        &CompilationUnitTypes,
        SourceId,
    ) -> Result<T, String>,
) -> Result<T, String> {
    with_unit(standard::standard_unit(source, file_name)?, project)
}

/// 同 `with_standard_source`，被分析文件是取代 `ranges.ko` 的受信源码（见 `standard::replacing_ranges`）。
#[allow(dead_code)]
pub(super) fn with_trusted_ranges<T>(
    ranges: &str,
    project: impl FnOnce(
        &SyntaxAst,
        &CompilationUnitNames,
        &CompilationUnitTypes,
        SourceId,
    ) -> Result<T, String>,
) -> Result<T, String> {
    with_unit(standard::replacing_ranges(ranges)?, project)
}

fn with_unit<T>(
    unit: standard::StandardUnit,
    project: impl FnOnce(
        &SyntaxAst,
        &CompilationUnitNames,
        &CompilationUnitTypes,
        SourceId,
    ) -> Result<T, String>,
) -> Result<T, String> {
    let user = unit.user;
    with_validated_types(unit.snapshot, &unit.types, |snap, typed| {
        let parsed = snap
            .parsed_files()
            .iter()
            .find(|p| p.source_id() == user)
            .ok_or("missing user source in the analyzed snapshot")?;
        project(parsed.ast(), snap.names(), typed, user)
    })
}

/// 在同一组文件上取得已验证的名称和基础类型，所有表达式身份均来自这份快照。
pub(super) fn with_snapshot<T>(
    sources: SourceMap,
    descriptors: Vec<UnitSourceDescriptor>,
    project: impl FnOnce(&UnitNameSnapshot, &CompilationUnitTypes) -> Result<T, String>,
) -> Result<T, String> {
    let (name_env, type_env) = standard_environments();
    let snap = analyze_unit_names(sources, descriptors, name_env).map_err(message)?;
    with_validated_types(snap, &type_env, project)
}

/// 用本轮输入完成基础定型。调用方仍须为所需能力验证完整类型产物。
pub(super) fn checked_types(
    snap: &UnitNameSnapshot,
    type_env: &TypeEnvironment,
) -> Result<CompilationUnitTypes, String> {
    for parsed in snap.parsed_files() {
        if !parsed.diagnostics().is_empty() {
            return Err(format!("syntax diagnostics: {:?}", parsed.diagnostics()));
        }
    }
    let names = snap.names();
    if !names.diagnostics().is_empty() {
        return Err(format!("source diagnostics: {:?}", names.diagnostics()));
    }
    let typed = check_compilation_unit_types(
        snap.sources(),
        &snap.inputs(),
        snap.validated_names().ok_or("names did not validate")?,
        type_env,
    )
    .map_err(message)?;
    if !typed.diagnostics().is_empty() {
        return Err(format!("type diagnostics: {:?}", typed.diagnostics()));
    }
    Ok(typed)
}

fn with_validated_types<T>(
    snap: UnitNameSnapshot,
    type_env: &TypeEnvironment,
    project: impl FnOnce(&UnitNameSnapshot, &CompilationUnitTypes) -> Result<T, String>,
) -> Result<T, String> {
    let typed = checked_types(&snap, type_env)?;
    // 含常量声明或读取的单元不发布基础视图，改走独立的常量能力（前端
    // `check_compilation_unit_constant_ownership` 判定同一单元）。常量读取每次物化新值，投影中与
    // 字面量相同。
    // 投影按 `constant_facts` 判断所走的能力，须与实际通过的验证一致。
    match typed.validate() {
        Ok(validated) if constant_facts(validated.types()).is_none() => {
            project(&snap, validated.types())
        }
        Err(typed) => {
            let constants = (*typed)
                .validate_constants()
                .map_err(|_| "incomplete basic Phase 2 facts")?;
            if constant_facts(constants.types()).is_none() {
                return Err("constant capability without constant facts".into());
            }
            project(&snap, constants.types())
        }
        Ok(_) => Err("basic unit with constant facts".into()),
    }
}

/// 单元的常量事实；含常量声明或读取时前端走独立的常量能力（`constant_control`），否则为 None。
pub(crate) fn constant_facts(typed: &CompilationUnitTypes) -> Option<&UnitConstantFacts> {
    typed
        .constants()
        .filter(|c| !c.declarations().is_empty() || !c.uses().is_empty())
}
