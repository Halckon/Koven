//! source-set base/overlay 生命周期与原子 compilation-unit diagnostic snapshot。

mod errors;
mod hot_reload;

use std::collections::BTreeMap;

use lang_frontend::{
    analysis::{
        UnitSourceDescriptor, analyze_basic_unit_ownership, analyze_unit_names,
        append_builtin_display, complete_unit_display_types,
    },
    name_resolution::SourceUnitId,
    source::{SourceId, SourceMap},
    type_checking::{check_compilation_unit_types, standard_environments},
};
use lsp_types::{
    DocumentSymbol, Hover, InlayHint, Location, Position, PrepareRenameResponse, Range,
    SignatureHelp, SymbolInformation, Uri, WorkspaceEdit,
};

pub(crate) use self::errors::{UnitDefinitionQueryError, UnitSessionError};
pub(crate) use self::hot_reload::DetachedOpenDoc;

use crate::{
    definition::UnitDefinitionTarget,
    diagnostic_adapter::convert_unit_diagnostics_with_context,
    ide_features,
    position_adapter::{byte_offset, span_range},
    rename::{
        RenameError, RenameSourceInput, build_workspace_edit, verify_rename_preserves_bindings,
    },
    source_set::SourceSetConfig,
    symbols,
    unit_analysis_snapshot::UnitAnalysisSnapshot,
    workspace_manifest,
};

// The independent cfg(test) manual chain keeps its original direct producer imports.
#[cfg(test)]
use crate::definition::UnitDefinitionIndex;
#[cfg(test)]
use crate::diagnostic_adapter::convert_unit_diagnostics;
#[cfg(test)]
use lang_frontend::{
    diagnostic::Diagnostic,
    lexer::LexerInternalError,
    name_resolution::{
        CompilationUnitInputError, CompilationUnitNameError, ordered_unit_diagnostics,
    },
    ownership_checking::CompilationUnitOwnership,
    parser::ParserInternalError,
    source::SourceError,
    type_checking::CompilationUnitTypes,
};
#[cfg(test)]
use std::error::Error;

#[derive(Clone)]
struct Overlay {
    version: i32,
    text: String,
}

/// 一次 source-set 事件完整构造、尚未提交的状态。
pub(crate) struct UnitUpdate {
    config: Option<SourceSetConfig>,
    overlays: BTreeMap<String, Overlay>,
    snapshot: UnitSnapshot,
    publications: Vec<UnitPublication>,
}

/// 一项按稳定 source key 排序的 diagnostics publication。
pub(crate) struct UnitPublication {
    pub(crate) uri: Uri,
    pub(crate) version: Option<i32>,
    pub(crate) diagnostics: Vec<lsp_types::Diagnostic>,
}

/// immutable base、当前 overlays 与 last-good snapshot。
pub(crate) struct UnitSession {
    config: SourceSetConfig,
    overlays: BTreeMap<String, Overlay>,
    snapshot: UnitSnapshot,
    enrich_diagnostics: bool,
    disk_backed_uris: std::collections::BTreeSet<String>,
}

impl UnitSession {
    /// 从已验证 base 构造首个 snapshot。
    #[allow(dead_code)]
    pub(crate) fn new(config: SourceSetConfig) -> Result<Self, UnitSessionError> {
        Self::new_with_options(config, false, false)
    }

    /// 从已验证 base 构造首个 snapshot，可选开启诊断源码片段上下文与磁盘快照校验。
    pub(crate) fn new_with_options(
        config: SourceSetConfig,
        enrich_diagnostics: bool,
        workspace_manifest: bool,
    ) -> Result<Self, UnitSessionError> {
        let overlays = BTreeMap::new();
        let snapshot = UnitSnapshot::analyze(&config, &overlays)?;
        let disk_backed_uris = config
            .sources()
            .iter()
            .filter(|source| {
                if config.is_graph() {
                    source
                        .uri()
                        .scheme()
                        .is_some_and(|scheme| scheme.as_str().eq_ignore_ascii_case("file"))
                } else {
                    workspace_manifest
                        || workspace_manifest::file_uri_to_path(source.uri())
                            .is_some_and(|path| path.exists())
                }
            })
            .map(|source| source.uri().as_str().to_owned())
            .collect();
        Ok(Self {
            config,
            overlays,
            snapshot,
            enrich_diagnostics,
            disk_backed_uris,
        })
    }

