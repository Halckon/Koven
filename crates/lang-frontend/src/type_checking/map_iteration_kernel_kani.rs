//! Kani 有界模型检验 harness：验证 `map_iteration_kernel` 的构造器双射、来源访问一致性与分量校验短路门。

use super::{
    IntrinsicTypeConstructor, MapIterationKind,
    map_iteration_kernel::{
        map_iteration_component_entry_valid_by, map_iteration_kind_from_constructor,
        map_iteration_kind_to_constructor, map_iteration_source_access_consistent,
    },
};

fn any_intrinsic_constructor() -> IntrinsicTypeConstructor {
    match kani::any::<u8>() % 8 {
        0 => IntrinsicTypeConstructor::Box,
        1 => IntrinsicTypeConstructor::Rc,
        2 => IntrinsicTypeConstructor::Array,
        3 => IntrinsicTypeConstructor::List,
        4 => IntrinsicTypeConstructor::MutableList,
        5 => IntrinsicTypeConstructor::Map,
        6 => IntrinsicTypeConstructor::MutableMap,
        _ => IntrinsicTypeConstructor::View,
    }
}

#[kani::proof]
fn verify_map_iteration_constructor_bijection_exhaustive() {
    // Exact forward and reverse mappings for each Map constructor individually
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

    let ctor = any_intrinsic_constructor();
    match map_iteration_kind_from_constructor(ctor) {
        Some(kind) => {
            assert_eq!(map_iteration_kind_to_constructor(kind), ctor);
            assert!(matches!(
                ctor,
                IntrinsicTypeConstructor::Map | IntrinsicTypeConstructor::MutableMap
            ));
        }
        None => {
            assert!(!matches!(
                ctor,
                IntrinsicTypeConstructor::Map | IntrinsicTypeConstructor::MutableMap
            ));
        }
    }

    let kind = if kani::any::<bool>() {
        MapIterationKind::Map
    } else {
        MapIterationKind::MutableMap
    };
    assert_eq!(
        map_iteration_kind_from_constructor(map_iteration_kind_to_constructor(kind)),
        Some(kind)
    );
}

#[kani::proof]
fn verify_map_iteration_source_access_consistent_exhaustive() {
    let origin_temp: bool = kani::any();
    let access_temp: bool = kani::any();
    assert_eq!(
        map_iteration_source_access_consistent(origin_temp, access_temp),
        origin_temp == access_temp
    );
}

#[kani::proof]
fn verify_map_iteration_component_entry_valid_short_circuit_exhaustive() {
    let sym_ok: bool = kani::any();
    let shared_ok: bool = kani::any();
    let reg_ok: bool = kani::any();
    let loan_ok: bool = kani::any();

    let mut reg_called = false;
    let mut loan_called = false;

    let res = map_iteration_component_entry_valid_by(
        sym_ok,
        shared_ok,
        || {
            reg_called = true;
            reg_ok
        },
        || {
            loan_called = true;
            loan_ok
        },
    );

    assert_eq!(reg_called, sym_ok && shared_ok);
    assert_eq!(loan_called, sym_ok && shared_ok && reg_ok);
    assert_eq!(res, sym_ok && shared_ok && reg_ok && loan_ok);
}
