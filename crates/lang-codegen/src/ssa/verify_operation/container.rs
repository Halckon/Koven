//! Typed SSA sequential container operation contracts.

use super::{
    super::model::{
        Definition, EntityId, EntityType, Function, FunctionId, LoanKind, Module, Operation,
        PlaceAccess, SequentialContainerKind, SsaTypeId, SsaTypeKind, TerminatorKind, ValueId,
    },
    is_koven_int, single_value_result, value_type,
};

pub(super) fn container_construct_contract(
    module: &Module,
    function: &Function,
    container: SsaTypeId,
    elements: &[ValueId],
    results: &[EntityType],
) -> bool {
    module
        .sequential_container(container)
        .is_some_and(|(_, element)| {
            single_value_result(results) == Some(container)
                && elements
                    .iter()
                    .all(|value| value_type(function, *value) == Some(element))
        })
}

pub(super) fn container_generate_contract(
    module: &Module,
    function: &Function,
    container: SsaTypeId,
    length: ValueId,
    initializer: FunctionId,
    arguments: &[EntityId],
    results: &[EntityType],
) -> bool {
    let Some((kind, element)) = module.sequential_container(container) else {
        return false;
    };
    let Some(initializer) = module.function(initializer) else {
        return false;
    };
    let Some(entry) = initializer.blocks.first() else {
        return false;
    };
    let Some((&index, formals)) = entry.parameters.split_last() else {
        return false;
    };
    let is_unit = |ty| matches!(module.type_kind(ty), Some(SsaTypeKind::Unit));
    let returns_match = initializer.return_types == [element]
        || (is_unit(element) && initializer.return_types.is_empty());
    if !value_type(function, length).is_some_and(|ty| is_koven_int(module, ty))
        || single_value_result(results) != Some(container)
        || !returns_match
        || initializer.receiver.is_some()
        || initializer.never_returns
        || initializer.borrow_return.is_some()
        || initializer.carrier_return.is_some()
        || arguments.len() != formals.len()
    {
        return false;
    }
    let index = initializer.entity(index).map(|data| data.ty);
    if arguments.is_empty() {
        return matches!(index, Some(EntityType::Value(ty)) if is_koven_int(module, ty));
    }
    // A synchronous list initializer may only borrow a scalar source and scalar
    // captures. In particular it cannot receive or return a callable owner.
    let is_scalar_primitive = |ty| {
        matches!(
            module.type_kind(ty),
            Some(
                SsaTypeKind::Boolean
                    | SsaTypeKind::Char
                    | SsaTypeKind::Integer { .. }
                    | SsaTypeKind::Float32
                    | SsaTypeKind::Float64
            )
        )
    };
    fn is_scalar_value_aggregate(
        module: &Module,
        ty: SsaTypeId,
        visited: &mut std::collections::BTreeSet<SsaTypeId>,
    ) -> bool {
        if !visited.insert(ty) {
            return false;
        }
        let ok = match module.type_kind(ty) {
            Some(
                SsaTypeKind::Boolean
                | SsaTypeKind::Char
                | SsaTypeKind::Integer { .. }
                | SsaTypeKind::Float32
                | SsaTypeKind::Float64,
            ) => true,
            Some(SsaTypeKind::Aggregate {
                fields,
                ownership: crate::ssa::model::Ownership::Copyable,
                ..
            }) => {
                !fields.is_empty()
                    && fields
                        .iter()
                        .all(|&field| is_scalar_value_aggregate(module, field, visited))
            }
            _ => false,
        };
        visited.remove(&ty);
        ok
    }
    if kind != SequentialContainerKind::List
        || !(is_scalar_primitive(element)
            || is_unit(element)
            || is_scalar_value_aggregate(module, element, &mut std::collections::BTreeSet::new()))
        || !matches!(
            index,
            Some(EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            }) if is_koven_int(module, target)
        )
    {
        return false;
    }
    let mut exclusive = false;
    for (i, (&argument, &formal)) in arguments.iter().zip(formals).enumerate() {
        let Some(ty @ EntityType::Loan { kind, target }) = function.entity(argument).map(|d| d.ty)
        else {
            return false;
        };
        if initializer.entity(formal).map(|d| d.ty) != Some(ty) {
            return false;
        }
        if i == 0 {
            use SequentialContainerKind::{Array, List, MutableList};
            let supported = match module.type_kind(target) {
                // A view can only derive from List, even when the other
                // sequential containers are admissible as direct inputs.
                Some(SsaTypeKind::RangeView { source }) => {
                    matches!(module.sequential_container(*source), Some((List, _)))
                }
                _ => matches!(
                    module.sequential_container(target),
                    Some((Array | List | MutableList, _))
                ),
            };
            if kind != LoanKind::Shared || !supported {
                return false;
            }
        } else if is_scalar_primitive(target) {
            exclusive |= kind == LoanKind::Exclusive;
        } else {
            return false;
        }
    }
    exclusive && list_initializer_thunk(initializer).is_some()
}

