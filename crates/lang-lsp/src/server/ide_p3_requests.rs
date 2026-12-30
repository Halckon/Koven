//! P3 IDE 语义请求分发：semanticTokens、documentHighlight、documentLink、foldingRange、selectionRange、callHierarchy、typeHierarchy、typeDefinition 与 codeAction。

use lang_frontend::{name_resolution::SourceUnitId, source::SourceId};
use lsp_types::{
    CallHierarchyIncomingCall, CallHierarchyIncomingCallsParams, CallHierarchyItem,
    CallHierarchyOutgoingCall, CallHierarchyOutgoingCallsParams, CallHierarchyPrepareParams,
    CodeActionParams, CodeActionResponse, CodeLens, CodeLensParams, DocumentHighlight,
    DocumentHighlightParams, DocumentLink, DocumentLinkParams, DocumentOnTypeFormattingParams,
    DocumentRangeFormattingParams, FoldingRange, FoldingRangeParams, GotoDefinitionResponse,
    LinkedEditingRangeParams, LinkedEditingRanges, SelectionRange, SelectionRangeParams,
    SemanticTokensDeltaParams, SemanticTokensFullDeltaResult, SemanticTokensParams,
    SemanticTokensRangeParams, SemanticTokensRangeResult, SemanticTokensResult, TextEdit,
    TypeHierarchyItem, TypeHierarchyPrepareParams, TypeHierarchySubtypesParams,
    TypeHierarchySupertypesParams, Uri,
    request::{
        CallHierarchyIncomingCalls, CallHierarchyOutgoingCalls, CallHierarchyPrepare,
        CodeActionRequest, CodeLensRequest, DocumentHighlightRequest, DocumentLinkRequest,
        FoldingRangeRequest, GotoDeclaration, GotoDeclarationParams, GotoImplementation,
        GotoImplementationParams, GotoTypeDefinition, GotoTypeDefinitionParams, LinkedEditingRange,
        OnTypeFormatting, RangeFormatting, Request as LspRequest, SelectionRangeRequest,
        SemanticTokensFullDeltaRequest, SemanticTokensFullRequest, SemanticTokensRangeRequest,
        TypeHierarchyPrepare, TypeHierarchySubtypes, TypeHierarchySupertypes,
    },
};

use super::{OpenDocument, RequestError, SessionState, map_position_error};
use crate::{
    code_actions, navigation_extras,
    position_adapter::byte_offset,
    semantic_tokens::{self, SemanticTokenCache},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

fn single_document_source_unit(document: &OpenDocument) -> Result<SourceUnitId, RequestError> {
    let source_id = document.source_id;
    document
        .analysis
        .name_snapshot()
        .names()
        .index()
        .source_units()
        .iter()
        .find(|source| source.source_id() == source_id)
        .ok_or_else(|| RequestError::Internal("document source is absent from unit".to_owned()))
        .map(|source| source.id())
}

struct DocContext<'a> {
    snapshot: &'a UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    source_id: SourceId,
    version: Option<i32>,
}

fn resolve_doc_context<'a>(
    state: &'a SessionState,
    uri: &Uri,
) -> Result<Option<DocContext<'a>>, RequestError> {
    match state {
        SessionState::Unit { session, fallback } => {
            if let Some((snapshot, source_unit, source_id)) = session.query_context(uri) {
                Ok(Some(DocContext {
                    snapshot,
                    source_unit,
                    source_id,
                    version: session.open_document_version(uri),
                }))
            } else if let Some(doc) = fallback.get(uri.as_str()) {
                let source_unit = single_document_source_unit(doc)?;
                Ok(Some(DocContext {
                    snapshot: &doc.analysis,
                    source_unit,
                    source_id: doc.source_id,
                    version: Some(doc.version()),
                }))
            } else {
                Ok(None)
            }
        }
        SessionState::SingleDocument(documents) => {
            let Some(doc) = documents.get(uri.as_str()) else {
                return Ok(None);
            };
            let source_unit = single_document_source_unit(doc)?;
            Ok(Some(DocContext {
                snapshot: &doc.analysis,
                source_unit,
                source_id: doc.source_id,
                version: Some(doc.version()),
            }))
        }
    }
}

