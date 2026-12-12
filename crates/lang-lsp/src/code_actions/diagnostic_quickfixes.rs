//! 诊断驱动 QuickFix 统一分发器（保持 `code_actions.rs` 精简在千行红线以内）。

mod borrowed_param_actions;
mod closure_move_actions;
mod delegation_actions;
mod immutable_container_actions;
mod import_hygiene_actions;
mod loop_jump_actions;
mod missing_return_actions;
mod package_path_actions;
mod syntax_migration_actions;
mod trailing_comma_actions;

use lang_frontend::{
    name_resolution::{CompilationUnitNames, SourceUnitId},
    parser::ParsedFile,
    source::{SourceId, SourceMap},
    type_checking::CompilationUnitTypes,
};
use lsp_types::{CodeActionOrCommand, Range, Uri};

use crate::{position_adapter::PositionMappingError, unit_analysis_snapshot::UnitAnalysisSnapshot};

use super::{
    call_mode_actions, concrete_member_body_actions, destructuring_actions,
    immutable_place_actions, named_argument_actions, override_actions, return_shape_actions,
    safe_member_actions, top_level_const_actions, when_exhaustive_actions, when_structural_actions,
};

/// 汇总调用各类诊断驱动 QuickFix（含无需 `typed` 的 Stage-1/语法 QuickFix 及全部语义 QuickFix）。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_diagnostic_quickfixes(
    snapshot: &UnitAnalysisSnapshot,
    typed: Option<&CompilationUnitTypes>,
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
    package_path_actions::add_package_path_l0146_quickfixes(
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
    import_hygiene_actions::add_import_hygiene_quickfixes(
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
    trailing_comma_actions::add_trailing_comma_quickfixes(
        snapshot,
        sources,
        source_id,
        text,
        uri,
        doc_version,
        requested_range,
        supports_document_changes,
        actions,
    )?;
    syntax_migration_actions::add_syntax_migration_quickfixes(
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
    let Some(typed) = typed else {
        return Ok(());
    };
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
    when_structural_actions::add_when_structural_quickfixes(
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
    concrete_member_body_actions::add_concrete_member_body_l0098_quickfixes(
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
    named_argument_actions::add_invalid_named_argument_l0120_quickfixes(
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
    top_level_const_actions::add_top_level_const_l0167_quickfixes(
        snapshot,
        typed,
        names,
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
    destructuring_actions::add_destructuring_arity_l0118_quickfixes(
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
    return_shape_actions::add_return_shape_l0087_quickfixes(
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
    delegation_actions::add_delegation_target_l0103_quickfixes(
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
    closure_move_actions::add_borrowed_closure_l0137_quickfixes(
        snapshot,
        typed,
        names,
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
    loop_jump_actions::add_loop_jump_l0142_quickfixes(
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
    immutable_container_actions::add_immutable_container_l0129_quickfixes(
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
    missing_return_actions::add_missing_return_l0088_quickfixes(
        snapshot,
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
    borrowed_param_actions::add_borrowed_param_l0133_l0138_quickfixes(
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
    Ok(())
}
