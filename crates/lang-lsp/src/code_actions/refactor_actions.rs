//! `REFACTOR_REWRITE` 统一分发器（保持 `code_actions.rs` 精简在千行红线以内）。

mod call_args_refactor;
mod de_morgan_refactor;
mod flip_binary_refactor;
mod if_to_when_refactor;
mod invert_if_refactor;
mod lift_assignment_refactor;
mod lift_return_refactor;
mod nested_if_refactor;
mod redundant_parens_refactor;
mod simplify_boolean_refactor;
mod when_to_if_refactor;

use lang_frontend::{
    name_resolution::SourceUnitId,
    parser::ParsedFile,
    source::{SourceId, SourceMap},
    type_checking::CompilationUnitTypes,
};
use lsp_types::{CodeActionOrCommand, Range, Uri};

use crate::{position_adapter::PositionMappingError, unit_analysis_snapshot::UnitAnalysisSnapshot};

use super::{
    body_and_nonnull_refactors, mutability_refactor, null_safety_refactors, safe_member_actions,
};

/// 汇总调用全部 `REFACTOR_REWRITE` 代码重构动作。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_refactor_actions(
    snapshot: &UnitAnalysisSnapshot,
    typed: &CompilationUnitTypes,
    parsed: &ParsedFile,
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
    safe_member_actions::add_unnecessary_safe_call_refactors(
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
    null_safety_refactors::add_null_safety_refactors(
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
    mutability_refactor::add_mutability_toggle_refactors(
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
    body_and_nonnull_refactors::add_body_and_nonnull_refactors(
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
    invert_if_refactor::add_invert_if_refactors(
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
    flip_binary_refactor::add_flip_binary_refactors(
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
    call_args_refactor::add_call_arg_name_refactors(
        typed,
        parsed,
        sources,
        source_unit,
        source_id,
        uri,
        doc_version,
        requested_range,
        supports_document_changes,
        actions,
    )?;
    if_to_when_refactor::add_if_to_when_refactors(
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
    nested_if_refactor::add_nested_if_refactors(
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
    when_to_if_refactor::add_when_to_if_refactors(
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
    lift_return_refactor::add_lift_return_refactors(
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
    de_morgan_refactor::add_de_morgan_refactors(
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
    lift_assignment_refactor::add_lift_assignment_refactors(
        snapshot,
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
    redundant_parens_refactor::add_redundant_parens_refactors(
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
    simplify_boolean_refactor::add_simplify_boolean_refactors(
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
    Ok(())
}