    /// 是否使用项目图进行分析。
    pub(crate) fn is_graph(&self) -> bool {
        self.config.is_graph()
    }

    /// 判断 URI 是否属于当前 source-set base。
    pub(crate) fn contains_uri(&self, uri: &Uri) -> bool {
        self.config
            .sources()
            .iter()
            .any(|source| source.uri().as_str() == uri.as_str())
    }

    /// 判断是否存在以指定目录前缀开头的受管源 URI（用于目录删除时的热重载判定）。
    pub(crate) fn contains_uri_prefix(&self, prefix: &str) -> bool {
        self.config
            .sources()
            .iter()
            .any(|source| source.uri().as_str().starts_with(prefix))
    }

    /// 返回首个 base-only publication 集合。
    pub(crate) fn publications(&self) -> Result<Vec<UnitPublication>, UnitSessionError> {
        self.snapshot.publications_with_options(
            &self.config,
            &self.overlays,
            self.enrich_diagnostics,
        )
    }

    /// 为已知、尚未打开的 URI 准备 overlay open。
    pub(crate) fn prepare_open(
        &self,
        uri: &Uri,
        version: i32,
        text: String,
    ) -> Result<UnitUpdate, UnitSessionError> {
        let known = self
            .config
            .sources()
            .iter()
            .any(|source| source.uri() == uri);
        let already_open = self.overlays.contains_key(uri.as_str());
        if let Err(err) = crate::unit_session_kernel::check_overlay_open(known, already_open) {
            return Err(match err {
                crate::unit_session_kernel::OverlayOpenError::UnknownUri => {
                    UnitSessionError::Protocol(format!(
                        "source-set didOpen references unknown URI {:?}",
                        uri.as_str()
                    ))
                }
                crate::unit_session_kernel::OverlayOpenError::DuplicateOpen => {
                    UnitSessionError::Protocol(format!(
                        "source-set didOpen duplicated URI {:?}",
                        uri.as_str()
                    ))
                }
            });
        }
        let mut overlays = self.overlays.clone();
        overlays.insert(uri.as_str().to_owned(), Overlay { version, text });
        self.prepare_update(overlays)
    }

    /// 为已打开 URI 的严格递增 full-document change 准备更新。
    pub(crate) fn prepare_change(
        &self,
        uri: &Uri,
        version: i32,
        text: String,
    ) -> Result<UnitUpdate, UnitSessionError> {
        let current_version = self.overlays.get(uri.as_str()).map(|o| o.version);
        if let Err(err) = crate::unit_session_kernel::check_overlay_change(current_version, version)
        {
            return Err(match err {
                crate::unit_session_kernel::OverlayChangeError::Unopened => {
                    UnitSessionError::Protocol(format!(
                        "source-set didChange references unopened URI {:?}",
                        uri.as_str()
                    ))
                }
                crate::unit_session_kernel::OverlayChangeError::NonIncreasingVersion => {
                    UnitSessionError::Protocol(format!(
                        "source-set didChange version {version} is not newer than {} for {:?}",
                        current_version.unwrap_or_default(),
                        uri.as_str()
                    ))
                }
            });
        }
        let mut overlays = self.overlays.clone();
        overlays.insert(uri.as_str().to_owned(), Overlay { version, text });
        self.prepare_update(overlays)
    }

    /// 为已打开 URI 准备回落到 immutable base text。
    pub(crate) fn prepare_close(&self, uri: &Uri) -> Result<UnitUpdate, UnitSessionError> {
        if !self.overlays.contains_key(uri.as_str()) {
            return Err(UnitSessionError::Protocol(format!(
                "source-set didClose references unopened URI {:?}",
                uri.as_str()
            )));
        }
        let mut overlays = self.overlays.clone();
        overlays.remove(uri.as_str());
        self.prepare_update(overlays)
    }

