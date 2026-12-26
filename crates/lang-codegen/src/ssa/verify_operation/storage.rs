//! Typed storage construction, exchange, extraction, and projection contracts.

use super::{
    entity_type, is_boolean, is_first_class, nullable, place_type, single_value_result, value_type,
};
use crate::ssa::model::{
    self, EntityId, EntityType, Function, LoanKind, Module, Operation, Ownership, SsaTypeId,
    SsaTypeKind, ValueId,
};

pub(super) fn root_exchange_contract(
    module: &Module,
    function: &Function,
    owners: &[ValueId],
    loans: &[model::LoanId],
    results: &[EntityType],
) -> bool {
    let Some(ty) = owners
        .first()
        .and_then(|owner| value_type(function, *owner))
    else {
        return false;
    };
    lang_codegen_kernel::storage_op_contract::is_exchangeable_storage_type(
        is_first_class(module, ty),
        matches!(module.type_kind(ty), Some(SsaTypeKind::Unit)),
        matches!(
            module.type_kind(ty),
            Some(SsaTypeKind::ConcreteClosure { .. })
        ),
    ) && owners
        .iter()
        .all(|owner| value_type(function, *owner) == Some(ty))
        && loans.iter().all(|loan| {
            entity_type(function, EntityId::Loan(*loan))
                == EntityType::Loan {
                    kind: LoanKind::Exclusive,
                    target: ty,
                }
        })
        && results == [EntityType::Value(ty); 2]
}

pub(super) fn exclusive_reborrow_contract(
    function: &Function,
    source: model::LoanId,
    results: &[EntityType],
) -> bool {
    let ty = entity_type(function, EntityId::Loan(source));
    matches!(
        ty,
        EntityType::Loan {
            kind: LoanKind::Exclusive,
            ..
        }
    ) && results == [ty]
}

/// 归根保持 `source` 的类型与表示，两个操作数都须是共享 loan。
pub(super) fn shared_loan_rebase_contract(
    function: &Function,
    root: model::LoanId,
    source: model::LoanId,
    results: &[EntityType],
) -> bool {
    let shared = |loan| {
        let ty = entity_type(function, EntityId::Loan(loan));
        matches!(
            ty,
            EntityType::Loan {
                kind: LoanKind::Shared,
                ..
            }
        )
        .then_some(ty)
    };
    shared(root).is_some() && shared(source).is_some_and(|ty| results == [ty])
}

pub(super) fn element_swap_contract(
    function: &Function,
    root: Option<ValueId>,
    [left, right]: [model::LoanId; 2],
    results: &[EntityType],
) -> bool {
    let ty = entity_type(function, EntityId::Loan(left));
    let EntityType::Loan {
        kind: LoanKind::Exclusive,
        target,
    } = ty
    else {
        return false;
    };
    lang_codegen_kernel::storage_op_contract::element_swap_result_matches(
        ty == entity_type(function, EntityId::Loan(right)),
        root.is_some(),
        root.is_some_and(|root| value_type(function, root) == Some(target)),
        results == [EntityType::Value(target)],
        results.is_empty(),
    )
}

pub(super) fn root_place_owner(
    function: &Function,
    place: model::PlaceId,
) -> Option<model::ValueId> {
    let model::Definition::InstructionResult {
        instruction,
        index: 0,
    } = function.entity(EntityId::Place(place))?.definition
    else {
        return None;
    };
    match function.instruction(instruction)?.operation {
        Operation::RootPlace { owner } => Some(owner),
        _ => None,
    }
}

pub(super) fn aggregate_construct_contract(
    module: &Module,
    function: &Function,
    aggregate: SsaTypeId,
    fields: &[ValueId],
    results: &[EntityType],
) -> bool {
    if module.presence_payload_type(aggregate).is_some()
        && module.type_ownership(aggregate) == Some(Ownership::MoveOnly)
    {
        return false;
    }
    let Some(expected_fields) = module.aggregate_fields(aggregate) else {
        return false;
    };
    single_value_result(results) == Some(aggregate)
        && fields.len() == expected_fields.len()
        && fields
            .iter()
            .zip(expected_fields)
            .all(|(field, expected)| value_type(function, *field) == Some(*expected))
}

