//! F6 Slice 34：名称解析共享纯内核的 Kani 有界验证 harness。

use super::{
    ExternalSymbolKind, Namespace, SymbolKind,
    kernel::{
        ExistingBindingKind, ExternalDeclareAction, ReferenceResolutionStage, ScopeInsertAction,
        decide_external_declare, decide_scope_insert, external_namespace,
        is_forbidden_companion_constant_binding, lookup_scope_chain_first_hit,
        select_reference_resolution,
    },
};

fn any_namespace() -> Namespace {
    if kani::any() {
        Namespace::Type
    } else {
        Namespace::Value
    }
}

fn any_external_kind() -> ExternalSymbolKind {
    let tag: u8 = kani::any();
    kani::assume(tag < 3);
    match tag {
        0 => ExternalSymbolKind::Type,
        1 => ExternalSymbolKind::Value,
        _ => ExternalSymbolKind::Function,
    }
}

fn any_existing_binding() -> Option<ExistingBindingKind> {
    let tag: u8 = kani::any();
    kani::assume(tag < 3);
    match tag {
        0 => None,
        1 => Some(ExistingBindingKind::Single),
        _ => Some(ExistingBindingKind::Functions),
    }
}

fn any_symbol_kind() -> SymbolKind {
    let tag: u8 = kani::any();
    kani::assume(tag < 13);
    match tag {
        0 => SymbolKind::Classifier,
        1 => SymbolKind::ObjectValue,
        2 => SymbolKind::TypeParameter,
        3 => SymbolKind::Variable,
        4 => SymbolKind::Constant,
        5 => SymbolKind::Function,
        6 => SymbolKind::Field,
        7 => SymbolKind::EnumVariant,
        8 => SymbolKind::EnumCaseType,
        9 => SymbolKind::ValueParameter,
        10 => SymbolKind::LambdaParameter,
        11 => SymbolKind::ForBinding,
        _ => SymbolKind::DestructuringBinding,
    }
}

#[kani::proof]
fn verify_external_declare_and_scope_insert_exact() {
    let existing = any_existing_binding();
    let ext_kind = any_external_kind();
    let ns = external_namespace(ext_kind);
    assert_eq!(
        ns == Namespace::Type,
        matches!(ext_kind, ExternalSymbolKind::Type)
    );

    let ext_action = decide_external_declare(existing, ext_kind);
    let expected_ext = match (existing, ext_kind) {
        (None, ExternalSymbolKind::Function) => ExternalDeclareAction::InsertFunctions,
        (None, _) => ExternalDeclareAction::InsertSingle,
        (Some(ExistingBindingKind::Functions), ExternalSymbolKind::Function) => {
            ExternalDeclareAction::AppendOverload
        }
        (Some(_), _) => ExternalDeclareAction::Conflict,
    };
    assert_eq!(ext_action, expected_ext);

    let is_function: bool = kani::any();
    let first_is_synthetic: bool = kani::any();
    let is_implicit_it_name: bool = kani::any();
    let scope_action = decide_scope_insert(
        existing,
        is_function,
        first_is_synthetic,
        is_implicit_it_name,
    );
    match scope_action {
        ScopeInsertAction::InsertSingle => {
            assert!(existing.is_none() && !is_function);
        }
        ScopeInsertAction::InsertFunctions => {
            assert!(existing.is_none() && is_function);
        }
        ScopeInsertAction::AppendOverload => {
            assert!(matches!(existing, Some(ExistingBindingKind::Functions)) && is_function);
        }
        ScopeInsertAction::ReplaceSyntheticIt => {
            assert!(
                existing.is_some() && !is_function && first_is_synthetic && is_implicit_it_name
            );
        }
        ScopeInsertAction::Duplicate => {
            assert!(existing.is_some());
            assert!(!(matches!(existing, Some(ExistingBindingKind::Functions)) && is_function));
            assert!(!(!is_function && first_is_synthetic && is_implicit_it_name));
        }
    }
}

#[kani::proof]
fn verify_reference_resolution_and_companion_forbidden_exact() {
    let has_lexical: bool = kani::any();
    let has_external: bool = kani::any();
    let namespace = any_namespace();
    let has_payload: bool = kani::any();
    let has_later: bool = kani::any();

    let stage =
        select_reference_resolution(has_lexical, has_external, namespace, has_payload, has_later);
    if has_lexical {
        assert_eq!(stage, ReferenceResolutionStage::Lexical);
    } else if has_external {
        assert_eq!(stage, ReferenceResolutionStage::External);
    } else if namespace == Namespace::Type {
        assert_eq!(stage, ReferenceResolutionStage::Unresolved);
    } else if has_payload {
        assert_eq!(stage, ReferenceResolutionStage::PayloadCandidates);
    } else if has_later {
        assert_eq!(stage, ReferenceResolutionStage::LaterLocal);
    } else {
        assert_eq!(stage, ReferenceResolutionStage::Unresolved);
    }

    let binding_is_functions: bool = kani::any();
    let has_single_kind: bool = kani::any();
    let single_kind = if has_single_kind {
        Some(any_symbol_kind())
    } else {
        None
    };
    let forbidden =
        is_forbidden_companion_constant_binding(namespace, binding_is_functions, single_kind);
    let expected_forbidden = if binding_is_functions {
        namespace == Namespace::Value
    } else {
        matches!(
            single_kind,
            Some(SymbolKind::Field | SymbolKind::TypeParameter)
        )
    };
    assert_eq!(forbidden, expected_forbidden);
}

#[kani::proof]
#[kani::unwind(8)]
fn verify_lookup_scope_chain_innermost_len_6() {
    const N: usize = 6;
    let len: usize = kani::any();
    kani::assume(len >= 1 && len <= N);
    let start: usize = kani::any();
    kani::assume(start < len);

    let mut parents = [None; N];
    let mut has_hit = [false; N];
    let mut i = 0;
    while i < len {
        has_hit[i] = kani::any();
        if i > 0 {
            let has_parent: bool = kani::any();
            if has_parent {
                let p: usize = kani::any();
                kani::assume(p < i);
                parents[i] = Some(p);
            }
        }
        i += 1;
    }

    let result = lookup_scope_chain_first_hit(len, start, |s| parents[s], |s| has_hit[s]);

    // Independent reachability specification walking the same acyclic parent chain.
    let mut cur = Some(start);
    let mut expected = None;
    let mut steps = 0;
    while let Some(s) = cur {
        if steps >= len {
            break;
        }
        if has_hit[s] {
            expected = Some(s);
            break;
        }
        cur = parents[s];
        steps += 1;
    }
    assert_eq!(result, expected);
    if let Some(hit_scope) = result {
        assert!(hit_scope <= start);
        assert!(has_hit[hit_scope]);
    }
}