pub(super) fn semantic_tokens_full_response(
    params: serde_json::Value,
    state: &SessionState,
    token_cache: &mut SemanticTokenCache,
) -> Result<Option<SemanticTokensResult>, RequestError> {
    let params: SemanticTokensParams = serde_json::from_value(params)
        .map_err(|error| RequestError::InvalidParams(error.to_string()))?;
    let Some(ctx) = resolve_doc_context(state, &params.text_document.uri)? else {
        return Ok(None);
    };
    let tokens =
        semantic_tokens::semantic_tokens_full(ctx.snapshot, ctx.source_unit, ctx.source_id)
            .map_err(map_position_error)?;
    let stored = token_cache.store_full(params.text_document.uri.as_str(), tokens);
    Ok(Some(SemanticTokensResult::Tokens(stored)))
}

pub(super) fn semantic_tokens_full_delta_response(
    params: serde_json::Value,
    state: &SessionState,
    token_cache: &mut SemanticTokenCache,
) -> Result<Option<SemanticTokensFullDeltaResult>, RequestError> {
    let params: SemanticTokensDeltaParams = serde_json::from_value(params)
        .map_err(|error| RequestError::InvalidParams(error.to_string()))?;
    let Some(ctx) = resolve_doc_context(state, &params.text_document.uri)? else {
        return Ok(None);
    };
    let tokens =
        semantic_tokens::semantic_tokens_full(ctx.snapshot, ctx.source_unit, ctx.source_id)
            .map_err(map_position_error)?;
    Ok(Some(token_cache.compute_delta(
        params.text_document.uri.as_str(),
        &params.previous_result_id,
        tokens,
    )))
}

pub(super) fn implementation_response(
    params: serde_json::Value,
    state: &SessionState,
) -> Result<Option<GotoDefinitionResponse>, RequestError> {
    let params: GotoImplementationParams = serde_json::from_value(params)
        .map_err(|error| RequestError::InvalidParams(error.to_string()))?;
    let pos = params.text_document_position_params;
    let uri = &pos.text_document.uri;
    let Some(ctx) = resolve_doc_context(state, uri)? else {
        return Ok(None);
    };
    let sources = ctx.snapshot.name_snapshot().sources();
    let Some(offset) =
        byte_offset(sources, ctx.source_id, pos.position).map_err(map_position_error)?
    else {
        return Ok(None);
    };
    match state {
        SessionState::Unit { session, .. } if session.contains_uri(uri) => {
            navigation_extras::implementations(ctx.snapshot, ctx.source_unit, offset, |target_su| {
                session.uri_for_source_unit(target_su)
            })
            .map_err(map_position_error)
        }
        _ => {
            navigation_extras::implementations(ctx.snapshot, ctx.source_unit, offset, |target_su| {
                (target_su == ctx.source_unit).then(|| uri.clone())
            })
            .map_err(map_position_error)
        }
    }
}

pub(super) fn document_highlight_response(
    params: serde_json::Value,
    state: &SessionState,
) -> Result<Option<Vec<DocumentHighlight>>, RequestError> {
    let params: DocumentHighlightParams = serde_json::from_value(params)
        .map_err(|error| RequestError::InvalidParams(error.to_string()))?;
    let pos = params.text_document_position_params;
    let Some(ctx) = resolve_doc_context(state, &pos.text_document.uri)? else {
        return Ok(None);
    };
    let sources = ctx.snapshot.name_snapshot().sources();
    let Some(offset) =
        byte_offset(sources, ctx.source_id, pos.position).map_err(map_position_error)?
    else {
        return Ok(None);
    };
    let highlights = navigation_extras::document_highlights(
        ctx.snapshot,
        ctx.source_unit,
        ctx.source_id,
        offset,
    )
    .map_err(map_position_error)?;
    Ok(Some(highlights))
}