pub(super) fn nullable_loan_presence_contract(
    module: &Module,
    function: &Function,
    source: model::LoanId,
    results: &[EntityType],
) -> bool {
    let (is_shared, is_exclusive, target_kind) = match function
        .entity(EntityId::Loan(source))
        .map(|e| e.ty)
    {
        Some(EntityType::Loan { kind, target }) => {
            let target_kind = match module.type_kind(target) {
                Some(SsaTypeKind::NullableHandle { inner })
                    if matches!(module.type_kind(*inner), Some(SsaTypeKind::SharedOwner { .. })) =>
                {
                    lang_codegen_kernel::storage_op_contract::NullableLoanTargetKind::NullableHandleToSharedOwner
                }
                Some(SsaTypeKind::NullableHandle { .. }) => {
                    lang_codegen_kernel::storage_op_contract::NullableLoanTargetKind::NullableHandleOther
                }
                _ if module.nullable_string_payload(target).is_some() => {
                    lang_codegen_kernel::storage_op_contract::NullableLoanTargetKind::NullableString
                }
                Some(SsaTypeKind::InlineNullable { .. }) => {
                    lang_codegen_kernel::storage_op_contract::NullableLoanTargetKind::InlineNullable
                }
                _ if module.presence_payload_type(target).is_some() => {
                    lang_codegen_kernel::storage_op_contract::NullableLoanTargetKind::MapResult
                }
                _ => lang_codegen_kernel::storage_op_contract::NullableLoanTargetKind::Other,
            };
            (
                matches!(kind, LoanKind::Shared),
                matches!(kind, LoanKind::Exclusive),
                target_kind,
            )
        }
        _ => (
            false,
            false,
            lang_codegen_kernel::storage_op_contract::NullableLoanTargetKind::Other,
        ),
    };
    lang_codegen_kernel::storage_op_contract::nullable_loan_presence_allowed(
        is_shared,
        is_exclusive,
        target_kind,
        single_value_result(results).is_some_and(|ty| is_boolean(module, ty)),
    )
}

pub(super) fn nullable_take_contract(
    module: &Module,
    function: &Function,
    owner: ValueId,
    proof: model::LoanId,
    results: &[EntityType],
) -> bool {
    let Some(nullable) = value_type(function, owner) else {
        return false;
    };
    let Some(inner) = module.nullable_inner(nullable) else {
        return false;
    };
    entity_type(function, EntityId::Loan(proof))
        == EntityType::Loan {
            kind: LoanKind::Shared,
            target: inner,
        }
        && nullable::has_exact_branch_proof(function, owner, proof)
        && single_value_result(results) == Some(inner)
}

pub(super) fn aggregate_project_contract(
    module: &Module,
    function: &Function,
    aggregate: ValueId,
    field: usize,
    results: &[EntityType],
) -> bool {
    let Some(aggregate) = value_type(function, aggregate) else {
        return false;
    };
    let Some(field) = module
        .aggregate_fields(aggregate)
        .and_then(|fields| fields.get(field))
        .copied()
    else {
        return false;
    };
    module.type_ownership(field) == Some(model::Ownership::Copyable)
        && single_value_result(results) == Some(field)
}

pub(in crate::ssa) fn aggregate_explode_contract(
    module: &Module,
    function: &Function,
    aggregate: ValueId,
    results: &[EntityType],
) -> bool {
    let Some(aggregate) = value_type(function, aggregate) else {
        return false;
    };
    module.type_ownership(aggregate) == Some(model::Ownership::MoveOnly)
        && module.presence_payload_type(aggregate).is_none()
        && module.aggregate_fields(aggregate).is_some_and(|fields| {
            results
                == fields
                    .iter()
                    .copied()
                    .map(EntityType::Value)
                    .collect::<Vec<_>>()
        })
}

pub(super) fn heap_allocate_contract(
    module: &Module,
    function: &Function,
    owner: SsaTypeId,
    payload: ValueId,
    results: &[EntityType],
) -> bool {
    module.heap_payload(owner).is_some_and(|expected| {
        value_type(function, payload) == Some(expected)
            && single_value_result(results) == Some(owner)
    })
}

pub(super) fn shared_allocate_contract(
    module: &Module,
    function: &Function,
    owner: SsaTypeId,
    payload: ValueId,
    results: &[EntityType],
) -> bool {
    module.shared_payload(owner).is_some_and(|expected| {
        value_type(function, payload) == Some(expected)
            && single_value_result(results) == Some(owner)
    })
}

pub(super) fn tagged_construct_contract(
    module: &Module,
    function: &Function,
    tagged: SsaTypeId,
    variant: usize,
    payload: ValueId,
    results: &[EntityType],
) -> bool {
    module
        .tagged_variants(tagged)
        .and_then(|variants| variants.get(variant))
        .is_some_and(|expected| {
            value_type(function, payload) == Some(*expected)
                && single_value_result(results) == Some(tagged)
        })
}