/// The private initializer forwards the exact capture loans in order. Its last
/// operand is a fresh element loan, never the index or a same-typed capture.
pub(in crate::ssa) fn list_initializer_thunk(init: &Function) -> Option<FunctionId> {
    let [block] = init.blocks.as_slice() else {
        return None;
    };
    let [
        EntityId::Loan(source),
        captures @ ..,
        EntityId::Loan(index_param),
    ] = block.parameters.as_slice()
    else {
        return None;
    };
    let mut calls = init
        .instructions
        .iter()
        .filter_map(|row| match &row.operation {
            Operation::DirectCall {
                callee,
                receiver,
                arguments,
            } => Some((*callee, receiver, arguments, row.results.as_slice())),
            _ => None,
        });
    let (thunk, None, arguments, results) = calls.next()? else {
        return None;
    };
    let return_ok = match results {
        [EntityId::Value(result)] => matches!(&block.terminator.as_ref()?.kind,
            TerminatorKind::Return { values } if values.as_slice() == [*result]),
        [] => matches!(&block.terminator.as_ref()?.kind,
            TerminatorKind::Return { values } if values.is_empty()),
        _ => false,
    };
    if !return_ok {
        return None;
    }
    let (&element, prefix) = arguments.split_last()?;
    if calls.next().is_some() || prefix != captures {
        return None;
    }
    let operation = |entity| {
        let Definition::InstructionResult { instruction, .. } = init.entity(entity)?.definition
        else {
            return None;
        };
        Some(&init.instruction(instruction)?.operation)
    };
    let Operation::BorrowBegin {
        place,
        kind: LoanKind::Shared,
    } = operation(element)?
    else {
        return None;
    };
    let (owner, index) = match operation(EntityId::Place(*place))? {
        Operation::ContainerElementPlace {
            owner: EntityId::Loan(owner),
            index,
        }
        | Operation::RangeElementPlace { view: owner, index } => (owner, index),
        _ => return None,
    };
    (owner == source
        && matches!(operation(EntityId::Value(*index))?,
        Operation::Read { source: PlaceAccess::Loan(loan) } if loan == index_param))
    .then_some(thunk)
}

pub(super) fn container_length_contract(
    module: &Module,
    function: &Function,
    owner: EntityId,
    results: &[EntityType],
) -> bool {
    let Some(entity_ty) = function.entity(owner).map(|entity| entity.ty) else {
        return false;
    };
    let role = match entity_ty {
        EntityType::Value(_) => {
            lang_codegen_kernel::container_access_contract::ContainerOwnerRole::Value
        }
        EntityType::Loan {
            kind: LoanKind::Shared,
            ..
        } => lang_codegen_kernel::container_access_contract::ContainerOwnerRole::SharedLoan,
        EntityType::Loan {
            kind: LoanKind::Exclusive,
            ..
        } => lang_codegen_kernel::container_access_contract::ContainerOwnerRole::ExclusiveLoan,
        EntityType::Place(_) => {
            lang_codegen_kernel::container_access_contract::ContainerOwnerRole::Place
        }
    };
    lang_codegen_kernel::container_access_contract::container_length_allowed(
        role,
        module
            .sequential_container(entity_ty.semantic_type())
            .is_some(),
        single_value_result(results).is_some_and(|ty| is_koven_int(module, ty)),
    )
}

pub(super) fn container_element_place_contract(
    module: &Module,
    function: &Function,
    owner: EntityId,
    index: ValueId,
    results: &[EntityType],
) -> bool {
    let Some(entity_ty) = function.entity(owner).map(|entity| entity.ty) else {
        return false;
    };
    let role = match entity_ty {
        EntityType::Value(_) => {
            lang_codegen_kernel::container_access_contract::ContainerOwnerRole::Value
        }
        EntityType::Loan {
            kind: LoanKind::Shared,
            ..
        } => lang_codegen_kernel::container_access_contract::ContainerOwnerRole::SharedLoan,
        EntityType::Loan {
            kind: LoanKind::Exclusive,
            ..
        } => lang_codegen_kernel::container_access_contract::ContainerOwnerRole::ExclusiveLoan,
        EntityType::Place(_) => {
            lang_codegen_kernel::container_access_contract::ContainerOwnerRole::Place
        }
    };
    let Some((container, element)) = module.sequential_container(entity_ty.semantic_type()) else {
        return false;
    };
    let kind = match container {
        SequentialContainerKind::List => {
            lang_codegen_kernel::container_access_contract::SeqContainerKind::List
        }
        SequentialContainerKind::MutableList => {
            lang_codegen_kernel::container_access_contract::SeqContainerKind::MutableList
        }
        _ => lang_codegen_kernel::container_access_contract::SeqContainerKind::FixedArray,
    };
    lang_codegen_kernel::container_access_contract::container_element_place_allowed(
        role,
        kind,
        value_type(function, index).is_some_and(|ty| is_koven_int(module, ty)),
        results == [EntityType::Place(element)],
    )
}

