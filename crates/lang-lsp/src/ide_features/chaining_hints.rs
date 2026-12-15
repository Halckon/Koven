//! SPEC-0392 §934: 多行链式调用中间类型 `textDocument/inlayHint`。
//!
//! 仅对跨越至少两行的成员/方法链在每行最后一个链步末尾显示推导结果类型；单行链保持静默。

use std::collections::{BTreeMap, BTreeSet};

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::{CompilationUnitNames, SourceUnitId},
    parser::{Expression, ParsedFile},
    source::SourceMap,
    type_checking::{BuiltinType, CompilationUnitTypes, UnitExpressionId, UnitTypeKind},
};
use lsp_types::{InlayHint, InlayHintKind, InlayHintLabel, Position, Range};

use super::{format_unit_type, position_in_range};
use crate::position_adapter::{PositionMappingError, span_range};

pub(super) fn add_chaining_hints(
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    sources: &SourceMap,
    source_unit: SourceUnitId,
    range: Range,
    hints: &mut Vec<InlayHint>,
) -> Result<(), PositionMappingError> {
    let exprs = parsed.ast().expressions();
    let mut callee_exprs: BTreeSet<usize> = BTreeSet::new();
    for (_, node) in exprs.iter() {
        if let Expression::Call { callee, .. } = node.payload() {
            callee_exprs.insert(callee.index());
        }
    }

    let mut used_as_chain_receiver: BTreeSet<usize> = BTreeSet::new();
    for (id, _) in exprs.iter() {
        if let Some(recv) = chain_step_receiver(parsed, &callee_exprs, id) {
            used_as_chain_receiver.insert(unwrap_transparent(parsed, recv).index());
        }
    }

    for (root_id, root_node) in exprs.iter() {
        if used_as_chain_receiver.contains(&root_id.index())
            || callee_exprs.contains(&root_id.index())
        {
            continue;
        }
        if chain_step_receiver(parsed, &callee_exprs, root_id).is_none() {
            continue;
        }

        let mut steps = Vec::new();
        let mut cur = root_id;
        while let Some(recv) = chain_step_receiver(parsed, &callee_exprs, cur) {
            steps.push(cur);
            cur = unwrap_transparent(parsed, recv);
        }
        if steps.len() < 2 {
            continue;
        }
        steps.reverse();

        let Ok(base_node) = exprs.get(cur) else {
            continue;
        };
        let base_start_line = span_range(sources, base_node.span())?.start.line;
        let root_end_line = span_range(sources, root_node.span())?.end.line;
        if root_end_line <= base_start_line {
            continue;
        }

        // Keep the outermost chain step ending on each line.
        let mut per_line: BTreeMap<u32, (ExpressionId, Position)> = BTreeMap::new();
        for &step_id in &steps {
            let Ok(step_node) = exprs.get(step_id) else {
                continue;
            };
            let end_pos = span_range(sources, step_node.span())?.end;
            per_line.insert(end_pos.line, (step_id, end_pos));
        }

        for (_, (step_id, end_pos)) in per_line {
            if !position_in_range(end_pos, range) {
                continue;
            }
            let Some(ty_id) = typed.expression_type(UnitExpressionId::new(source_unit, step_id))
            else {
                continue;
            };
            if matches!(
                typed.types().get(ty_id),
                None | Some(
                    UnitTypeKind::Error
                        | UnitTypeKind::Builtin(BuiltinType::Unit | BuiltinType::Nothing)
                )
            ) {
                continue;
            }
            let Some(ty_text) = format_unit_type(ty_id, typed, names) else {
                continue;
            };
            hints.push(InlayHint {
                position: end_pos,
                label: InlayHintLabel::String(format!(": {ty_text}")),
                kind: Some(InlayHintKind::TYPE),
                text_edits: None,
                tooltip: None,
                padding_left: Some(true),
                padding_right: Some(false),
                data: None,
            });
        }
    }

    Ok(())
}

fn chain_step_receiver(
    parsed: &ParsedFile,
    callee_exprs: &BTreeSet<usize>,
    id: ExpressionId,
) -> Option<ExpressionId> {
    let exprs = parsed.ast().expressions();
    match exprs.get(id).ok()?.payload() {
        Expression::Call { callee, .. } => match exprs.get(*callee).ok()?.payload() {
            Expression::Member { receiver, .. } => Some(*receiver),
            _ => None,
        },
        Expression::Member { receiver, .. } if !callee_exprs.contains(&id.index()) => {
            Some(*receiver)
        }
        _ => None,
    }
}

fn unwrap_transparent(parsed: &ParsedFile, mut id: ExpressionId) -> ExpressionId {
    let exprs = parsed.ast().expressions();
    loop {
        let Ok(node) = exprs.get(id) else {
            return id;
        };
        match node.payload() {
            Expression::NonNullAssert { operand, .. } => id = *operand,
            Expression::Propagate { value, .. } => id = *value,
            _ => return id,
        }
    }
}