    /// 在全部 publication 成功发送后提交候选状态。
    pub(crate) fn commit(&mut self, update: UnitUpdate) {
        if let Some(config) = update.config {
            self.config = config;
        }
        self.overlays = update.overlays;
        self.snapshot = update.snapshot;
    }

    /// 返回当前已打开 overlay 的源码文本（供增量 `didChange` 拼接）。
    pub(crate) fn overlay_text(&self, uri: &Uri) -> Option<&str> {
        self.overlays.get(uri.as_str()).map(|o| o.text.as_str())
    }

    /// 查询当前 last-good snapshot 中的跨文件 definition locations。
    pub(crate) fn definition_locations(
        &self,
        uri: &Uri,
        position: Position,
    ) -> Result<Vec<Location>, UnitDefinitionQueryError> {
        self.snapshot
            .definition_locations(&self.config, uri, position)
    }

    /// 查询当前 last-good snapshot 中的跨文件 references locations。
    pub(crate) fn reference_locations(
        &self,
        uri: &Uri,
        position: Position,
        include_declaration: bool,
    ) -> Result<Vec<Location>, UnitDefinitionQueryError> {
        self.snapshot
            .reference_locations(&self.config, uri, position, include_declaration)
    }

    /// 查询当前 last-good snapshot 中的 hover 信息。
    pub(crate) fn hover(
        &self,
        uri: &Uri,
        position: Position,
    ) -> Result<Option<Hover>, UnitDefinitionQueryError> {
        self.snapshot.hover(&self.config, uri, position)
    }

    /// 查询当前 last-good snapshot 中指定文档范围的 inlay hints。
    pub(crate) fn inlay_hints(
        &self,
        uri: &Uri,
        range: Range,
    ) -> Result<Vec<InlayHint>, UnitDefinitionQueryError> {
        self.snapshot.inlay_hints(&self.config, uri, range)
    }

    /// 校验当前光标位置是否支持跨文件重命名（并确认受影响的已关闭磁盘文件未过期）。
    pub(crate) fn prepare_rename(
        &self,
        uri: &Uri,
        position: Position,
    ) -> Result<Option<PrepareRenameResponse>, RenameError> {
        let Some(response) = self.snapshot.prepare_rename(&self.config, uri, position)? else {
            return Ok(None);
        };
        let Some((_, source_unit, offset)) = self
            .snapshot
            .resolve_source_and_offset(&self.config, uri, position)
            .map_err(|e| match e {
                UnitDefinitionQueryError::Position(p) => RenameError::Position(p),
                other => RenameError::Internal(other.to_string()),
            })?
        else {
            return Ok(None);
        };
        let sources = self.snapshot.analysis.name_snapshot().sources();
        if let Some(plan) =
            self.snapshot
                .analysis
                .definitions()
                .plan_rename_at(source_unit, offset, sources)?
        {
            let mut checked = std::collections::BTreeSet::new();
            for occ in plan.occurrences {
                if let Some(occ_uri) = self.uri_for_source_unit(occ.source_unit)
                    && checked.insert(occ_uri.as_str().to_owned())
                    && !self.is_closed_document_fresh(&occ_uri)
                {
                    return Err(RenameError::StaleClosedFile(occ_uri.as_str().to_owned()));
                }
            }
        }
        Ok(Some(response))
    }

    /// 计算当前 last-good snapshot 中的跨文件安全重命名 `WorkspaceEdit`。
    pub(crate) fn rename(
        &self,
        uri: &Uri,
        position: Position,
        new_name: &str,
        supports_document_changes: bool,
    ) -> Result<Option<WorkspaceEdit>, RenameError> {
        self.snapshot.rename(
            &self.config,
            &self.overlays,
            &self.disk_backed_uris,
            uri,
            position,
            new_name,
            supports_document_changes,
        )
    }

    /// 查询当前 last-good snapshot 中的签名帮助。
    pub(crate) fn signature_help(
        &self,
        uri: &Uri,
        position: Position,
    ) -> Result<Option<SignatureHelp>, UnitDefinitionQueryError> {
        self.snapshot.signature_help(&self.config, uri, position)
    }