fn mutable_list_element_type(
    module: &Module,
    function: &Function,
    owner: ValueId,
) -> Option<SsaTypeId> {
    let (kind, elem_ty) =
        value_type(function, owner).and_then(|container| module.sequential_container(container))?;
    (kind == SequentialContainerKind::MutableList).then_some(elem_ty)
}

pub(super) fn container_append_contract(
    module: &Module,
    function: &Function,
    owner: ValueId,
    element: ValueId,
    results: &[EntityType],
) -> bool {
    mutable_list_element_type(module, function, owner) == value_type(function, element)
        && single_value_result(results) == value_type(function, owner)
}

pub(super) fn container_clear_contract(
    module: &Module,
    function: &Function,
    owner: ValueId,
    results: &[EntityType],
) -> bool {
    mutable_list_element_type(module, function, owner).is_some()
        && single_value_result(results) == value_type(function, owner)
}

pub(super) fn container_remove_at_contract(
    module: &Module,
    function: &Function,
    owner: ValueId,
    index: ValueId,
    results: &[EntityType],
) -> bool {
    let Some(elem_ty) = mutable_list_element_type(module, function, owner) else {
        return false;
    };
    let Some(owner_type) = value_type(function, owner) else {
        return false;
    };
    value_type(function, index).is_some_and(|ty| is_koven_int(module, ty))
        && results == [EntityType::Value(elem_ty), EntityType::Value(owner_type)]
}

pub(super) fn container_insert_at_contract(
    module: &Module,
    function: &Function,
    owner: ValueId,
    index: ValueId,
    element: ValueId,
    results: &[EntityType],
) -> bool {
    mutable_list_element_type(module, function, owner) == value_type(function, element)
        && value_type(function, index).is_some_and(|ty| is_koven_int(module, ty))
        && single_value_result(results) == value_type(function, owner)
}

pub(super) fn container_remove_endpoint_contract(
    module: &Module,
    function: &Function,
    owner: ValueId,
    results: &[EntityType],
) -> bool {
    let Some((kind, elem_ty)) =
        value_type(function, owner).and_then(|container| module.sequential_container(container))
    else {
        return false;
    };
    let Some(owner_type) = value_type(function, owner) else {
        return false;
    };
    kind == SequentialContainerKind::MutableList
        && results == [EntityType::Value(elem_ty), EntityType::Value(owner_type)]
}

pub(super) fn container_replace_contract(
    module: &Module,
    function: &Function,
    owner: ValueId,
    index: ValueId,
    value: ValueId,
    results: &[EntityType],
) -> bool {
    let Some((kind, element)) =
        value_type(function, owner).and_then(|container| module.sequential_container(container))
    else {
        return false;
    };
    lang_codegen_kernel::container_access_contract::container_replace_allowed(
        kind.elements_are_mutable(),
        results.is_empty(),
        value_type(function, index).is_some_and(|ty| is_koven_int(module, ty)),
        value_type(function, value) == Some(element),
    )
}

pub(super) fn container_swap_contract(
    module: &Module,
    function: &Function,
    owner: EntityId,
    first_index: ValueId,
    second_index: ValueId,
    results: &[EntityType],
) -> bool {
    let Some(entity_ty) = function.entity(owner).map(|entity| entity.ty) else {
        return false;
    };
    let owner_ty = match entity_ty {
        EntityType::Value(ty)
        | EntityType::Loan {
            kind: LoanKind::Exclusive,
            target: ty,
        } => ty,
        EntityType::Loan {
            kind: LoanKind::Shared,
            ..
        }
        | EntityType::Place(_) => return false,
    };
    let Some((kind, _)) = module.sequential_container(owner_ty) else {
        return false;
    };
    kind.elements_are_mutable()
        && results.is_empty()
        && value_type(function, first_index).is_some_and(|ty| is_koven_int(module, ty))
        && value_type(function, second_index).is_some_and(|ty| is_koven_int(module, ty))
}

pub(super) fn container_mutate_inout_contract(
    module: &Module,
    function: &Function,
    loan: super::super::model::LoanId,
    kind: super::super::model::MutableListMutationKind,
    index: Option<ValueId>,
    element: Option<ValueId>,
    results: &[EntityType],
) -> bool {
    use super::super::model::MutableListMutationKind as K;
    let EntityType::Loan {
        kind: LoanKind::Exclusive,
        target,
    } = super::entity_type(function, EntityId::Loan(loan))
    else {
        return false;
    };
    let Some((SequentialContainerKind::MutableList, elem_ty)) = module.sequential_container(target)
    else {
        return false;
    };
    let int_ok =
        |idx: ValueId| value_type(function, idx).is_some_and(|ty| is_koven_int(module, ty));
    match (kind, index, element) {
        (K::Clear, None, None) => results.is_empty(),
        (K::RemoveAt, Some(idx), None) => int_ok(idx) && results == [EntityType::Value(elem_ty)],
        (K::RemoveFirst | K::RemoveLast, None, None) => results == [EntityType::Value(elem_ty)],
        (K::InsertAt, Some(idx), Some(elem)) => {
            results.is_empty() && int_ok(idx) && value_type(function, elem) == Some(elem_ty)
        }
        _ => false,
    }
}
