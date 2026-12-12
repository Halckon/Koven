//! 诊断驱动 QuickFix 统一分发器（保持 `code_actions.rs` 精简在千行红线以内）。

use lang_frontend::{
    name_resolution::{CompilationUnitNames, SourceUnitId},
    parser::ParsedFile,
    source::{SourceId, SourceMap},
    type_checking::CompilationUnitTypes,
};
use lsp_types::{CodeActionOrCommand, Range, Uri};

use crate::{position_adapter::PositionMappingError, unit_analysis_snapshot::UnitAnalysisSnapshot};

use super::{
    call_mode_actions, immutable_place_actions, override_actions, safe_member_actions,
    when_exhaustive_actions,
};

/// 汇总调用 `L0175`、`L0111`、`L0122`、`L0134` 与 `L0100` 诊断 QuickFix。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_diagnostic_quickfixes(
    snapshot: &UnitAnalysisSnapshot,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    parsed_files: &[ParsedFile],
    sources: &SourceMap,
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    requested_range: Range,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    safe_member_actions::add_safe_member_l0175_quickfixes(
        snapshot,
        typed,
        parsed,
        sources,
        source_unit,
        source_id,
        text,
        uri,
        doc_version,
        requested_range,
        supports_document_changes,
        actions,
    )?;
    when_exhaustive_actions::add_non_exhaustive_when_quickfixes(
        snapshot,
        typed,
        names,
        parsed,
        sources,
        source_unit,
        source_id,
        text,
        uri,
        doc_version,
        requested_range,
        supports_document_changes,
        actions,
    )?;
    call_mode_actions::add_call_mode_l0122_quickfixes(
        snapshot,
        parsed,
        parsed_files,
        sources,
        source_id,
        text,
        uri,
        doc_version,
        requested_range,
        supports_document_changes,
        actions,
    )?;
    immutable_place_actions::add_immutable_place_l0134_quickfixes(
        snapshot,
        names,
        parsed,
        sources,
        source_unit,
        source_id,
        text,
        uri,
        doc_version,
        requested_range,
        supports_document_changes,
        actions,
    )?;
    override_actions::add_invalid_override_l0100_quickfixes(
        snapshot,
        parsed,
        sources,
        source_id,
        text,
        uri,
        doc_version,
        requested_range,
        supports_document_changes,
        actions,
    )?;
    Ok(())
}