    /// 查询当前 last-good snapshot 中单个文档的层级符号树。
    pub(crate) fn document_symbols(
        &self,
        uri: &Uri,
    ) -> Result<Vec<DocumentSymbol>, UnitDefinitionQueryError> {
        self.snapshot.document_symbols(&self.config, uri)
    }

    /// 在整个编译单元内按子串查询工作区符号。
    pub(crate) fn workspace_symbols(
        &self,
        query: &str,
    ) -> Result<Vec<SymbolInformation>, UnitDefinitionQueryError> {
        self.snapshot.workspace_symbols(&self.config, query)
    }

    /// 返回给定 URI 在当前快照中的只读分析句柄、source unit 与 source ID。
    pub(crate) fn query_context(
        &self,
        uri: &Uri,
    ) -> Option<(&UnitAnalysisSnapshot, SourceUnitId, SourceId)> {
        let index = self.config.sources().iter().position(|s| s.uri() == uri)?;
        let source_id = *self.snapshot.source_ids.get(index)?;
        let source_unit = self
            .snapshot
            .analysis
            .name_snapshot()
            .names()
            .index()
            .source_units()
            .iter()
            .find(|u| u.source_id() == source_id)?
            .id();
        Some((&self.snapshot.analysis, source_unit, source_id))
    }

    /// 根据 `SourceUnitId` 反查对应的文档 URI。
    pub(crate) fn uri_for_source_unit(&self, source_unit: SourceUnitId) -> Option<Uri> {
        let sid = self
            .snapshot
            .analysis
            .name_snapshot()
            .names()
            .index()
            .source_units()
            .iter()
            .find(|u| u.id() == source_unit)?
            .source_id();
        let idx = self.snapshot.source_ids.iter().position(|&id| id == sid)?;
        self.config.sources().get(idx).map(|s| s.uri().clone())
    }

    /// 返回当前打开 overlay 的文档版本号（关闭文件返回 `None`）。
    pub(crate) fn open_document_version(&self, uri: &Uri) -> Option<i32> {
        self.overlays.get(uri.as_str()).map(|o| o.version)
    }

    /// 校验已关闭的磁盘文档当前内容与快照一致；若已被外部修改或删除则返回 `false`。
    pub(crate) fn is_closed_document_fresh(&self, uri: &Uri) -> bool {
        let has_overlay = self.overlays.contains_key(uri.as_str());
        let is_disk_backed = self.disk_backed_uris.contains(uri.as_str());
        let file_path = if has_overlay {
            None
        } else {
            workspace_manifest::file_uri_to_path(uri)
        };
        let path_exists = file_path.as_ref().is_some_and(|p| p.exists());
        match crate::unit_session_kernel::classify_closed_doc_freshness(
            has_overlay,
            is_disk_backed,
            file_path.is_some(),
            path_exists,
        ) {
            crate::unit_session_kernel::ClosedDocFreshnessAction::OpenOverlayFresh => true,
            crate::unit_session_kernel::ClosedDocFreshnessAction::VirtualFresh => {
                self.query_context(uri).is_some()
            }
            crate::unit_session_kernel::ClosedDocFreshnessAction::MissingDiskPathStale => false,
            crate::unit_session_kernel::ClosedDocFreshnessAction::ReadAndCompareDisk => {
                let Some((_, _, sid)) = self.query_context(uri) else {
                    return false;
                };
                let Ok(expected) = self
                    .snapshot
                    .analysis
                    .name_snapshot()
                    .sources()
                    .source_text(sid)
                else {
                    return false;
                };
                file_path
                    .is_some_and(|path| std::fs::read_to_string(&path).is_ok_and(|d| d == expected))
            }
        }
    }

