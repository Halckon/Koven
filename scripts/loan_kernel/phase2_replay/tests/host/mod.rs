//! 读取同一份通过语法、名称及基础 Phase 2 校验的源码快照。
use koven_offline_kernel::input::{Span, TypeClass};
use lang_frontend::{
    analysis::{UnitNameSnapshot, UnitSourceDescriptor, analyze_unit_names},
    name_resolution::{CompilationUnitNames, SymbolKind, UnitDeclaration},
    parser::SyntaxAst,
    source::{SourceMap, Span as SourceSpan},
    type_checking::{
        CompilationUnitTypes, Copyability, UnitTypeId, check_compilation_unit_types,
        standard_environments,
    },
};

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
    let mut candidates = names
        .index()
        .declarations()
        .iter()
        .filter(|d| d.kind() == SymbolKind::Function && d.name() == name);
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
    let mut sources = SourceMap::new();
    let id = sources
        .add_source("phase2-replay.ko", source)
        .map_err(message)?;
    with_snapshot(
        sources,
        vec![UnitSourceDescriptor::memory_document(id)],
        |snap, typed| {
            let [parsed] = snap.parsed_files() else {
                return Err("requires a single source file".into());
            };
            project(parsed.ast(), snap.names(), typed)
        },
    )
}

/// 在同一组文件上取得已验证的名称和基础类型，所有表达式身份均来自这份快照。
pub(super) fn with_snapshot<T>(
    sources: SourceMap,
    descriptors: Vec<UnitSourceDescriptor>,
    project: impl FnOnce(&UnitNameSnapshot, &CompilationUnitTypes) -> Result<T, String>,
) -> Result<T, String> {
    let (name_env, type_env) = standard_environments();
    let snap = analyze_unit_names(sources, descriptors, name_env).map_err(message)?;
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
        &type_env,
    )
    .map_err(message)?;
    if !typed.diagnostics().is_empty() {
        return Err(format!("type diagnostics: {:?}", typed.diagnostics()));
    }
    let validated = typed
        .validate()
        .map_err(|_| "incomplete basic Phase 2 facts")?;
    project(&snap, validated.types())
}
