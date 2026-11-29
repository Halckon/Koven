//! 名称解析共享纯内核（零堆分配，供生产解析器与 Kani 证明共用）。

use super::{ExternalSymbolKind, Namespace, SymbolKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExistingBindingKind {
    Single,
    Functions,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExternalDeclareAction {
    InsertSingle,
    InsertFunctions,
    AppendOverload,
    Conflict,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScopeInsertAction {
    InsertSingle,
    InsertFunctions,
    AppendOverload,
    ReplaceSyntheticIt,
    Duplicate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReferenceResolutionStage {
    Lexical,
    External,
    PayloadCandidates,
    LaterLocal,
    Unresolved,
}

#[must_use]
pub(crate) const fn external_namespace(kind: ExternalSymbolKind) -> Namespace {
    match kind {
        ExternalSymbolKind::Type => Namespace::Type,
        ExternalSymbolKind::Value | ExternalSymbolKind::Function => Namespace::Value,
    }
}

#[must_use]
pub(crate) const fn decide_external_declare(
    existing: Option<ExistingBindingKind>,
    kind: ExternalSymbolKind,
) -> ExternalDeclareAction {
    match (existing, kind) {
        (None, ExternalSymbolKind::Function) => ExternalDeclareAction::InsertFunctions,
        (None, ExternalSymbolKind::Type | ExternalSymbolKind::Value) => {
            ExternalDeclareAction::InsertSingle
        }
        (Some(ExistingBindingKind::Functions), ExternalSymbolKind::Function) => {
            ExternalDeclareAction::AppendOverload
        }
        (Some(_), _) => ExternalDeclareAction::Conflict,
    }
}

#[must_use]
pub(crate) const fn decide_scope_insert(
    existing: Option<ExistingBindingKind>,
    is_function: bool,
    first_is_synthetic: bool,
    is_implicit_it_name: bool,
) -> ScopeInsertAction {
    match (existing, is_function) {
        (None, true) => ScopeInsertAction::InsertFunctions,
        (None, false) => ScopeInsertAction::InsertSingle,
        (Some(ExistingBindingKind::Functions), true) => ScopeInsertAction::AppendOverload,
        (Some(_), false) if first_is_synthetic && is_implicit_it_name => {
            ScopeInsertAction::ReplaceSyntheticIt
        }
        (Some(_), _) => ScopeInsertAction::Duplicate,
    }
}

#[must_use]
pub(crate) const fn select_reference_resolution(
    has_lexical: bool,
    has_external: bool,
    namespace: Namespace,
    has_payload_candidates: bool,
    has_later_local: bool,
) -> ReferenceResolutionStage {
    if has_lexical {
        ReferenceResolutionStage::Lexical
    } else if has_external {
        ReferenceResolutionStage::External
    } else if matches!(namespace, Namespace::Value) {
        if has_payload_candidates {
            ReferenceResolutionStage::PayloadCandidates
        } else if has_later_local {
            ReferenceResolutionStage::LaterLocal
        } else {
            ReferenceResolutionStage::Unresolved
        }
    } else {
        ReferenceResolutionStage::Unresolved
    }
}

#[must_use]
pub(crate) const fn is_forbidden_companion_constant_binding(
    namespace: Namespace,
    binding_is_functions: bool,
    single_kind: Option<SymbolKind>,
) -> bool {
    if binding_is_functions {
        matches!(namespace, Namespace::Value)
    } else {
        matches!(
            single_kind,
            Some(SymbolKind::Field | SymbolKind::TypeParameter)
        )
    }
}

/// 在严格递减父链（`parent < id`）中查找距离 `start` 最近的命中作用域。
#[must_use]
pub(crate) fn lookup_scope_chain_first_hit(
    scope_count: usize,
    start: usize,
    mut parent_of: impl FnMut(usize) -> Option<usize>,
    mut has_hit: impl FnMut(usize) -> bool,
) -> Option<usize> {
    let mut current = start;
    while current < scope_count {
        if has_hit(current) {
            return Some(current);
        }
        let parent = parent_of(current)?;
        if parent >= current {
            return None;
        }
        current = parent;
    }
    None
}