    /// 只为当前打开的 overlay 提供编辑，不能把关闭后的 base 当作编辑器文本。
    pub(crate) fn formatting_edits(
        &self,
        uri: &Uri,
    ) -> Result<Option<Vec<lsp_types::TextEdit>>, String> {
        if !self.overlays.contains_key(uri.as_str()) {
            return Ok(None);
        }
        let source_id = self
            .config
            .sources()
            .iter()
            .position(|source| source.uri() == uri)
            .and_then(|index| self.snapshot.source_ids.get(index))
            .copied()
            .ok_or_else(|| "open document is absent from source-set snapshot".to_owned())?;
        crate::formatting::edits(self.snapshot.analysis.name_snapshot().sources(), source_id)
    }

    fn prepare_update(
        &self,
        overlays: BTreeMap<String, Overlay>,
    ) -> Result<UnitUpdate, UnitSessionError> {
        let snapshot = UnitSnapshot::analyze(&self.config, &overlays)?;
        let publications =
            snapshot.publications_with_options(&self.config, &overlays, self.enrich_diagnostics)?;
        Ok(UnitUpdate {
            config: None,
            overlays,
            snapshot,
            publications,
        })
    }
}

impl UnitUpdate {
    /// 返回准备完成、按稳定 source key 排序的全部 publications。
    pub(crate) fn publications(&self) -> &[UnitPublication] {
        &self.publications
    }
}

struct UnitSnapshot {
    analysis: UnitAnalysisSnapshot,
    source_ids: Vec<SourceId>,
}

impl UnitSnapshot {
    fn analyze(
        config: &SourceSetConfig,
        overlays: &BTreeMap<String, Overlay>,
    ) -> Result<Self, UnitSessionError> {
        let mut sources = SourceMap::new();
        let mut source_ids = Vec::with_capacity(config.sources().len());
        let mut descriptors = Vec::with_capacity(config.sources().len());
        for source in config.sources() {
            let text = overlays
                .get(source.uri().as_str())
                .map_or(source.text(), |overlay| overlay.text.as_str());
            #[cfg(test)]
            if text.contains(crate::analysis::INJECTED_FAILURE) {
                return Err(UnitSessionError::Protocol(
                    "injected analysis failure".into(),
                ));
            }
            let source_id = sources.add_source(source.uri().as_str(), text)?;
            let mut descriptor =
                UnitSourceDescriptor::new(source.root(), source.logical_path(), source_id);
            if let Some((owner, dependencies)) = config.project_for_uri(source.uri().as_str()) {
                descriptor = descriptor.with_project(owner, dependencies);
            }
            descriptors.push(descriptor);
            source_ids.push(source_id);
        }
        let (mut name_environment, type_environment) = standard_environments();
        append_builtin_display(
            &mut sources,
            &mut descriptors,
            &mut name_environment,
            "koven-std",
        )?;
        let name_snapshot = analyze_unit_names(sources, descriptors, name_environment)?;
        let mut diagnostics = name_snapshot.names().diagnostics().to_vec();
        let (typed, owned) = if let Some(validated_names) = name_snapshot.validated_names() {
            let inputs = name_snapshot.inputs();
            let typed = check_compilation_unit_types(
                name_snapshot.sources(),
                &inputs,
                validated_names,
                &type_environment,
            )?;
            let outcome = analyze_basic_unit_ownership(
                name_snapshot.sources(),
                &inputs,
                validated_names,
                &type_environment,
                typed,
            )?
            .into_result();
            let outcome = match outcome {
                Ok((typed, owned)) => {
                    if let Some(completed) = complete_unit_display_types(
                        name_snapshot.sources(),
                        &inputs,
                        validated_names,
                        &type_environment,
                        typed.types(),
                        &owned,
                    )? {
                        analyze_basic_unit_ownership(
                            name_snapshot.sources(),
                            &inputs,
                            validated_names,
                            &type_environment,
                            completed,
                        )?
                        .into_result()
                    } else {
                        Ok((typed, owned))
                    }
                }
                Err(typed) => Err(typed),
            };
            match outcome {
                Ok((typed, owned)) => {
                    diagnostics.extend_from_slice(typed.types().diagnostics());
                    diagnostics.extend_from_slice(owned.diagnostics());
                    (Some(typed.into_types()), Some(owned))
                }
                Err(typed) => {
                    diagnostics.extend_from_slice(typed.diagnostics());
                    (Some(*typed), None)
                }
            }
        } else {
            (None, None)
        };
        let analysis = UnitAnalysisSnapshot::finish(name_snapshot, typed, owned, diagnostics)?;
        Ok(Self {
            analysis,
            source_ids,
        })
    }

