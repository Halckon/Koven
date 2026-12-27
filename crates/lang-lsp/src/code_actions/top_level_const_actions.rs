//! SPEC-0392 §887：`L0167`（顶层运行时值声明）QuickFix——在常量类型与常量表达式合法时转换为 `const val`。

use std::collections::BTreeSet;

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::{
        CompilationUnitNames, Namespace, SourceUnitId, SymbolKind, UnitReferenceTarget,
        UnitSymbolId,
    },
    parser::{Expression, Item, LiteralKind, NameMarker, ParsedFile, StringPart, VariableKind},
    source::{SourceId, SourceMap},
    type_checking::{
        BuiltinType, CompilationUnitTypes, UnitExpressionId, UnitTypeId, UnitTypeKind,
    },
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::{
    position_adapter::{PositionMappingError, span_range},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

use super::{build_single_file_edit, ranges_overlap};

const UNSUPPORTED_TOP_LEVEL_RUNTIME_VALUE_CODE: &str = "L0167";

/// 针对 `L0167` 将符合常量类型与常量表达式要求的顶层 `val` / `var` 转换为 `const val`。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_top_level_const_l0167_quickfixes(
    snapshot: &UnitAnalysisSnapshot,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    sources: &SourceMap,
    source_unit: SourceUnitId,
    source_id: SourceId,
    uri: &Uri,
    doc_version: Option<i32>,
    requested_range: Range,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    let mut handled: BTreeSet<(usize, usize)> = BTreeSet::new();

    for diag in snapshot.diagnostics() {
        if diag.code().to_string() != UNSUPPORTED_TOP_LEVEL_RUNTIME_VALUE_CODE
            || diag.primary_span().source_id() != source_id
        {
            continue;
        }
        let primary = diag.primary_span();
        let diag_range = span_range(sources, primary)?;
        if !ranges_overlap(diag_range, requested_range) {
            continue;
        }
        if !handled.insert((primary.start(), primary.end())) {
            continue;
        }

        let Some((kind, name_span, initializer)) = find_top_level_variable(parsed, primary) else {
            continue;
        };
        if !matches!(kind, VariableKind::Val | VariableKind::Var) {
            continue;
        }

        let var_ty = resolve_variable_type(typed, names, source_unit, name_span, initializer);
        let Some(ty) = var_ty else {
            continue;
        };
        if !is_allowed_const_type(typed, ty) {
            continue;
        }
        if !is_const_evaluable_expr(parsed, names, source_unit, initializer, 0) {
            continue;
        }

        let title = match kind {
            VariableKind::Val => "Add 'const' modifier".to_owned(),
            VariableKind::Var => "Change to 'const val'".to_owned(),
            VariableKind::BorrowVal(_) | VariableKind::BorrowVar(_) => continue,
        };
        let edit = build_single_file_edit(
            uri,
            doc_version,
            TextEdit::new(diag_range, "const val".to_owned()),
            supports_document_changes,
        );
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title,
            kind: Some(CodeActionKind::QUICKFIX),
            is_preferred: Some(true),
            edit: Some(edit),
            ..CodeAction::default()
        }));
    }

    Ok(())
}

fn find_top_level_variable(
    parsed: &ParsedFile,
    keyword_span: lang_frontend::source::Span,
) -> Option<(VariableKind, lang_frontend::source::Span, ExpressionId)> {
    for (_, node) in parsed.ast().items().iter() {
        if node.span().start() != keyword_span.start() {
            continue;
        }
        let Item::Variable {
            kind,
            name: NameMarker::Present(name_span),
            initializer,
            ..
        } = *node.payload()
        else {
            continue;
        };
        return Some((kind, name_span, initializer));
    }
    None
}

fn resolve_variable_type(
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    source_unit: SourceUnitId,
    name_span: lang_frontend::source::Span,
    initializer: ExpressionId,
) -> Option<UnitTypeId> {
    if let Some(unit_names) = names
        .source_units()
        .iter()
        .find(|u| u.source_unit() == source_unit)
        && let Some(sym) = unit_names
            .resolution()
            .symbols()
            .iter()
            .find(|s| s.span() == name_span)
        && let Some(ty) = typed.symbol_type(UnitSymbolId::new(source_unit, sym.id()))
    {
        return Some(ty);
    }
    typed.expression_type(UnitExpressionId::new(source_unit, initializer))
}

fn is_allowed_const_type(typed: &CompilationUnitTypes, ty: UnitTypeId) -> bool {
    match typed.types().get(ty) {
        Some(UnitTypeKind::IntegerLiteral(_)) => true,
        Some(UnitTypeKind::Builtin(b)) => matches!(
            b,
            BuiltinType::Boolean
                | BuiltinType::Byte
                | BuiltinType::Short
                | BuiltinType::Int
                | BuiltinType::Long
                | BuiltinType::UByte
                | BuiltinType::UShort
                | BuiltinType::UInt
                | BuiltinType::ULong
                | BuiltinType::Float
                | BuiltinType::Double
                | BuiltinType::Char
                | BuiltinType::String
        ),
        _ => false,
    }
}

fn is_const_evaluable_expr(
    parsed: &ParsedFile,
    names: &CompilationUnitNames,
    source_unit: SourceUnitId,
    expr_id: ExpressionId,
    depth: usize,
) -> bool {
    if depth > 32 {
        return false;
    }
    let Ok(node) = parsed.ast().expressions().get(expr_id) else {
        return false;
    };
    match node.payload() {
        Expression::Literal(kind) => !matches!(kind, LiteralKind::Null),
        Expression::String { parts } => parts.iter().all(|part| match part {
            StringPart::Text(_) => true,
            StringPart::Interpolation { expression, .. } => {
                is_const_evaluable_expr(parsed, names, source_unit, *expression, depth + 1)
            }
            StringPart::Error(_) => false,
        }),
        Expression::Group { expression } => {
            is_const_evaluable_expr(parsed, names, source_unit, *expression, depth + 1)
        }
        Expression::Prefix { operand, .. } => {
            is_const_evaluable_expr(parsed, names, source_unit, *operand, depth + 1)
        }
        Expression::Binary { left, right, .. } => {
            is_const_evaluable_expr(parsed, names, source_unit, *left, depth + 1)
                && is_const_evaluable_expr(parsed, names, source_unit, *right, depth + 1)
        }
        Expression::Name => reference_is_constant(names, source_unit, node.span()),
        Expression::Member { name_span, .. } => {
            reference_is_constant(names, source_unit, *name_span)
        }
        _ => false,
    }
}

fn reference_is_constant(
    names: &CompilationUnitNames,
    source_unit: SourceUnitId,
    span: lang_frontend::source::Span,
) -> bool {
    let Some(reference) = names.references().iter().find(|r| {
        r.source_unit() == source_unit
            && r.span() == span
            && r.namespace() == Some(Namespace::Value)
    }) else {
        return false;
    };
    match reference.target() {
        UnitReferenceTarget::Symbol(sym) => names
            .source_units()
            .get(sym.source_unit().index())
            .and_then(|u| u.resolution().symbols().get(sym.symbol().index()))
            .is_some_and(|s| s.kind() == SymbolKind::Constant),
        UnitReferenceTarget::Declaration(decl_id) => {
            let Some(decl) = names.index().declarations().get(decl_id.index()) else {
                return false;
            };
            names
                .source_units()
                .get(decl.source_unit().index())
                .and_then(|u| {
                    u.resolution()
                        .symbols()
                        .iter()
                        .find(|s| s.span() == decl.name_span())
                })
                .is_some_and(|s| s.kind() == SymbolKind::Constant)
        }
        _ => false,
    }
}