pub(super) fn folding_range_response(
    params: serde_json::Value,
    state: &SessionState,
) -> Result<Option<Vec<FoldingRange>>, RequestError> {
    let params: FoldingRangeParams = serde_json::from_value(params)
        .map_err(|error| RequestError::InvalidParams(error.to_string()))?;
    let Some(ctx) = resolve_doc_context(state, &params.text_document.uri)? else {
        return Ok(None);
    };
    let ranges = navigation_extras::folding_ranges(ctx.snapshot, ctx.source_id)
        .map_err(map_position_error)?;
    Ok(Some(ranges))
}

pub(super) fn selection_range_response(
    params: serde_json::Value,
    state: &SessionState,
) -> Result<Option<Vec<SelectionRange>>, RequestError> {
    let params: SelectionRangeParams = serde_json::from_value(params)
        .map_err(|error| RequestError::InvalidParams(error.to_string()))?;
    let Some(ctx) = resolve_doc_context(state, &params.text_document.uri)? else {
        return Ok(None);
    };
    let ranges = navigation_extras::selection_range::selection_ranges(
        ctx.snapshot,
        ctx.source_id,
        &params.positions,
    )
    .map_err(map_position_error)?;
    Ok(Some(ranges))
}

pub(super) fn type_definition_response(
    params: serde_json::Value,
    state: &SessionState,
) -> Result<Option<GotoDefinitionResponse>, RequestError> {
    let params: GotoTypeDefinitionParams = serde_json::from_value(params)
        .map_err(|error| RequestError::InvalidParams(error.to_string()))?;
    let pos = params.text_document_position_params;
    let uri = &pos.text_document.uri;
    let Some(ctx) = resolve_doc_context(state, uri)? else {
        return Ok(None);
    };
    let sources = ctx.snapshot.name_snapshot().sources();
    let Some(offset) =
        byte_offset(sources, ctx.source_id, pos.position).map_err(map_position_error)?
    else {
        return Ok(None);
    };
    match state {
        SessionState::Unit { session, .. } if session.contains_uri(uri) => {
            navigation_extras::type_definition(
                ctx.snapshot,
                ctx.source_unit,
                ctx.source_id,
                offset,
                |target_su| session.uri_for_source_unit(target_su),
            )
            .map_err(map_position_error)
        }
        _ => navigation_extras::type_definition(
            ctx.snapshot,
            ctx.source_unit,
            ctx.source_id,
            offset,
            |target_su| (target_su == ctx.source_unit).then(|| uri.clone()),
        )
        .map_err(map_position_error),
    }
}

pub(super) fn code_action_response(
    params: serde_json::Value,
    state: &SessionState,
    supports_document_changes: bool,
    supports_code_action_literals: bool,
) -> Result<Option<CodeActionResponse>, RequestError> {
    let params: CodeActionParams = serde_json::from_value(params)
        .map_err(|error| RequestError::InvalidParams(error.to_string()))?;
    if !supports_code_action_literals {
        return Ok(Some(Vec::new()));
    }
    let uri = &params.text_document.uri;
    if let SessionState::Unit { session, .. } = state
        && session.contains_uri(uri)
        && !session.is_closed_document_fresh(uri)
    {
        return Ok(Some(Vec::new()));
    }
    let Some(ctx) = resolve_doc_context(state, uri)? else {
        return Ok(None);
    };
    let actions = code_actions::code_actions(
        ctx.snapshot,
        ctx.source_unit,
        ctx.source_id,
        uri,
        ctx.version,
        params.range,
        params.context.only.as_deref(),
        supports_document_changes,
    )
    .map_err(map_position_error)?;
    Ok(Some(actions))
}

pub(super) fn semantic_tokens_range_response(
    params: serde_json::Value,
    state: &SessionState,
) -> Result<Option<SemanticTokensRangeResult>, RequestError> {
    let params: SemanticTokensRangeParams = serde_json::from_value(params)
        .map_err(|error| RequestError::InvalidParams(error.to_string()))?;
    let Some(ctx) = resolve_doc_context(state, &params.text_document.uri)? else {
        return Ok(None);
    };
    let tokens = semantic_tokens::semantic_tokens_range(
        ctx.snapshot,
        ctx.source_unit,
        ctx.source_id,
        params.range,
    )
    .map_err(map_position_error)?;
    Ok(Some(SemanticTokensRangeResult::Tokens(tokens)))
}