pub(super) fn aggregate_copy_explode_contract(
    module: &Module,
    function: &Function,
    aggregate: ValueId,
    results: &[EntityType],
) -> bool {
    let Some(aggregate) = value_type(function, aggregate) else {
        return false;
    };
    module.type_ownership(aggregate) == Some(model::Ownership::Copyable)
        && module.aggregate_fields(aggregate).is_some_and(|fields| {
            results
                == fields
                    .iter()
                    .copied()
                    .map(EntityType::Value)
                    .collect::<Vec<_>>()
        })
}

pub(super) fn tagged_payload_place_contract(
    module: &Module,
    function: &Function,
    owner: ValueId,
    variant: usize,
    results: &[EntityType],
) -> bool {
    value_type(function, owner)
        .and_then(|tagged| module.tagged_variants(tagged))
        .and_then(|variants| variants.get(variant))
        .is_some_and(|payload| results == [EntityType::Place(*payload)])
}

pub(super) fn heap_payload_place_contract(
    module: &Module,
    function: &Function,
    owner: ValueId,
    results: &[EntityType],
) -> bool {
    value_type(function, owner)
        .and_then(|owner| module.heap_payload(owner))
        .is_some_and(|payload| results == [EntityType::Place(payload)])
}

pub(super) fn box_unbox_contract(
    module: &Module,
    function: &Function,
    owner: ValueId,
    results: &[EntityType],
) -> bool {
    let Some(SsaTypeKind::HeapOwner {
        payload: Some(payload),
        boxed: true,
        ..
    }) = value_type(function, owner).and_then(|ty| module.type_kind(ty))
    else {
        return false;
    };
    results == [EntityType::Value(*payload)]
}

pub(super) fn field_exchange_contract(
    module: &Module,
    function: &Function,
    field: SsaTypeId,
    loan: model::LoanId,
    replacement: ValueId,
    results: &[EntityType],
) -> bool {
    lang_codegen_kernel::storage_op_contract::field_exchange_contract_holds(
        is_first_class(module, field),
        matches!(module.type_kind(field), Some(SsaTypeKind::Unit)),
        matches!(
            module.type_kind(field),
            Some(SsaTypeKind::ConcreteClosure { .. })
        ),
        value_type(function, replacement) == Some(field),
        entity_type(function, EntityId::Loan(loan))
            == EntityType::Loan {
                kind: LoanKind::Exclusive,
                target: field,
            },
        results == [EntityType::Value(field)],
    )
}

pub(super) fn heap_field_type(
    module: &Module,
    function: &Function,
    receiver: model::LoanId,
    field: usize,
) -> Option<SsaTypeId> {
    let EntityType::Loan { target, .. } = function.entity(EntityId::Loan(receiver))?.ty else {
        return None;
    };
    module
        .heap_payload(target)
        .filter(|payload| module.presence_payload_type(*payload).is_none())
        .and_then(|payload| module.aggregate_fields(payload))
        .and_then(|fields| fields.get(field))
        .copied()
}

pub(super) fn inline_field_type(
    module: &Module,
    function: &Function,
    receiver: model::LoanId,
    field: usize,
) -> Option<SsaTypeId> {
    let EntityType::Loan { target, .. } = function.entity(EntityId::Loan(receiver))?.ty else {
        return None;
    };
    module
        .presence_payload_type(target)
        .is_none()
        .then_some(target)
        .and_then(|target| module.aggregate_fields(target))
        .and_then(|fields| fields.get(field))
        .copied()
}

pub(super) fn shared_payload_place_contract(
    module: &Module,
    function: &Function,
    owner: EntityId,
    results: &[EntityType],
) -> bool {
    let EntityId::Value(owner) = owner else {
        return false;
    };
    value_type(function, owner)
        .and_then(|owner| module.shared_payload(owner))
        .is_some_and(|payload| results == [EntityType::Place(payload)])
}

pub(super) fn field_place_contract(
    module: &Module,
    function: &Function,
    base: model::PlaceId,
    field: usize,
    results: &[EntityType],
) -> bool {
    place_type(function, base)
        .filter(|aggregate| module.presence_payload_type(*aggregate).is_none())
        .and_then(|aggregate| module.aggregate_fields(aggregate))
        .and_then(|fields| fields.get(field))
        .is_some_and(|field| results == [EntityType::Place(*field)])
}
