//! SPEC-0392 §926: 控制流（`for`/`in`、`when`）与类型测试/强转运算符（`is`/`!is`/`as`/`as?`）富悬停。

use lang_frontend::{
    name_resolution::{CompilationUnitNames, SourceUnitId, UnitSymbolId},
    parser::{
        CastOperator, Expression, ForBinding, NameMarker, ParsedFile, Statement, WhenCondition,
    },
    source::Span,
    type_checking::{CompilationUnitTypes, UnitExpressionId, UnitTypeRefId},
};
use lsp_types::{Hover, HoverContents, MarkupContent, MarkupKind};

use crate::{
    ide_features::format_unit_type,
    position_adapter::{PositionMappingError, span_range},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

/// 当悬停位于 `for`/`in`、`when`、`is`/`!is` 或 `as`/`as?` 运算符范围时返回富 Markdown 悬停说明。
pub(super) fn construct_hover_at(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    parsed: &ParsedFile,
    text: &str,
    offset: usize,
) -> Result<Option<Hover>, PositionMappingError> {
    let Some(typed) = snapshot.typed() else {
        return Ok(None);
    };
    let sources = snapshot.name_snapshot().sources();
    let names = snapshot.name_snapshot().names();

    if let Some((span, md)) = type_test_or_cast_hover(parsed, typed, names, source_unit, offset)
        .or_else(|| for_loop_hover(parsed, typed, names, source_unit, text, offset))
        .or_else(|| when_keyword_hover(parsed, typed, names, source_unit, offset))
    {
        let range = span_range(sources, span)?;
        return Ok(Some(Hover {
            contents: HoverContents::Markup(MarkupContent {
                kind: MarkupKind::Markdown,
                value: md,
            }),
            range: Some(range),
        }));
    }
    Ok(None)
}

fn contains_offset(span: Span, offset: usize) -> bool {
    span.start() <= offset && offset < span.end()
}

fn type_test_or_cast_hover(
    parsed: &ParsedFile,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    source_unit: SourceUnitId,
    offset: usize,
) -> Option<(Span, String)> {
    for (expr_id, node) in parsed.ast().expressions().iter() {
        match node.payload() {
            Expression::TypeTest {
                expression,
                negated,
                operator_span,
                type_ref,
            } if contains_offset(*operator_span, offset) => {
                let op = if *negated { "!is" } else { "is" };
                let src_ty = typed
                    .expression_type(UnitExpressionId::new(source_unit, *expression))
                    .and_then(|ty| format_unit_type(ty, typed, names))
                    .unwrap_or_else(|| "?".to_owned());
                let dst_ty = typed
                    .type_ref_type(UnitTypeRefId::new(source_unit, *type_ref))
                    .and_then(|ty| format_unit_type(ty, typed, names))
                    .unwrap_or_else(|| "?".to_owned());
                let desc = if *negated {
                    format!(
                        "Negated type check testing whether `{src_ty}` is not `{dst_ty}` (result: `Boolean`)."
                    )
                } else {
                    format!(
                        "Type check testing whether `{src_ty}` is `{dst_ty}` (result: `Boolean`)."
                    )
                };
                let md = format!("```koven\n{op}: ({src_ty}) -> Boolean\n```\n\n{desc}");
                return Some((*operator_span, md));
            }
            Expression::Cast {
                expression,
                operator,
                operator_span,
                type_ref,
            } if contains_offset(*operator_span, offset) => {
                let (op, label) = match operator {
                    CastOperator::As => ("as", "Checked cast"),
                    CastOperator::SafeAs => ("as?", "Safe cast"),
                };
                let src_ty = typed
                    .expression_type(UnitExpressionId::new(source_unit, *expression))
                    .and_then(|ty| format_unit_type(ty, typed, names))
                    .unwrap_or_else(|| "?".to_owned());
                let target_ty = typed
                    .type_ref_type(UnitTypeRefId::new(source_unit, *type_ref))
                    .and_then(|ty| format_unit_type(ty, typed, names))
                    .unwrap_or_else(|| "?".to_owned());
                let res_ty = typed
                    .expression_type(UnitExpressionId::new(source_unit, expr_id))
                    .and_then(|ty| format_unit_type(ty, typed, names))
                    .unwrap_or_else(|| match operator {
                        CastOperator::As => target_ty.clone(),
                        CastOperator::SafeAs => format!("{target_ty}?"),
                    });
                let md = format!(
                    "```koven\n{op}: ({src_ty}) -> {res_ty}\n```\n\n{label} from `{src_ty}` to `{target_ty}` (result: `{res_ty}`)."
                );
                return Some((*operator_span, md));
            }
            Expression::When {
                subject, entries, ..
            } => {
                for entry in entries {
                    for cond in &entry.conditions {
                        if let WhenCondition::TypeTest {
                            operator_span,
                            negated,
                            type_ref,
                        } = cond
                            && contains_offset(*operator_span, offset)
                        {
                            let op = if *negated { "!is" } else { "is" };
                            let src_ty = subject
                                .and_then(|s| {
                                    typed.expression_type(UnitExpressionId::new(source_unit, s))
                                })
                                .and_then(|ty| format_unit_type(ty, typed, names))
                                .unwrap_or_else(|| "?".to_owned());
                            let dst_ty = typed
                                .type_ref_type(UnitTypeRefId::new(source_unit, *type_ref))
                                .and_then(|ty| format_unit_type(ty, typed, names))
                                .unwrap_or_else(|| "?".to_owned());
                            let md = format!(
                                "```koven\n{op}: ({src_ty}) -> Boolean\n```\n\n`when` type test matching `{src_ty}` against `{dst_ty}` (result: `Boolean`)."
                            );
                            return Some((*operator_span, md));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn for_loop_hover(
    parsed: &ParsedFile,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    source_unit: SourceUnitId,
    text: &str,
    offset: usize,
) -> Option<(Span, String)> {
    let unit_names = names
        .source_units()
        .iter()
        .find(|u| u.source_unit() == source_unit)?;

    for (_, node) in parsed.ast().statements().iter() {
        let Statement::For {
            keyword_span,
            binding,
            in_span,
            source,
            ..
        } = node.payload()
        else {
            continue;
        };
        let matched = if contains_offset(*keyword_span, offset) {
            *keyword_span
        } else if contains_offset(*in_span, offset) {
            *in_span
        } else {
            continue;
        };

        let iter_ty = typed
            .expression_type(UnitExpressionId::new(source_unit, *source))
            .and_then(|ty| format_unit_type(ty, typed, names))
            .unwrap_or_else(|| "?".to_owned());

        let format_marker = |marker: &NameMarker| -> String {
            let NameMarker::Present(span) = marker else {
                return "_".to_owned();
            };
            let raw_name = text.get(span.start()..span.end()).unwrap_or("_");
            if let Some(sym) = unit_names
                .resolution()
                .symbols()
                .iter()
                .find(|s| s.span() == *span)
                && let Some(ty) = typed
                    .symbol_type(UnitSymbolId::new(source_unit, sym.id()))
                    .and_then(|t| format_unit_type(t, typed, names))
            {
                format!("{raw_name}: {ty}")
            } else {
                raw_name.to_owned()
            }
        };

        let binding_summary = match binding {
            ForBinding::Name(m) => format_marker(m),
            ForBinding::Destructuring { names: markers, .. } => {
                let parts: Vec<String> = markers.iter().map(format_marker).collect();
                format!("({})", parts.join(", "))
            }
        };

        let md = format!(
            "```koven\nfor ({binding_summary} in {iter_ty})\n```\n\nIterates over `{iter_ty}` binding `{binding_summary}`."
        );
        return Some((matched, md));
    }
    None
}

fn when_keyword_hover(
    parsed: &ParsedFile,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    source_unit: SourceUnitId,
    offset: usize,
) -> Option<(Span, String)> {
    for (expr_id, node) in parsed.ast().expressions().iter() {
        let Expression::When {
            keyword_span,
            subject,
            entries,
        } = node.payload()
        else {
            continue;
        };
        if !contains_offset(*keyword_span, offset) {
            continue;
        }
        let subj_ty = subject
            .and_then(|s| typed.expression_type(UnitExpressionId::new(source_unit, s)))
            .and_then(|ty| format_unit_type(ty, typed, names));
        let res_ty = typed
            .expression_type(UnitExpressionId::new(source_unit, expr_id))
            .and_then(|ty| format_unit_type(ty, typed, names))
            .unwrap_or_else(|| "Unit".to_owned());
        let header = match &subj_ty {
            Some(s) => format!("when ({s}): {res_ty}"),
            None => format!("when: {res_ty}"),
        };
        let n = entries.len();
        let word = if n == 1 { "branch" } else { "branches" };
        let has_else = entries.iter().any(|e| e.else_span.is_some());
        let suffix = if has_else { " (with `else`)" } else { "" };
        let md = format!(
            "```koven\n{header}\n```\n\n`when` expression with {n} {word}{suffix}, returning `{res_ty}`."
        );
        return Some((*keyword_span, md));
    }
    None
}