    #[cfg(test)]
    fn publications(
        &self,
        config: &SourceSetConfig,
        overlays: &BTreeMap<String, Overlay>,
    ) -> Result<Vec<UnitPublication>, UnitSessionError> {
        self.publications_with_options(config, overlays, false)
    }

    fn publications_with_options(
        &self,
        config: &SourceSetConfig,
        overlays: &BTreeMap<String, Overlay>,
        enrich_diagnostics: bool,
    ) -> Result<Vec<UnitPublication>, UnitSessionError> {
        let uris = self
            .source_ids
            .iter()
            .copied()
            .zip(config.sources().iter().map(|source| source.uri().clone()))
            .collect::<Vec<_>>();
        let diagnostics = convert_unit_diagnostics_with_context(
            self.analysis.name_snapshot().sources(),
            &uris,
            self.analysis.diagnostics(),
            enrich_diagnostics,
            self.analysis
                .name_snapshot()
                .names()
                .builtin_display_source(),
        )?;
        Ok(config
            .sources()
            .iter()
            .zip(self.source_ids.iter())
            .zip(diagnostics)
            .map(|((source, _source_id), diagnostics)| UnitPublication {
                uri: source.uri().clone(),
                version: overlays
                    .get(source.uri().as_str())
                    .map(|overlay| overlay.version),
                diagnostics,
            })
            .collect())
    }

    fn resolve_source_unit(
        &self,
        config: &SourceSetConfig,
        uri: &Uri,
    ) -> Result<Option<(SourceId, SourceUnitId)>, UnitDefinitionQueryError> {
        let Some(source_index) = config
            .sources()
            .iter()
            .position(|source| source.uri() == uri)
        else {
            return Ok(None);
        };
        let source_id = self.source_ids[source_index];
        let source_unit = self
            .analysis
            .name_snapshot()
            .names()
            .index()
            .source_units()
            .iter()
            .find(|source| source.source_id() == source_id)
            .ok_or(UnitDefinitionQueryError::UnknownSource(source_id))?
            .id();
        Ok(Some((source_id, source_unit)))
    }

    fn resolve_source_and_offset(
        &self,
        config: &SourceSetConfig,
        uri: &Uri,
        position: Position,
    ) -> Result<Option<(SourceId, SourceUnitId, usize)>, UnitDefinitionQueryError> {
        let Some((source_id, source_unit)) = self.resolve_source_unit(config, uri)? else {
            return Ok(None);
        };
        let Some(offset) =
            byte_offset(self.analysis.name_snapshot().sources(), source_id, position)?
        else {
            return Ok(None);
        };
        Ok(Some((source_id, source_unit, offset)))
    }

    fn target_to_location(
        &self,
        config: &SourceSetConfig,
        target: UnitDefinitionTarget,
    ) -> Result<Location, UnitDefinitionQueryError> {
        let target_source = self
            .analysis
            .name_snapshot()
            .names()
            .index()
            .source_units()
            .get(target.source_unit.index())
            .filter(|source| source.id() == target.source_unit)
            .ok_or(UnitDefinitionQueryError::UnknownSource(
                target.span.source_id(),
            ))?;
        if target.span.source_id() != target_source.source_id() {
            return Err(UnitDefinitionQueryError::MismatchedTargetSource {
                expected: target_source.source_id(),
                actual: target.span.source_id(),
            });
        }
        let target_index = self
            .source_ids
            .iter()
            .position(|source_id| *source_id == target_source.source_id())
            .ok_or(UnitDefinitionQueryError::UnknownSource(
                target_source.source_id(),
            ))?;
        let range = span_range(self.analysis.name_snapshot().sources(), target.span)?;
        Ok(Location::new(
            config.sources()[target_index].uri().clone(),
            range,
        ))
    }

