//! SPEC-0392 §895 调用实参具名/位置互转重构：
//! - `Add argument names to call`：为所有位置实参补全参数名（保留 `&` inout 标记），支持普通函数、方法、主构造器与枚举变体构造。
//! - `Remove argument names`：仅当全部实参与形参声明顺序一一对应时移除 `name = ` 前缀，守护乱序具名实参不被误改。

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::SourceUnitId,
    parser::{CallArgument, Expression, ParameterModeMarker, ParsedFile},
    source::{SourceId, SourceMap},
    type_checking::{CompilationUnitTypes, UnitExpressionId},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::{
    code_actions::{build_single_file_edits, ranges_overlap},
    definition::callable_signature_for_target,
    position_adapter::{PositionMappingError, span_range, utf16_position},
    rename::is_valid_rename_identifier,
};

struct MappedArg {
    arg_index: usize,
    param_index: usize,
    param_name: String,
}

/// 为与 `requested_range` 重叠的最内层可解析调用生成实参具名/位置互转重构。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_call_arg_name_refactors(
    typed: &CompilationUnitTypes,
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
    let exprs = parsed.ast().expressions();

    let mut best: Option<(usize, ExpressionId, &[CallArgument])> = None;
    for (expr_id, node) in exprs.iter() {
        let Expression::Call { arguments, .. } = node.payload() else {
            continue;
        };
        if arguments.is_empty() || node.span().source_id() != source_id {
            continue;
        }
        let call_range = span_range(sources, node.span())?;
        if !ranges_overlap(call_range, requested_range) {
            continue;
        }
        let span_len = node.span().len();
        if best.is_none_or(|(best_len, ..)| span_len < best_len) {
            best = Some((span_len, expr_id, arguments.as_slice()));
        }
    }

    let Some((_, expr_id, arguments)) = best else {
        return Ok(());
    };
    let Some(mapped) = resolve_call_argument_mapping(typed, source_unit, expr_id, arguments.len())
    else {
        return Ok(());
    };

    // 1. Add argument names to call (when >= 1 argument is positional).
    let has_positional = arguments.iter().any(|arg| arg.named_prefix.is_none());
    // 尾 lambda 位于 `)` 之外，既不能具名，也不允许前面的实参具名（Guide 07）。
    let has_trailing_lambda = exprs.get(expr_id).is_ok_and(|call| {
        arguments
            .last()
            .is_some_and(|arg| arg.span.end() == call.span().end())
    });
    if has_positional && !has_trailing_lambda {
        let mut edits = Vec::new();
        for item in &mapped {
            let Some(arg) = arguments.get(item.arg_index) else {
                continue;
            };
            if arg.named_prefix.is_some() {
                continue;
            }
            let pos = utf16_position(sources, source_id, arg.span.start())?;
            edits.push(TextEdit::new(
                Range::new(pos, pos),
                format!("{} = ", item.param_name),
            ));
        }
        if !edits.is_empty() {
            let edit = build_single_file_edits(uri, doc_version, edits, supports_document_changes);
            actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                title: "Add argument names to call".to_owned(),
                kind: Some(CodeActionKind::REFACTOR_REWRITE),
                edit: Some(edit),
                ..CodeAction::default()
            }));
        }
    }

    // 2. Remove argument names (only when >= 1 argument is named and every argument is already
    //    in exact parameter declaration order so removing names preserves binding semantics).
    let has_named = arguments.iter().any(|arg| arg.named_prefix.is_some());
    let in_declaration_order = mapped.iter().all(|item| item.arg_index == item.param_index);
    if has_named && in_declaration_order {
        let mut edits = Vec::new();
        let mut valid = true;
        for arg in arguments {
            let Some(prefix) = arg.named_prefix else {
                continue;
            };
            let rest_start = match arg.mode_marker {
                Some(
                    ParameterModeMarker::Own(s)
                    | ParameterModeMarker::Borrow(s)
                    | ParameterModeMarker::Inout(s),
                ) => s.start(),
                None => match exprs.get(arg.value) {
                    Ok(val_node) => val_node.span().start(),
                    Err(_) => {
                        valid = false;
                        break;
                    }
                },
            };
            if prefix.name_span.start() >= rest_start {
                valid = false;
                break;
            }
            let start_pos = utf16_position(sources, source_id, prefix.name_span.start())?;
            let end_pos = utf16_position(sources, source_id, rest_start)?;
            edits.push(TextEdit::new(Range::new(start_pos, end_pos), String::new()));
        }
        if valid && !edits.is_empty() {
            let edit = build_single_file_edits(uri, doc_version, edits, supports_document_changes);
            actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                title: "Remove argument names".to_owned(),
                kind: Some(CodeActionKind::REFACTOR_REWRITE),
                edit: Some(edit),
                ..CodeAction::default()
            }));
        }
    }

    Ok(())
}

fn resolve_call_argument_mapping(
    typed: &CompilationUnitTypes,
    source_unit: SourceUnitId,
    expr_id: ExpressionId,
    arg_count: usize,
) -> Option<Vec<MappedArg>> {
    let unit_expr = UnitExpressionId::new(source_unit, expr_id);

    if let Some(call) = typed.calls().iter().find(|c| c.expression() == unit_expr) {
        let callable = callable_signature_for_target(typed, call.target())?;
        if call.arguments().len() != arg_count {
            return None;
        }
        let mut out = Vec::with_capacity(arg_count);
        for arg in call.arguments() {
            let name = callable.parameters().get(arg.parameter_index())?.name()?;
            if !is_valid_rename_identifier(name) {
                return None;
            }
            out.push(MappedArg {
                arg_index: arg.argument_index(),
                param_index: arg.parameter_index(),
                param_name: name.to_owned(),
            });
        }
        return Some(out);
    }

    if let Some(ctor) = typed
        .constructions()
        .iter()
        .find(|c| c.expression() == unit_expr)
    {
        if ctor.arguments().len() != arg_count {
            return None;
        }
        let mut out = Vec::with_capacity(arg_count);
        for arg in ctor.arguments() {
            let name = arg.parameter_name();
            if !is_valid_rename_identifier(name) {
                return None;
            }
            out.push(MappedArg {
                arg_index: arg.evaluation_index(),
                param_index: arg.parameter_index(),
                param_name: name.to_owned(),
            });
        }
        return Some(out);
    }

    None
}
