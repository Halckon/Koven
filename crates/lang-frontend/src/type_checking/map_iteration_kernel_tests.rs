use super::{
    IntrinsicTypeConstructor, MapIterationKind,
    map_iteration_kernel::{
        map_iteration_component_entry_valid_by, map_iteration_kind_from_constructor,
        map_iteration_kind_to_constructor, map_iteration_source_access_consistent,
    },
};

#[test]
fn map_iteration_constructor_roundtrip_and_non_map_rejection() {
    assert_eq!(
        map_iteration_kind_from_constructor(IntrinsicTypeConstructor::Map),
        Some(MapIterationKind::Map)
    );
    assert_eq!(
        map_iteration_kind_from_constructor(IntrinsicTypeConstructor::MutableMap),
        Some(MapIterationKind::MutableMap)
    );
    assert_eq!(
        map_iteration_kind_to_constructor(MapIterationKind::Map),
        IntrinsicTypeConstructor::Map
    );
    assert_eq!(
        map_iteration_kind_to_constructor(MapIterationKind::MutableMap),
        IntrinsicTypeConstructor::MutableMap
    );
    for kind in [MapIterationKind::Map, MapIterationKind::MutableMap] {
        let ctor = map_iteration_kind_to_constructor(kind);
        assert_eq!(map_iteration_kind_from_constructor(ctor), Some(kind));
    }
    for non_map in [
        IntrinsicTypeConstructor::Box,
        IntrinsicTypeConstructor::Rc,
        IntrinsicTypeConstructor::Array,
        IntrinsicTypeConstructor::List,
        IntrinsicTypeConstructor::MutableList,
        IntrinsicTypeConstructor::View,
    ] {
        assert_eq!(map_iteration_kind_from_constructor(non_map), None);
    }

    assert!(map_iteration_source_access_consistent(true, true));
    assert!(map_iteration_source_access_consistent(false, false));
    assert!(!map_iteration_source_access_consistent(true, false));
    assert!(!map_iteration_source_access_consistent(false, true));
}

#[test]
fn map_iteration_component_entry_short_circuits_before_expensive_lookups() {
    assert!(!map_iteration_component_entry_valid_by(
        false,
        true,
        || panic!("binding_registered must not run when symbol mismatches"),
        || panic!("loan_header_matches must not run when symbol mismatches"),
    ));
    assert!(!map_iteration_component_entry_valid_by(
        true,
        false,
        || panic!("binding_registered must not run for non-Shared binding"),
        || panic!("loan_header_matches must not run for non-Shared binding"),
    ));
    assert!(!map_iteration_component_entry_valid_by(
        true,
        true,
        || false,
        || panic!("loan_header_matches must not run when binding is unregistered"),
    ));
    assert!(map_iteration_component_entry_valid_by(
        true,
        true,
        || true,
        || true,
    ));
}