    fn definition_locations(
        &self,
        config: &SourceSetConfig,
        uri: &Uri,
        position: Position,
    ) -> Result<Vec<Location>, UnitDefinitionQueryError> {
        let Some((_, source_unit, offset)) =
            self.resolve_source_and_offset(config, uri, position)?
        else {
            return Ok(Vec::new());
        };
        self.analysis
            .definitions()
            .targets_at(source_unit, offset)
            .iter()
            .map(|target| self.target_to_location(config, *target))
            .collect()
    }

    fn reference_locations(
        &self,
        config: &SourceSetConfig,
        uri: &Uri,
        position: Position,
        include_declaration: bool,
    ) -> Result<Vec<Location>, UnitDefinitionQueryError> {
        let Some((_, source_unit, offset)) =
            self.resolve_source_and_offset(config, uri, position)?
        else {
            return Ok(Vec::new());
        };
        self.analysis
            .definitions()
            .references_at(source_unit, offset, include_declaration)
            .into_iter()
            .map(|target| self.target_to_location(config, target))
            .collect()
    }

    fn hover(
        &self,
        config: &SourceSetConfig,
        uri: &Uri,
        position: Position,
    ) -> Result<Option<Hover>, UnitDefinitionQueryError> {
        let Some((_, source_unit, offset)) =
            self.resolve_source_and_offset(config, uri, position)?
        else {
            return Ok(None);
        };
        Ok(ide_features::hover_at(&self.analysis, source_unit, offset)?)
    }

    fn inlay_hints(
        &self,
        config: &SourceSetConfig,
        uri: &Uri,
        range: Range,
    ) -> Result<Vec<InlayHint>, UnitDefinitionQueryError> {
        let Some((source_id, source_unit)) = self.resolve_source_unit(config, uri)? else {
            return Ok(Vec::new());
        };
        Ok(ide_features::inlay_hints_for_source(
            &self.analysis,
            source_unit,
            source_id,
            uri,
            range,
        )?)
    }

    fn prepare_rename(
        &self,
        config: &SourceSetConfig,
        uri: &Uri,
        position: Position,
    ) -> Result<Option<PrepareRenameResponse>, RenameError> {
        let Some((_, source_unit, offset)) = self
            .resolve_source_and_offset(config, uri, position)
            .map_err(|e| match e {
                UnitDefinitionQueryError::Position(p) => RenameError::Position(p),
                other => RenameError::Internal(other.to_string()),
            })?
        else {
            return Ok(None);
        };
        ide_features::prepare_rename_at(&self.analysis, source_unit, offset)
    }