pub(super) fn call_hierarchy_prepare_response(
    params: serde_json::Value,
    state: &SessionState,
) -> Result<Option<Vec<CallHierarchyItem>>, RequestError> {
    let params: CallHierarchyPrepareParams = serde_json::from_value(params)
        .map_err(|error| RequestError::InvalidParams(error.to_string()))?;
    let pos = params.text_document_position_params;
    let uri = &pos.text_document.uri;
    let Some(ctx) = resolve_doc_context(state, uri)? else {
        return Ok(None);
    };
    let sources = ctx.snapshot.name_snapshot().sources();
    let Some(offset) =
        byte_offset(sources, ctx.source_id, pos.position).map_err(map_position_error)?
    else {
        return Ok(None);
    };
    match state {
        SessionState::Unit { session, .. } if session.contains_uri(uri) => {
            navigation_extras::call_hierarchy::prepare_call_hierarchy(
                ctx.snapshot,
                ctx.source_unit,
                offset,
                |target_su| session.uri_for_source_unit(target_su),
            )
            .map_err(map_position_error)
        }
        _ => navigation_extras::call_hierarchy::prepare_call_hierarchy(
            ctx.snapshot,
            ctx.source_unit,
            offset,
            |target_su| (target_su == ctx.source_unit).then(|| uri.clone()),
        )
        .map_err(map_position_error),
    }
}

pub(super) fn call_hierarchy_incoming_calls_response(
    params: serde_json::Value,
    state: &SessionState,
) -> Result<Option<Vec<CallHierarchyIncomingCall>>, RequestError> {
    let params: CallHierarchyIncomingCallsParams = serde_json::from_value(params)
        .map_err(|error| RequestError::InvalidParams(error.to_string()))?;
    let uri = &params.item.uri;
    let Some(ctx) = resolve_doc_context(state, uri)? else {
        return Ok(None);
    };
    let calls = match state {
        SessionState::Unit { session, .. } if session.contains_uri(uri) => {
            navigation_extras::call_hierarchy::incoming_calls(
                ctx.snapshot,
                &params.item,
                |target_su| session.uri_for_source_unit(target_su),
            )
            .map_err(map_position_error)?
        }
        _ => navigation_extras::call_hierarchy::incoming_calls(
            ctx.snapshot,
            &params.item,
            |target_su| (target_su == ctx.source_unit).then(|| uri.clone()),
        )
        .map_err(map_position_error)?,
    };
    Ok(Some(calls))
}

pub(super) fn call_hierarchy_outgoing_calls_response(
    params: serde_json::Value,
    state: &SessionState,
) -> Result<Option<Vec<CallHierarchyOutgoingCall>>, RequestError> {
    let params: CallHierarchyOutgoingCallsParams = serde_json::from_value(params)
        .map_err(|error| RequestError::InvalidParams(error.to_string()))?;
    let uri = &params.item.uri;
    let Some(ctx) = resolve_doc_context(state, uri)? else {
        return Ok(None);
    };
    let calls = match state {
        SessionState::Unit { session, .. } if session.contains_uri(uri) => {
            navigation_extras::call_hierarchy::outgoing_calls(
                ctx.snapshot,
                &params.item,
                |target_su| session.uri_for_source_unit(target_su),
            )
            .map_err(map_position_error)?
        }
        _ => navigation_extras::call_hierarchy::outgoing_calls(
            ctx.snapshot,
            &params.item,
            |target_su| (target_su == ctx.source_unit).then(|| uri.clone()),
        )
        .map_err(map_position_error)?,
    };
    Ok(Some(calls))
}

