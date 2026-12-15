//! `textDocument/linkedEditingRange` 实现：为同文件符号（局部变量、参数、私有声明等）提供实时同步编辑区间（SPEC-0392 §853）。

use lang_frontend::{name_resolution::SourceUnitId, source::SourceId};
use lsp_types::LinkedEditingRanges;

use crate::{
    position_adapter::{PositionMappingError, span_range},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

const KOVEN_IDENTIFIER_WORD_PATTERN: &str = "[A-Za-z_][A-Za-z0-9_]*";

/// 若光标处符号的所有出现位置均严格位于当前文档内且可安全同步重命名（至少 2 处），返回其 `LinkedEditingRanges`。
pub(crate) fn linked_editing_ranges(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    source_id: SourceId,
    offset: usize,
) -> Result<Option<LinkedEditingRanges>, PositionMappingError> {
    let sources = snapshot.name_snapshot().sources();
    let Ok(Some(plan)) = snapshot
        .definitions()
        .plan_rename_at(source_unit, offset, sources)
    else {
        return Ok(None);
    };
    if plan.occurrences.len() < 2 {
        return Ok(None);
    }
    if plan
        .occurrences
        .iter()
        .any(|occ| occ.source_unit != source_unit || occ.span.source_id() != source_id)
    {
        return Ok(None);
    }

    let mut ranges = Vec::with_capacity(plan.occurrences.len());
    for occ in plan.occurrences {
        ranges.push(span_range(sources, occ.span)?);
    }
    ranges.sort_by_key(|r| (r.start.line, r.start.character, r.end.line, r.end.character));
    ranges.dedup();
    if ranges.len() < 2 {
        return Ok(None);
    }

    Ok(Some(LinkedEditingRanges {
        ranges,
        word_pattern: Some(KOVEN_IDENTIFIER_WORD_PATTERN.to_owned()),
    }))
}
