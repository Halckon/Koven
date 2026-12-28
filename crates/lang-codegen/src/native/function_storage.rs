//! 函数值存入容器、字段或混用布局的 `Result`（ADR-0034 延后）时，把降级失败说明为带位置的结构化诊断。
//!
//! 每个闭包有自己的布局，目标上还没有统一的存储表示。此处只解释已经发生的失败，
//! 不参与准入，也不改变错误种类。

use lang_frontend::{
    diagnostic::{Diagnostic, Severity, codes},
    name_resolution::SourceUnitInput,
    source::{SourceMap, Span},
    type_checking::{CompilationUnitTypes, UnitExpressionId, UnitTypeId, UnitTypeKind},
};

use super::{NativeObjectError, NativeObjectErrorKind};

/// 失败位置落在某个函数值存储处时附上 L0145；其他失败原样返回。
pub(super) fn explain(
    mut error: NativeObjectError,
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    typed: &CompilationUnitTypes,
) -> NativeObjectError {
    if error.diagnostic.is_none()
        && matches!(
            error.kind,
            NativeObjectErrorKind::UnsupportedSource | NativeObjectErrorKind::InvalidModel
        )
        && let Some(failed) = error.span
        && let Some(primary) = storage_site(failed, inputs, typed)
        && let Some(diagnostic) = unsupported_storage(sources, primary)
    {
        error.span = Some(primary);
        error.diagnostic = Some(Box::new(diagnostic));
    }
    error
}

/// 与失败位置重叠的构造表达式；失败落在字段声明上时，取源码顺序中首个存入函数值的构造。
fn storage_site(
    failed: Span,
    inputs: &[SourceUnitInput<'_>],
    typed: &CompilationUnitTypes,
) -> Option<Span> {
    let stores = |ty| stores_function(typed, ty);
    let containers = typed
        .container_constructions()
        .iter()
        .filter(|site| stores(site.element_type()))
        .map(|site| site.expression());
    let maps = typed
        .map_constructions()
        .iter()
        .filter(|site| stores(site.value_type()))
        .map(|site| site.expression());
    let nominals = typed
        .constructions()
        .iter()
        .filter(|site| {
            site.arguments()
                .iter()
                .any(|argument| stores(argument.parameter_type()))
        })
        .map(|site| site.expression());
    let mut sites: Vec<_> = containers
        .chain(maps)
        .chain(nominals)
        .filter_map(|expression| {
            let span = expression_span(inputs, expression)?;
            Some((expression.source_unit().index(), span))
        })
        .collect();
    sites.sort_by_key(|(unit, span)| (*unit, span.start(), span.end()));
    let mut sites = sites.into_iter().map(|(_, span)| span);
    let first = sites.clone().next();
    sites
        .find(|span| {
            span.source_id() == failed.source_id()
                && span.start() < failed.end()
                && failed.start() < span.end()
        })
        .or_else(|| {
            is_field_declaration(typed, failed)
                .then_some(first)
                .flatten()
        })
}

fn stores_function(typed: &CompilationUnitTypes, ty: UnitTypeId) -> bool {
    match typed.types().get(ty) {
        Some(UnitTypeKind::Function { .. }) => true,
        Some(UnitTypeKind::Nullable(inner)) => stores_function(typed, *inner),
        _ => false,
    }
}

fn expression_span(inputs: &[SourceUnitInput<'_>], expression: UnitExpressionId) -> Option<Span> {
    let input = inputs.get(expression.source_unit().index())?;
    let node = input
        .parsed()
        .ast()
        .expressions()
        .get(expression.expression());
    node.ok().map(|node| node.span())
}

/// 失败位置是否为函数类型（或由类型参数代入函数类型）的字段或枚举载荷声明。
fn is_field_declaration(typed: &CompilationUnitTypes, failed: Span) -> bool {
    let holds = |ty| {
        stores_function(typed, ty)
            || matches!(typed.types().get(ty), Some(UnitTypeKind::TypeParameter(_)))
    };
    typed
        .signatures()
        .declarations()
        .iter()
        .filter_map(|declaration| declaration.nominal())
        .any(|nominal| {
            nominal
                .fields()
                .iter()
                .chain(nominal.enum_cases().iter().flat_map(|case| case.payloads()))
                .any(|field| field.span() == failed && holds(field.ty()))
        })
}

fn unsupported_storage(sources: &SourceMap, primary: Span) -> Option<Diagnostic> {
    let code = codes::catalog().ok()?.resolve(codes::TARGET_LAYOUT).ok()?;
    let mut diagnostic = Diagnostic::new(
        sources,
        Severity::Error,
        code,
        "当前编译目标还不能在此处存储函数值",
        primary,
    )
    .ok()?;
    diagnostic
        .add_note("每个闭包有自己的布局；容器、字段以及混用不同闭包的 `Result` 暂不支持，请直接传递或调用该函数值")
        .ok()?;
    Some(diagnostic)
}
