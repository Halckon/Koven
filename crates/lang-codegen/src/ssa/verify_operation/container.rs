//! Typed SSA sequential container operation contracts.

use super::{
    super::model::{
        EntityId, EntityType, Function, FunctionId, LoanKind, Module, SequentialContainerKind,
        SsaTypeId, ValueId,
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
    results: &[EntityType],
) -> bool {
    let Some((_, element)) = module.sequential_container(container) else {
        return false;
    };
    let Some(initializer) = module.function(initializer) else {
        return false;
    };
    let Some(entry) = initializer.blocks.first() else {
        return false;
    };
    value_type(function, length).is_some_and(|ty| is_koven_int(module, ty))
        && single_value_result(results) == Some(container)
        && initializer.return_types == [element]
        && entry.parameters.len() == 1
        && entry.parameters.first().is_some_and(|parameter| {
            matches!(initializer.entity(*parameter).map(|data| data.ty), Some(EntityType::Value(ty)) if is_koven_int(module, ty))
        })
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