pub(super) fn type_hierarchy_prepare_response(
    params: serde_json::Value,
    state: &SessionState,
) -> Result<Option<Vec<TypeHierarchyItem>>, RequestError> {
    let params: TypeHierarchyPrepareParams = serde_json::from_value(params)
        .map_err(|error| RequestError::InvalidParams(error.to_string()))?;
    let pos = params.text_document_position_params;
    let uri = &pos.text_document.uri;
    let Some(ctx) = resolve_doc_context(state, uri)? else {
        return Ok(None);
    };
    let sources = ctx.snapshot.name_snapshot().sources();
    let Some(offset) =
        byte_offset(sources, ctx.source_id, pos.position).map_err(map_position_error)?
    else {
        return Ok(None);
    };
    match state {
        SessionState::Unit { session, .. } if session.contains_uri(uri) => {
            navigation_extras::type_hierarchy::prepare_type_hierarchy(
                ctx.snapshot,
                ctx.source_unit,
                offset,
                |target_su| session.uri_for_source_unit(target_su),
            )
            .map_err(map_position_error)
        }
        _ => navigation_extras::type_hierarchy::prepare_type_hierarchy(
            ctx.snapshot,
            ctx.source_unit,
            offset,
            |target_su| (target_su == ctx.source_unit).then(|| uri.clone()),
        )
        .map_err(map_position_error),
    }
}

pub(super) fn type_hierarchy_supertypes_response(
    params: serde_json::Value,
    state: &SessionState,
) -> Result<Option<Vec<TypeHierarchyItem>>, RequestError> {
    let params: TypeHierarchySupertypesParams = serde_json::from_value(params)
        .map_err(|error| RequestError::InvalidParams(error.to_string()))?;
    let uri = &params.item.uri;
    let Some(ctx) = resolve_doc_context(state, uri)? else {
        return Ok(None);
    };
    let items = match state {
        SessionState::Unit { session, .. } if session.contains_uri(uri) => {
            navigation_extras::type_hierarchy::supertypes(ctx.snapshot, &params.item, |target_su| {
                session.uri_for_source_unit(target_su)
            })
            .map_err(map_position_error)?
        }
        _ => {
            navigation_extras::type_hierarchy::supertypes(ctx.snapshot, &params.item, |target_su| {
                (target_su == ctx.source_unit).then(|| uri.clone())
            })
            .map_err(map_position_error)?
        }
    };
    Ok(Some(items))
}

pub(super) fn type_hierarchy_subtypes_response(
    params: serde_json::Value,
    state: &SessionState,
) -> Result<Option<Vec<TypeHierarchyItem>>, RequestError> {
    let params: TypeHierarchySubtypesParams = serde_json::from_value(params)
        .map_err(|error| RequestError::InvalidParams(error.to_string()))?;
    let uri = &params.item.uri;
    let Some(ctx) = resolve_doc_context(state, uri)? else {
        return Ok(None);
    };
    let items = match state {
        SessionState::Unit { session, .. } if session.contains_uri(uri) => {
            navigation_extras::type_hierarchy::subtypes(ctx.snapshot, &params.item, |target_su| {
                session.uri_for_source_unit(target_su)
            })
            .map_err(map_position_error)?
        }
        _ => navigation_extras::type_hierarchy::subtypes(ctx.snapshot, &params.item, |target_su| {
            (target_su == ctx.source_unit).then(|| uri.clone())
        })
        .map_err(map_position_error)?,
    };
    Ok(Some(items))
}

pub(super) fn document_link_response(
    params: serde_json::Value,
    state: &SessionState,
) -> Result<Option<Vec<DocumentLink>>, RequestError> {
    let params: DocumentLinkParams = serde_json::from_value(params)
        .map_err(|error| RequestError::InvalidParams(error.to_string()))?;
    let uri = &params.text_document.uri;
    let Some(ctx) = resolve_doc_context(state, uri)? else {
        return Ok(None);
    };
    let links = match state {
        SessionState::Unit { session, .. } if session.contains_uri(uri) => {
            navigation_extras::document_links::document_links(
                ctx.snapshot,
                ctx.source_unit,
                ctx.source_id,
                |target_su| session.uri_for_source_unit(target_su),
            )
            .map_err(map_position_error)?
        }
        _ => navigation_extras::document_links::document_links(
            ctx.snapshot,
            ctx.source_unit,
            ctx.source_id,
            |target_su| (target_su == ctx.source_unit).then(|| uri.clone()),
        )
        .map_err(map_position_error)?,
    };
    Ok(Some(links))
}