    #[allow(clippy::too_many_arguments)]
    fn rename(
        &self,
        config: &SourceSetConfig,
        overlays: &BTreeMap<String, Overlay>,
        disk_backed_uris: &std::collections::BTreeSet<String>,
        uri: &Uri,
        position: Position,
        new_name: &str,
        supports_document_changes: bool,
    ) -> Result<Option<WorkspaceEdit>, RenameError> {
        let Some(typed) = self.analysis.typed() else {
            return Err(RenameError::IncompleteAnalysis);
        };
        let Some((_, source_unit, offset)) = self
            .resolve_source_and_offset(config, uri, position)
            .map_err(|e| match e {
                UnitDefinitionQueryError::Position(p) => RenameError::Position(p),
                other => RenameError::Internal(other.to_string()),
            })?
        else {
            return Ok(None);
        };
        let sources = self.analysis.name_snapshot().sources();
        let Some(plan) =
            self.analysis
                .definitions()
                .plan_rename_at(source_unit, offset, sources)?
        else {
            return Ok(None);
        };
        if plan.occurrences.is_empty()
            || plan
                .occurrences
                .first()
                .and_then(|occ| crate::rename::span_slice(sources, occ.span))
                == Some(new_name)
        {
            return Ok(None);
        }

        // Build current unit inputs and verify post-rename diagnostics and bindings remain sound.
        let index_units = self.analysis.name_snapshot().names().index().source_units();
        let mut verify_inputs = Vec::with_capacity(config.sources().len());
        for (source, &sid) in config.sources().iter().zip(self.source_ids.iter()) {
            let su = index_units
                .iter()
                .find(|u| u.source_id() == sid)
                .ok_or_else(|| RenameError::Internal("source absent from snapshot".to_owned()))?
                .id();
            let text = sources
                .source_text(sid)
                .map_err(|e| RenameError::Internal(e.to_string()))?;
            verify_inputs.push(RenameSourceInput {
                source_id: sid,
                source_unit: su,
                name: source.uri().as_str(),
                descriptor: &self.analysis.name_snapshot().descriptors()[su.index()],
                text,
            });
        }
        verify_rename_preserves_bindings(
            &verify_inputs,
            self.analysis.name_snapshot().names().diagnostics(),
            typed.diagnostics(),
            &plan,
            new_name,
        )?;

        // Map edits with document version (for open overlays) and verify closed disk files are not stale.
        let mut checked_closed = std::collections::BTreeSet::new();
        let mut edits_by_doc = Vec::with_capacity(plan.occurrences.len());
        for occurrence in plan.occurrences {
            let location = self
                .target_to_location(config, occurrence)
                .map_err(|e| match e {
                    UnitDefinitionQueryError::Position(p) => RenameError::Position(p),
                    other => RenameError::Internal(other.to_string()),
                })?;
            let version = if let Some(overlay) = overlays.get(location.uri.as_str()) {
                Some(overlay.version)
            } else {
                if checked_closed.insert(location.uri.as_str().to_owned()) {
                    let expected = sources
                        .source_text(occurrence.span.source_id())
                        .map_err(|e| RenameError::Internal(e.to_string()))?;
                    let is_disk_backed = disk_backed_uris.contains(location.uri.as_str());
                    if let Some(path) = workspace_manifest::file_uri_to_path(&location.uri) {
                        if is_disk_backed || path.exists() {
                            let disk_text = std::fs::read_to_string(&path).map_err(|_| {
                                RenameError::StaleClosedFile(location.uri.as_str().to_owned())
                            })?;
                            if disk_text != expected {
                                return Err(RenameError::StaleClosedFile(
                                    location.uri.as_str().to_owned(),
                                ));
                            }
                        }
                    } else if is_disk_backed {
                        return Err(RenameError::StaleClosedFile(
                            location.uri.as_str().to_owned(),
                        ));
                    }
                }
                None
            };
            edits_by_doc.push((location.uri, version, location.range));
        }

        Ok(build_workspace_edit(
            edits_by_doc,
            new_name,
            supports_document_changes,
        ))
    }

    fn signature_help(
        &self,
        config: &SourceSetConfig,
        uri: &Uri,
        position: Position,
    ) -> Result<Option<SignatureHelp>, UnitDefinitionQueryError> {
        let Some((source_id, source_unit, offset)) =
            self.resolve_source_and_offset(config, uri, position)?
        else {
            return Ok(None);
        };
        Ok(crate::signature_help::signature_help_at(
            &self.analysis,
            source_unit,
            source_id,
            offset,
        ))
    }

    fn document_symbols(
        &self,
        config: &SourceSetConfig,
        uri: &Uri,
    ) -> Result<Vec<DocumentSymbol>, UnitDefinitionQueryError> {
        let Some((source_id, source_unit)) = self.resolve_source_unit(config, uri)? else {
            return Ok(Vec::new());
        };
        Ok(symbols::document_symbols(
            &self.analysis,
            source_unit,
            source_id,
        )?)
    }

    fn workspace_symbols(
        &self,
        config: &SourceSetConfig,
        query: &str,
    ) -> Result<Vec<SymbolInformation>, UnitDefinitionQueryError> {
        let mut uris = BTreeMap::new();
        for (source, &source_id) in config.sources().iter().zip(self.source_ids.iter()) {
            if let Some(su) = self
                .analysis
                .name_snapshot()
                .names()
                .index()
                .source_units()
                .iter()
                .find(|u| u.source_id() == source_id)
            {
                uris.insert(su.id(), source.uri().clone());
            }
        }
        Ok(symbols::workspace_symbols(&self.analysis, &uris, query)?)
    }
}

#[cfg(test)]
mod tests;
