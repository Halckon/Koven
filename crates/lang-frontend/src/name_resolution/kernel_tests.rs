use super::{
    ExternalSymbolKind, Namespace, SymbolKind,
    kernel::{
        ExistingBindingKind, ExternalDeclareAction, ReferenceResolutionStage, ScopeInsertAction,
        decide_external_declare, decide_scope_insert, external_namespace,
        is_forbidden_companion_constant_binding, lookup_scope_chain_first_hit,
        select_reference_resolution,
    },
};

#[test]
fn external_declare_and_scope_insert_cover_overload_and_synthetic_it() {
    assert_eq!(
        external_namespace(ExternalSymbolKind::Type),
        Namespace::Type
    );
    assert_eq!(
        external_namespace(ExternalSymbolKind::Value),
        Namespace::Value
    );
    assert_eq!(
        external_namespace(ExternalSymbolKind::Function),
        Namespace::Value
    );

    assert_eq!(
        decide_external_declare(
            Some(ExistingBindingKind::Functions),
            ExternalSymbolKind::Function
        ),
        ExternalDeclareAction::AppendOverload
    );
    assert_eq!(
        decide_external_declare(
            Some(ExistingBindingKind::Single),
            ExternalSymbolKind::Function
        ),
        ExternalDeclareAction::Conflict
    );
    assert_eq!(
        decide_scope_insert(Some(ExistingBindingKind::Single), false, true, true),
        ScopeInsertAction::ReplaceSyntheticIt
    );
    assert_eq!(
        decide_scope_insert(Some(ExistingBindingKind::Single), true, true, true),
        ScopeInsertAction::Duplicate
    );
}

#[test]
fn reference_resolution_precedence_and_companion_forbidden() {
    assert_eq!(
        select_reference_resolution(true, true, Namespace::Value, true, true),
        ReferenceResolutionStage::Lexical
    );
    assert_eq!(
        select_reference_resolution(false, false, Namespace::Type, true, true),
        ReferenceResolutionStage::Unresolved
    );
    assert_eq!(
        select_reference_resolution(false, false, Namespace::Value, false, true),
        ReferenceResolutionStage::LaterLocal
    );
    assert!(is_forbidden_companion_constant_binding(
        Namespace::Value,
        true,
        None
    ));
    assert!(!is_forbidden_companion_constant_binding(
        Namespace::Type,
        true,
        None
    ));
    assert!(is_forbidden_companion_constant_binding(
        Namespace::Value,
        false,
        Some(SymbolKind::Field)
    ));
    assert!(is_forbidden_companion_constant_binding(
        Namespace::Type,
        false,
        Some(SymbolKind::TypeParameter)
    ));
    assert!(!is_forbidden_companion_constant_binding(
        Namespace::Value,
        false,
        Some(SymbolKind::Constant)
    ));
}

#[test]
fn lookup_scope_chain_skips_companion_instance_scope() {
    // 0: File, 1: Classifier (parent 0), 2: Companion (parent 0, skipping 1), 3: Function (parent 2)
    let parents = [None, Some(0), Some(0), Some(2)];
    let hit_only_instance = [false, true, false, false];
    assert_eq!(
        lookup_scope_chain_first_hit(parents.len(), 3, |s| parents[s], |s| hit_only_instance[s]),
        None
    );

    let hit_file_and_companion = [true, true, true, false];
    assert_eq!(
        lookup_scope_chain_first_hit(
            parents.len(),
            3,
            |s| parents[s],
            |s| hit_file_and_companion[s]
        ),
        Some(2)
    );
}