pub(super) fn code_lens_response(
    params: serde_json::Value,
    state: &SessionState,
) -> Result<Option<Vec<CodeLens>>, RequestError> {
    let params: CodeLensParams = serde_json::from_value(params)
        .map_err(|error| RequestError::InvalidParams(error.to_string()))?;
    let uri = &params.text_document.uri;
    let Some(ctx) = resolve_doc_context(state, uri)? else {
        return Ok(None);
    };
    let lenses = match state {
        SessionState::Unit { session, .. } if session.contains_uri(uri) => {
            navigation_extras::code_lens::code_lenses(
                ctx.snapshot,
                ctx.source_unit,
                ctx.source_id,
                uri,
                |target_su| session.uri_for_source_unit(target_su),
            )
            .map_err(map_position_error)?
        }
        _ => navigation_extras::code_lens::code_lenses(
            ctx.snapshot,
            ctx.source_unit,
            ctx.source_id,
            uri,
            |target_su| (target_su == ctx.source_unit).then(|| uri.clone()),
        )
        .map_err(map_position_error)?,
    };
    Ok(Some(lenses))
}

pub(super) fn linked_editing_range_response(
    params: serde_json::Value,
    state: &SessionState,
) -> Result<Option<LinkedEditingRanges>, RequestError> {
    let params: LinkedEditingRangeParams = serde_json::from_value(params)
        .map_err(|error| RequestError::InvalidParams(error.to_string()))?;
    let pos = params.text_document_position_params;
    let Some(ctx) = resolve_doc_context(state, &pos.text_document.uri)? else {
        return Ok(None);
    };
    let sources = ctx.snapshot.name_snapshot().sources();
    let Some(offset) =
        byte_offset(sources, ctx.source_id, pos.position).map_err(map_position_error)?
    else {
        return Ok(None);
    };
    navigation_extras::linked_editing::linked_editing_ranges(
        ctx.snapshot,
        ctx.source_unit,
        ctx.source_id,
        offset,
    )
    .map_err(map_position_error)
}

pub(super) fn declaration_response(
    params: serde_json::Value,
    state: &SessionState,
) -> Result<Option<GotoDefinitionResponse>, RequestError> {
    let params: GotoDeclarationParams = serde_json::from_value(params)
        .map_err(|error| RequestError::InvalidParams(error.to_string()))?;
    let pos = params.text_document_position_params;
    let uri = &pos.text_document.uri;
    let Some(ctx) = resolve_doc_context(state, uri)? else {
        return Ok(None);
    };
    let sources = ctx.snapshot.name_snapshot().sources();
    let Some(offset) =
        byte_offset(sources, ctx.source_id, pos.position).map_err(map_position_error)?
    else {
        return Ok(None);
    };
    match state {
        SessionState::Unit { session, .. } if session.contains_uri(uri) => {
            navigation_extras::declaration::declaration(
                ctx.snapshot,
                ctx.source_unit,
                offset,
                |target_su| session.uri_for_source_unit(target_su),
            )
            .map_err(map_position_error)
        }
        _ => navigation_extras::declaration::declaration(
            ctx.snapshot,
            ctx.source_unit,
            offset,
            |target_su| (target_su == ctx.source_unit).then(|| uri.clone()),
        )
        .map_err(map_position_error),
    }
}

pub(super) fn range_formatting_response(
    params: serde_json::Value,
    state: &SessionState,
) -> Result<Option<Vec<TextEdit>>, RequestError> {
    let params: DocumentRangeFormattingParams = serde_json::from_value(params)
        .map_err(|error| RequestError::InvalidParams(error.to_string()))?;
    let Some(ctx) = resolve_doc_context(state, &params.text_document.uri)? else {
        return Ok(None);
    };
    let sources = ctx.snapshot.name_snapshot().sources();
    let parsed = ctx
        .snapshot
        .name_snapshot()
        .parsed_files()
        .iter()
        .find(|p| p.source_id() == ctx.source_id);
    crate::formatting::range_edits(sources, ctx.source_id, parsed, params.range)
        .map_err(RequestError::Internal)
}

pub(super) fn on_type_formatting_response(
    params: serde_json::Value,
    state: &SessionState,
) -> Result<Option<Vec<TextEdit>>, RequestError> {
    let params: DocumentOnTypeFormattingParams = serde_json::from_value(params)
        .map_err(|error| RequestError::InvalidParams(error.to_string()))?;
    let pos = params.text_document_position;
    let Some(ctx) = resolve_doc_context(state, &pos.text_document.uri)? else {
        return Ok(None);
    };
    let sources = ctx.snapshot.name_snapshot().sources();
    let parsed = ctx
        .snapshot
        .name_snapshot()
        .parsed_files()
        .iter()
        .find(|p| p.source_id() == ctx.source_id);
    crate::formatting::on_type_edits(sources, ctx.source_id, parsed, pos.position, &params.ch)
        .map_err(RequestError::Internal)
}

pub(super) fn try_dispatch_p3_request(
    method: &str,
    params: serde_json::Value,
    state: &SessionState,
    token_cache: &mut SemanticTokenCache,
    supports_document_changes: bool,
    supports_code_action_literals: bool,
) -> Option<Result<serde_json::Value, RequestError>> {
    macro_rules! to_json {
        ($expr:expr) => {
            ($expr).and_then(|value| {
                serde_json::to_value(value)
                    .map_err(|error| RequestError::Internal(error.to_string()))
            })
        };
    }
    Some(match method {
        SemanticTokensFullRequest::METHOD => {
            to_json!(semantic_tokens_full_response(params, state, token_cache))
        }
        SemanticTokensFullDeltaRequest::METHOD => {
            to_json!(semantic_tokens_full_delta_response(
                params,
                state,
                token_cache
            ))
        }
        SemanticTokensRangeRequest::METHOD => {
            to_json!(semantic_tokens_range_response(params, state))
        }
        DocumentHighlightRequest::METHOD => to_json!(document_highlight_response(params, state)),
        DocumentLinkRequest::METHOD => to_json!(document_link_response(params, state)),
        CodeLensRequest::METHOD => to_json!(code_lens_response(params, state)),
        LinkedEditingRange::METHOD => to_json!(linked_editing_range_response(params, state)),
        FoldingRangeRequest::METHOD => to_json!(folding_range_response(params, state)),
        SelectionRangeRequest::METHOD => to_json!(selection_range_response(params, state)),
        CallHierarchyPrepare::METHOD => to_json!(call_hierarchy_prepare_response(params, state)),
        CallHierarchyIncomingCalls::METHOD => {
            to_json!(call_hierarchy_incoming_calls_response(params, state))
        }
        CallHierarchyOutgoingCalls::METHOD => {
            to_json!(call_hierarchy_outgoing_calls_response(params, state))
        }
        TypeHierarchyPrepare::METHOD => to_json!(type_hierarchy_prepare_response(params, state)),
        TypeHierarchySupertypes::METHOD => {
            to_json!(type_hierarchy_supertypes_response(params, state))
        }
        TypeHierarchySubtypes::METHOD => to_json!(type_hierarchy_subtypes_response(params, state)),
        GotoDeclaration::METHOD => to_json!(declaration_response(params, state)),
        GotoTypeDefinition::METHOD => to_json!(type_definition_response(params, state)),
        GotoImplementation::METHOD => to_json!(implementation_response(params, state)),
        RangeFormatting::METHOD => to_json!(range_formatting_response(params, state)),
        OnTypeFormatting::METHOD => to_json!(on_type_formatting_response(params, state)),
        CodeActionRequest::METHOD => to_json!(code_action_response(
            params,
            state,
            supports_document_changes,
            supports_code_action_literals,
        )),
        _ => return None,
    })
}
