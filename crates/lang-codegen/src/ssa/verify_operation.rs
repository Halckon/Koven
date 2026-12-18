//! Typed SSA operation 的局部类型契约。

mod channel;
mod container;
mod net;
mod scalar;
mod storage;
mod text;
mod thread;
use container::{
    container_append_contract, container_clear_contract, container_construct_contract,
    container_element_place_contract, container_generate_contract, container_insert_at_contract,
    container_length_contract, container_remove_at_contract, container_remove_endpoint_contract,
    container_replace_contract,
};
pub(in crate::ssa) use storage::aggregate_explode_contract;
use storage::{
    aggregate_construct_contract, aggregate_copy_explode_contract, aggregate_project_contract,
    box_unbox_contract, field_exchange_contract, field_place_contract, heap_allocate_contract,
    heap_field_type, heap_payload_place_contract, inline_field_type, nullable_take_contract,
    root_exchange_contract, root_place_owner, shared_allocate_contract,
    shared_payload_place_contract, tagged_construct_contract, tagged_payload_place_contract,
};

use scalar::{binary_contract, checked_arithmetic_contract, comparison_contract, float_contract};
use text::{
    string_binary_contract, string_from_scalar_contract, string_literal_contract,
    string_order_contract,
};

use super::borrow_result_support::verify_range as range;
use super::verify_ownership::root_exchange::integer;
use callable::{
    callable_invoke_contract, closure_construct_contract, direct_call_contract,
    function_address_contract,
};
pub(in crate::ssa) use integer::verify_borrow_result;
use integer::{constant_contract, map};
use range::nullable;
pub(super) use range::{
    callable, parameter as range_parameter, return_contract as range_return_contract,
    verify_signature as range_verify_signature,
};

use super::{
    model::{
        BinaryOperator, ComparisonOperator, EntityId, EntityType, FileCall, Function, Instruction,
        LoanId, LoanKind, Module, Operation, Ownership, PlaceAccess, SsaTypeId, SsaTypeKind,
        ValueId,
    },
    verify::{VerifyError, VerifyErrorKind, VerifyLocation},
};

/// Plain heap owner and its exact nullable handle use the same pointer slot.
fn shared_nullable_heap_widening(
    module: &Module,
    source_kind: LoanKind,
    actual: SsaTypeId,
    expected: SsaTypeId,
) -> bool {
    source_kind == LoanKind::Shared
        && matches!(
            module.type_kind(actual),
            Some(SsaTypeKind::HeapOwner { boxed: false, .. })
        )
        && matches!(
            module.type_kind(expected),
            Some(SsaTypeKind::NullableHandle { inner }) if *inner == actual
        )
}

#[cfg(test)]
#[test]
fn nullable_heap_shared_widening_rejects_wrong_inner_and_exclusive_source() {
    let mut program = super::model::Program::default();
    let module = program.add_module("nullable-heap-borrow-contract");
    let module = program.module_mut(module).unwrap();
    let original = module.declare_heap_owner("Original").unwrap();
    let other = module.declare_heap_owner("Other").unwrap();
    let boxed = module.declare_box_owner("Boxed").unwrap();
    let nullable = module.add_nullable_handle_type(original).unwrap();
    let wrong = module.add_nullable_handle_type(other).unwrap();
    let boxed_nullable = module.add_nullable_handle_type(boxed).unwrap();
    assert!(shared_nullable_heap_widening(
        module,
        LoanKind::Shared,
        original,
        nullable
    ));
    assert!(!shared_nullable_heap_widening(
        module,
        LoanKind::Shared,
        original,
        wrong
    ));
    assert!(!shared_nullable_heap_widening(
        module,
        LoanKind::Exclusive,
        original,
        nullable
    ));
    assert!(!shared_nullable_heap_widening(
        module,
        LoanKind::Shared,
        boxed,
        boxed_nullable
    ));
}

pub(super) fn verify_operation(
    module: &Module,
    function: &Function,
    instruction: &Instruction,
    errors: &mut Vec<VerifyError>,
) {
    let results = instruction
        .results
        .iter()
        .map(|entity| entity_type(function, *entity))
        .collect::<Vec<_>>();
    let valid = match &instruction.operation {
        Operation::Constant(constant) => constant_contract(module, constant, &results),
        Operation::PrintLiteral { bytes } => results.is_empty() && bytes.last() == Some(&b'\n'),
        Operation::StringLiteral { string, bytes } => {
            string_literal_contract(module, *string, bytes, &results)
        }
        Operation::StringFromScalar { scalar } => {
            string_from_scalar_contract(module, function, *scalar, &results)
        }
        Operation::StringAppend { owner, fragment } => {
            let owner = EntityId::Value(*owner);
            owner != *fragment
                && string_binary_contract(module, function, owner, *fragment, &results, false)
        }
        Operation::StringConcat { left, right } => {
            string_binary_contract(module, function, *left, *right, &results, false)
        }
        Operation::StringClone { source } => shared_string_loan_type(module, function, *source)
            .is_some_and(|ty| single_value_result(&results) == Some(ty)),
        Operation::StringByteLength { source }
        | Operation::StdoutWrite { source }
        | Operation::StderrWrite { source } => {
            shared_string_loan_type(module, function, *source).is_some()
                && single_value_result(&results).is_some_and(|ty| is_koven_int(module, ty))
        }
        Operation::StringByteAt { source, index } => {
            shared_string_loan_type(module, function, *source).is_some()
                && value_type(function, *index).is_some_and(|ty| is_koven_int(module, ty))
                && single_value_result(&results).is_some_and(|ty| {
                    matches!(
                        module.type_kind(ty),
                        Some(SsaTypeKind::Integer {
                            bits: 8,
                            signed: false
                        })
                    )
                })
        }
        Operation::File(call) => file_call_contract(module, function, *call, &results),
        Operation::Net(call) => net::net_call_contract(module, function, *call, &results),
        Operation::Utf8ErrorOffset { source } => {
            integer::shared_byte_array(module, function, *source)
                && single_value_result(&results).is_some_and(|ty| is_koven_int(module, ty))
        }
        Operation::StringCopyBytes { source } => {
            integer::shared_byte_array(module, function, *source)
                && single_value_result(&results).is_some_and(|ty| is_string_owner(module, ty))
        }
        Operation::StringCopySlice { source, start, end } => {
            shared_string_loan_type(module, function, *source)
                .is_some_and(|ty| single_value_result(&results) == Some(ty))
                && [start, end].iter().all(|index| {
                    value_type(function, **index).is_some_and(|ty| is_koven_int(module, ty))
                })
        }
        Operation::StringEqual { left, right } => {
            string_binary_contract(module, function, *left, *right, &results, true)
        }
        Operation::StringCompare {
            operator,
            left,
            right,
        } => string_order_contract(module, function, *operator, *left, *right, &results),
        Operation::PrintString { value } => {
            results.is_empty() && shared_string_loan_type(module, function, *value).is_some()
        }
        Operation::Binary {
            operator,
            left,
            right,
        } => binary_contract(module, function, *operator, *left, *right, &results),
        Operation::FloatArithmetic {
            operator,
            left,
            right,
        } => float_contract(module, function, *operator, *left, *right, &results),
        Operation::CheckedArithmetic { left, right, .. } => {
            checked_arithmetic_contract(module, function, *left, *right, &results)
        }
        Operation::IntegerRangeConstruct { first, bound, .. } => {
            integer::range_construct(module, function, *first, *bound, &results)
        }
        Operation::IntegerRangeContains { value, range } => {
            integer::range_contains(module, function, *value, *range, &results)
        }
        Operation::IntegerRangeEqual { left, right } => {
            integer::range_equal(module, function, *left, *right, &results)
        }
        Operation::CheckedIntegerConvert { operand } => {
            integer::checked_conversion_contract(module, function, *operand, &results)
        }
        Operation::IntegerBitwise { left, right, .. } => {
            let left = value_type(function, *left);
            left == value_type(function, *right)
                && is_bitwise_integer(module, left)
                && single_value_result(&results) == left
        }
        Operation::IntegerNot { operand } => {
            let operand = value_type(function, *operand);
            is_bitwise_integer(module, operand) && single_value_result(&results) == operand
        }
        Operation::Compare {
            operator,
            left,
            right,
        } => comparison_contract(module, function, *operator, *left, *right, &results),
        Operation::BooleanNot { operand } => {
            value_type(function, *operand).is_some_and(|ty| is_boolean(module, ty))
                && single_value_result(&results).is_some_and(|ty| is_boolean(module, ty))
        }
        Operation::DirectCall {
            callee,
            receiver: None,
            arguments,
        } if arguments.iter().take(2).any(|arg| {
            super::verify::scoped_owning_callable::is_carrier(module, function, *arg)
        }) =>
        {
            results.is_empty()
                && super::verify::scoped_owning_callable::direct_worker_arguments(
                    module, function, *callee, arguments,
                )
        }
        Operation::DirectCall { .. } => {
            direct_call_contract(module, function, instruction, &results)
        }
        Operation::FunctionAddress { target } => {
            function_address_contract(module, *target, &results)
        }
        Operation::BorrowCall {
            callee,
            arguments,
            source,
        } => super::verify_borrow_result::call_contract(
            module, function, *callee, arguments, *source, &results,
        ),
        Operation::RangeConstruct { .. }
        | Operation::RangeCall { .. }
        | Operation::RangeLength { .. }
        | Operation::RangeElementPlace { .. }
        | Operation::RangeEnd { .. } => {
            range::contract(module, function, &instruction.operation, &results)
        }
        Operation::ClosureConstruct {
            closure,
            thunk,
            captures,
        } => closure_construct_contract(module, function, *closure, *thunk, captures, &results),
        Operation::PackScopedOwningCallable { payload } => {
            super::verify::scoped_owning_callable::verify_pack(module, function, *payload, &results)
        }
        Operation::WrapScopedOwningCallable { body } => {
            super::verify::scoped_owning_callable::verify_wrap(module, function, *body, &results)
        }
        Operation::CallableInvoke {
            callable,
            arguments,
        } => {
            let scoped = super::verify::scoped_owning_callable::is_carrier(
                module,
                function,
                EntityId::Value(*callable),
            );
            if scoped {
                arguments.is_empty() && results.is_empty()
            } else {
                callable_invoke_contract(module, function, *callable, arguments, &results)
            }
        }
        Operation::CallableViewOf { source } => {
            callable::view_of_contract(module, function, *source, &results)
        }
        Operation::CallableInvokeView { view, arguments } => {
            callable::invoke_view_contract(module, function, *view, arguments, &results)
        }
        Operation::AggregateConstruct { aggregate, fields } => {
            aggregate_construct_contract(module, function, *aggregate, fields, &results)
        }
        Operation::AggregateProject { aggregate, field } => {
            aggregate_project_contract(module, function, *aggregate, *field, &results)
        }
        Operation::AggregateExplode { aggregate } => {
            aggregate_explode_contract(module, function, *aggregate, &results)
        }
        Operation::AggregateCopyExplode { aggregate } => {
            aggregate_copy_explode_contract(module, function, *aggregate, &results)
        }
        Operation::TaggedConstruct {
            tagged,
            variant,
            payload,
        } => tagged_construct_contract(module, function, *tagged, *variant, *payload, &results),
        Operation::TaggedPayloadPlace { owner, variant } => {
            tagged_payload_place_contract(module, function, *owner, *variant, &results)
        }
        Operation::TaggedTake { owner, variant } => value_type(function, *owner)
            .filter(|ty| module.type_ownership(*ty) == Some(Ownership::MoveOnly))
            .and_then(|ty| module.tagged_variants(ty)?.get(*variant))
            .is_some_and(|payload| results == [EntityType::Value(*payload)]),
        Operation::TaggedDiscriminant { owner } => {
            value_type(function, *owner).is_some_and(|ty| {
                matches!(module.type_kind(ty), Some(SsaTypeKind::TaggedUnion { .. }))
            }) && single_value_result(&results).is_some_and(|ty| {
                matches!(
                    module.type_kind(ty),
                    Some(SsaTypeKind::Integer {
                        bits: 32,
                        signed: true
                    })
                )
            })
        }
        Operation::SharedTaggedPayloadLoan { base, variant } => {
            match entity_type(function, EntityId::Loan(*base)) {
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target,
                } => module
                    .tagged_variants(target)
                    .and_then(|variants| variants.get(*variant))
                    .is_some_and(|payload| {
                        results
                            == [EntityType::Loan {
                                kind: LoanKind::Shared,
                                target: *payload,
                            }]
                    }),
                _ => false,
            }
        }
        Operation::BorrowedTaggedDiscriminant { source } => {
            matches!(
                entity_type(function, EntityId::Loan(*source)),
                EntityType::Loan { kind: LoanKind::Shared, target }
                    if matches!(module.type_kind(target), Some(SsaTypeKind::TaggedUnion { .. }))
            ) && single_value_result(&results).is_some_and(|ty| is_koven_int(module, ty))
        }
        Operation::HeapAllocate { owner, payload } => {
            heap_allocate_contract(module, function, *owner, *payload, &results)
        }
        Operation::HeapPayloadPlace { owner } => {
            heap_payload_place_contract(module, function, *owner, &results)
        }
        Operation::BoxUnbox { owner } => box_unbox_contract(module, function, *owner, &results),
        Operation::ThreadSpawn { closure } => {
            thread::thread_spawn_contract(module, function, *closure, &results)
        }
        Operation::ThreadJoin { thread } => {
            thread::thread_join_contract(module, function, *thread, &results)
        }
        Operation::ChannelOpen { channel } => {
            channel::channel_open_contract(module, *channel, &results)
        }
        Operation::ChannelSend { sender, value } => {
            channel::channel_send_contract(module, function, *sender, *value, &results)
        }
        Operation::SenderClone { sender } => {
            channel::sender_clone_contract(module, function, *sender, &results)
        }
        Operation::ChannelReceive { receiver } => {
            channel::channel_receive_contract(module, function, *receiver, &results)
        }
        Operation::HeapFieldRead { receiver, field } => {
            heap_field_type(module, function, *receiver, *field).is_some_and(|field| {
                module.type_ownership(field) == Some(Ownership::Copyable)
                    && results == [EntityType::Value(field)]
            })
        }
        Operation::HeapFieldReplace {
            receiver,
            field,
            value,
        } => {
            results.is_empty()
                && matches!(
                    function
                        .entity(EntityId::Loan(*receiver))
                        .map(|entity| entity.ty),
                    Some(EntityType::Loan {
                        kind: LoanKind::Exclusive,
                        ..
                    })
                )
                && heap_field_type(module, function, *receiver, *field).is_some_and(|field| {
                    matches!(
                        module.type_ownership(field),
                        Some(Ownership::Copyable | Ownership::MoveOnly)
                    ) && value_type(function, *value) == Some(field)
                })
        }
        Operation::HeapFieldExchange {
            owner,
            field,
            loan,
            replacement,
        } => value_type(function, *owner)
            .and_then(|owner| module.heap_payload(owner))
            .filter(|payload| module.presence_payload_type(*payload).is_none())
            .and_then(|payload| module.aggregate_fields(payload))
            .and_then(|fields| fields.get(*field).copied())
            .is_some_and(|field| {
                field_exchange_contract(module, function, field, *loan, *replacement, &results)
            }),
        Operation::HeapReceiverFieldExchange { loan, replacement }
        | Operation::InoutExchange { loan, replacement } => field_exchange_contract(
            module,
            function,
            entity_type(function, EntityId::Loan(*loan)).semantic_type(),
            *loan,
            *replacement,
            &results,
        ),
        Operation::InlineFieldReplace {
            receiver,
            field,
            value,
        } => {
            results.is_empty()
                && matches!(
                    function
                        .entity(EntityId::Loan(*receiver))
                        .map(|entity| entity.ty),
                    Some(EntityType::Loan {
                        kind: LoanKind::Exclusive,
                        ..
                    })
                )
                && inline_field_type(module, function, *receiver, *field).is_some_and(|field| {
                    matches!(
                        module.type_ownership(field),
                        Some(Ownership::Copyable | Ownership::MoveOnly)
                    ) && value_type(function, *value) == Some(field)
                })
        }
        Operation::SharedAllocate { owner, payload } => {
            shared_allocate_contract(module, function, *owner, *payload, &results)
        }
        Operation::SharedRetain { owner } => {
            shared_owner_type(function, *owner).is_some_and(|ty| {
                module.shared_payload(ty).is_some() && single_value_result(&results) == Some(ty)
            })
        }
        Operation::SharedPayloadPlace { owner } => {
            shared_payload_place_contract(module, function, *owner, &results)
        }
        Operation::SharedHeapPayloadLoan { source } => matches!(
            entity_type(function, EntityId::Loan(*source)),
            EntityType::Loan { kind: LoanKind::Shared, target }
                if module.box_payload(target).is_some_and(|payload| {
                    results == [EntityType::Loan { kind: LoanKind::Shared, target: payload }]
                })
        ),
        Operation::SharedPayloadLoan { source } => {
            matches!(
                entity_type(function, EntityId::Loan(*source)),
                EntityType::Loan { kind: LoanKind::Shared, target }
                    if module.shared_payload(target).is_some_and(|payload| {
                        results == [EntityType::Loan { kind: LoanKind::Shared, target: payload }]
                    })
            )
        }
        Operation::NullableWrap { nullable, owner } => {
            module.nullable_inner(*nullable) == value_type(function, *owner)
                && single_value_result(&results) == Some(*nullable)
        }
        Operation::NullableNull { nullable } => {
            (module.nullable_inner(*nullable).is_some() || module.is_null_only(*nullable))
                && single_value_result(&results) == Some(*nullable)
        }
        Operation::NullableIsNull { owner } => {
            value_type(function, *owner)
                .is_some_and(|ty| module.nullable_inner(ty).is_some() || module.is_null_only(ty))
                && single_value_result(&results).is_some_and(|ty| is_boolean(module, ty))
        }
        Operation::NullableLoanIsNull { source } => {
            storage::nullable_loan_presence_contract(module, function, *source, &results)
        }
        Operation::NullableTake { owner, proof } => {
            nullable_take_contract(module, function, *owner, *proof, &results)
        }
        Operation::ContainerConstruct {
            container,
            elements,
        } => container_construct_contract(module, function, *container, elements, &results),
        Operation::ContainerGenerate {
            container,
            length,
            initializer,
        } => container_generate_contract(
            module,
            function,
            *container,
            *length,
            *initializer,
            &results,
        ),
        Operation::ContainerGenerateBorrowed {
            container,
            length,
            initializer,
        } => integer::borrowed_generate_contract(
            module,
            function,
            *container,
            *length,
            *initializer,
            &results,
        ),
        Operation::ContainerLength { owner } => {
            container_length_contract(module, function, *owner, &results)
        }
        Operation::ContainerElementPlace { owner, index } => {
            container_element_place_contract(module, function, *owner, *index, &results)
        }
        Operation::ProjectedSwap { root, loans } => {
            storage::element_swap_contract(function, *root, *loans, &results)
        }
        Operation::ContainerAppend { owner, element } => {
            container_append_contract(module, function, *owner, *element, &results)
        }
        Operation::ContainerAppendInout { loan, element } => {
            results.is_empty()
                && matches!(
                    entity_type(function, EntityId::Loan(*loan)),
                    EntityType::Loan { kind: LoanKind::Exclusive, target }
                        if module.sequential_container(target).is_some_and(|(kind, ty)|
                            kind == super::model::SequentialContainerKind::MutableList
                                && value_type(function, *element) == Some(ty))
                )
        }
        Operation::ContainerClear { owner } => {
            container_clear_contract(module, function, *owner, &results)
        }
        Operation::ContainerRemoveAt { owner, index } => {
            container_remove_at_contract(module, function, *owner, *index, &results)
        }
        Operation::ContainerRemoveFirst { owner } | Operation::ContainerRemoveLast { owner } => {
            container_remove_endpoint_contract(module, function, *owner, &results)
        }
        Operation::ContainerInsertAt {
            owner,
            index,
            element,
        } => container_insert_at_contract(module, function, *owner, *index, *element, &results),
        Operation::ContainerReplace {
            owner,
            index,
            value,
        } => container_replace_contract(module, function, *owner, *index, *value, &results),
        Operation::MapIterationFirst { .. }
        | Operation::MapIterationHasNext { .. }
        | Operation::MapIterationNext { .. }
        | Operation::MapIterationKeyLoan { .. }
        | Operation::MapIterationValueLoan { .. }
        | Operation::MapConstruct { .. }
        | Operation::MapConsume { .. }
        | Operation::MapSize { .. }
        | Operation::MapContains { .. }
        | Operation::MapGet { .. }
        | Operation::MapRequireValue { .. }
        | Operation::MapWithValue { .. }
        | Operation::MapResultUnwrap { .. }
        | Operation::MapPut { .. }
        | Operation::MapRemove { .. } => {
            map::verify_map_operation(module, function, &instruction.operation, &results)
        }
        Operation::FieldPlace { base, field } => {
            field_place_contract(module, function, *base, *field, &results)
        }
        Operation::SharedFieldLoan { base, field } => {
            let Some(EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            }) = function
                .entity(EntityId::Loan(*base))
                .map(|entity| entity.ty)
            else {
                return;
            };
            module.presence_payload_type(target).is_none()
                && module
                    .aggregate_fields(target)
                    .and_then(|fields| fields.get(*field))
                    .is_some_and(|field_ty| {
                        results
                            == [EntityType::Loan {
                                kind: LoanKind::Shared,
                                target: *field_ty,
                            }]
                    })
        }
        Operation::SharedHeapFieldLoan { base, field } => {
            matches!(
                function
                    .entity(EntityId::Loan(*base))
                    .map(|entity| entity.ty),
                Some(EntityType::Loan {
                    kind: LoanKind::Shared | LoanKind::Exclusive,
                    ..
                })
            ) && heap_field_type(module, function, *base, *field).is_some_and(|field_ty| {
                results
                    == [EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: field_ty,
                    }]
            })
        }
        Operation::ExclusiveHeapFieldLoan { base, field } => {
            matches!(
                entity_type(function, EntityId::Loan(*base)),
                EntityType::Loan {
                    kind: LoanKind::Exclusive,
                    ..
                }
            ) && heap_field_type(module, function, *base, *field).is_some_and(|target| {
                results
                    == [EntityType::Loan {
                        kind: LoanKind::Exclusive,
                        target,
                    }]
            })
        }
        Operation::ExclusiveRootReborrow { source } => {
            storage::exclusive_reborrow_contract(function, *source, &results)
        }
        Operation::SharedReborrow { source } => {
            match (
                function
                    .entity(EntityId::Loan(*source))
                    .map(|entity| entity.ty),
                results.as_slice(),
            ) {
                (
                    Some(EntityType::Loan {
                        kind: source_kind,
                        target: actual,
                    }),
                    [
                        EntityType::Loan {
                            kind: LoanKind::Shared,
                            target: expected,
                        },
                    ],
                ) => {
                    lang_codegen_kernel::loan_mutation_contract::shared_reborrow_target_allowed(
                        actual == *expected,
                        matches!(module.type_kind(actual), Some(SsaTypeKind::StringOwner)),
                        matches!(
                            module.type_kind(*expected),
                            Some(SsaTypeKind::InlineNullable { inner, niche: true }) if *inner == actual
                        ),
                    ) || shared_nullable_heap_widening(module, source_kind, actual, *expected)
                }
                _ => false,
            }
        }
        Operation::SharedReferenceFollow { source } => {
            matches!(
                function.entity(EntityId::Loan(*source)).map(|entity| entity.ty),
                Some(EntityType::Loan { kind: LoanKind::Shared, target: reference })
                    if matches!(module.type_kind(reference),
                        Some(SsaTypeKind::SharedReference { target })
                            if results == [EntityType::Loan {
                                kind: LoanKind::Shared,
                                target: *target,
                            }])
            )
        }
        Operation::Copy { source } => {
            single_value_result(&results) == value_type(function, *source)
        }
        Operation::Consume { owner } | Operation::Drop { owner } => {
            lang_codegen_kernel::loan_mutation_contract::consume_or_drop_contract_holds(
                results.is_empty(),
                matches!(
                    value_type(function, *owner).and_then(|ty| module.type_kind(ty)),
                    Some(SsaTypeKind::RangeView { .. })
                ),
            )
        }
        Operation::BorrowEnd { .. } => results.is_empty(),
        Operation::RootPlace { owner } => {
            results
                == [EntityType::Place(
                    value_type(function, *owner).expect("valid value"),
                )]
        }
        Operation::RootPlaceTake { owner, place } => {
            root_place_owner(function, *place) == Some(*owner)
                && module.type_ownership(value_type(function, *owner).expect("valid value"))
                    == Some(Ownership::MoveOnly)
                && single_value_result(&results) == value_type(function, *owner)
        }
        Operation::RootReplace {
            owner,
            loan,
            replacement,
        } => {
            root_exchange_contract(module, function, &[*owner], &[*loan], &results)
                && value_type(function, *owner) == value_type(function, *replacement)
        }
        Operation::RootSwap { owners, loans } => {
            root_exchange_contract(module, function, owners, loans, &results)
        }
        Operation::BorrowBegin { place, kind } => {
            let target = entity_type(function, EntityId::Place(*place)).semantic_type();
            results
                == [EntityType::Loan {
                    kind: *kind,
                    target,
                }]
        }
        Operation::Read { source } => {
            let source = match source {
                PlaceAccess::Place(place) => entity_type(function, EntityId::Place(*place)),
                PlaceAccess::Loan(loan) => entity_type(function, EntityId::Loan(*loan)),
            };
            single_value_result(&results) == Some(source.semantic_type())
        }
        Operation::Mutate { place, value } => {
            results.is_empty()
                && entity_type(function, EntityId::Place(*place)).semantic_type()
                    == value_type(function, *value).expect("valid value")
        }
        Operation::LoanMutate { loan, value } => {
            match entity_type(function, EntityId::Loan(*loan)) {
                EntityType::Loan { kind, target } => {
                    let ownership = match module.type_ownership(target) {
                        Some(super::model::Ownership::Copyable) => {
                            lang_codegen_kernel::loan_mutation_contract::LoanWriteOwnership::Copyable
                        }
                        Some(super::model::Ownership::MoveOnly) => {
                            lang_codegen_kernel::loan_mutation_contract::LoanWriteOwnership::MoveOnly
                        }
                        None => lang_codegen_kernel::loan_mutation_contract::LoanWriteOwnership::Other,
                    };
                    lang_codegen_kernel::loan_mutation_contract::loan_mutate_contract_holds(
                        results.is_empty(),
                        kind == LoanKind::Exclusive,
                        value_type(function, *value) == Some(target),
                        is_first_class(module, target),
                        ownership,
                    )
                }
                _ => false,
            }
        }
        Operation::LoanReplace { loan, value } => {
            match entity_type(function, EntityId::Loan(*loan)) {
                EntityType::Loan { kind, target } => {
                    let ownership = match module.type_ownership(target) {
                        Some(super::model::Ownership::Copyable) => {
                            lang_codegen_kernel::loan_mutation_contract::LoanWriteOwnership::Copyable
                        }
                        Some(super::model::Ownership::MoveOnly) => {
                            lang_codegen_kernel::loan_mutation_contract::LoanWriteOwnership::MoveOnly
                        }
                        None => lang_codegen_kernel::loan_mutation_contract::LoanWriteOwnership::Other,
                    };
                    lang_codegen_kernel::loan_mutation_contract::loan_replace_contract_holds(
                        results.is_empty(),
                        kind == LoanKind::Exclusive,
                        value_type(function, *value) == Some(target),
                        is_first_class(module, target),
                        ownership,
                    )
                }
                _ => false,
            }
        }
    };
    if !valid || !callable::call_termination_contract(module, function, instruction) {
        errors.push(VerifyError {
            kind: VerifyErrorKind::OperationContract {
                reason: "operand and result types do not match the operation contract",
            },
            location: VerifyLocation::Instruction(instruction.id),
            origin: Some(instruction.origin.clone()),
        });
    }
}

fn shared_string_loan_type(
    module: &Module,
    function: &Function,
    loan: super::model::LoanId,
) -> Option<SsaTypeId> {
    let EntityType::Loan {
        kind: LoanKind::Shared,
        target,
    } = entity_type(function, EntityId::Loan(loan))
    else {
        return None;
    };
    is_string_owner(module, target).then_some(target)
}

pub(in crate::ssa) fn integer_fits(value: i128, bits: u16, signed: bool) -> bool {
    lang_codegen_kernel::integer_fits_bound::integer_fits_width(value, bits, signed)
}

pub(super) fn is_first_class(module: &Module, ty: SsaTypeId) -> bool {
    matches!(
        module.type_kind(ty),
        Some(
            SsaTypeKind::Boolean
                | SsaTypeKind::Char
                | SsaTypeKind::Float32
                | SsaTypeKind::Float64
                | SsaTypeKind::Integer { .. }
                | SsaTypeKind::Aggregate { .. }
                | SsaTypeKind::TaggedUnion { .. }
                | SsaTypeKind::HeapOwner { .. }
                | SsaTypeKind::SharedOwner { .. }
                | SsaTypeKind::StringOwner
                | SsaTypeKind::NullableHandle { .. }
                | SsaTypeKind::InlineNullable { .. }
                | SsaTypeKind::RangeView { .. }
                | SsaTypeKind::SequentialContainer { .. }
                | SsaTypeKind::MapContainer { .. }
                | SsaTypeKind::ZeroSized { .. }
                | SsaTypeKind::SharedReference { .. }
                | SsaTypeKind::FunctionPointer { .. }
                | SsaTypeKind::ConcreteClosure { .. }
                // SPEC-0918: an owned `{handle, packet}` thread handle.
                | SsaTypeKind::Thread { .. }
                // SPEC-0919: an owned pointer to shared channel state.
                | SsaTypeKind::ChannelEndpoint { .. }
                // SPEC-0927: an owned host socket descriptor.
                | SsaTypeKind::NetHandle
                // Admitted only as a shared loan target; entity rules reject view values.
                | SsaTypeKind::CallableView { .. }
        )
    )
}

/// SPEC-0926：路径为 shared String loan、写入字节为 shared `Array<UByte>` loan；
/// 句柄为有符号 64 位、上限与索引为 Koven Int；结果按形态为 UByte、Long 句柄或 Int。
fn file_call_contract(
    module: &Module,
    function: &Function,
    call: FileCall<LoanId, ValueId>,
    results: &[EntityType],
) -> bool {
    let is_long = |ty: SsaTypeId| {
        matches!(
            module.type_kind(ty),
            Some(SsaTypeKind::Integer {
                bits: 64,
                signed: true
            })
        )
    };
    let value_is = |value: ValueId, long: bool| {
        value_type(function, value).is_some_and(|ty| {
            if long {
                is_long(ty)
            } else {
                is_koven_int(module, ty)
            }
        })
    };
    let operands = match call {
        FileCall::Load { limit, .. }
        | FileCall::ReadLine { limit }
        | FileCall::DirectoryLoad { limit, .. } => value_is(limit, false),
        FileCall::ProcessExit { status } => value_is(status, false),
        FileCall::TimeMonotonicNanos { unused } | FileCall::TimeWallNanos { unused } => {
            value_is(unused, false)
        }
        FileCall::TimeSleepNanos { nanos } => value_is(nanos, true),
        FileCall::LoadedSize { handle } | FileCall::Release { handle } => value_is(handle, true),
        FileCall::LoadedByte { handle, index } => value_is(handle, true) && value_is(index, false),
        FileCall::Write { bytes, .. } => integer::shared_byte_array(module, function, bytes),
    };
    let path = call
        .path()
        .is_none_or(|path| shared_string_loan_type(module, function, path).is_some());
    let result = single_value_result(results).is_some_and(|ty| {
        if call.returns_byte() {
            matches!(
                module.type_kind(ty),
                Some(SsaTypeKind::Integer {
                    bits: 8,
                    signed: false
                })
            )
        } else if call.returns_handle() {
            is_long(ty)
        } else {
            is_koven_int(module, ty)
        }
    });
    operands && path && result
}

pub(in crate::ssa) fn is_koven_int(module: &Module, ty: SsaTypeId) -> bool {
    matches!(
        module.type_kind(ty),
        Some(SsaTypeKind::Integer { bits, signed })
            if lang_codegen_kernel::integer_fits_bound::is_koven_int_width(*bits, *signed)
    )
}

fn is_scalar(module: &Module, ty: SsaTypeId) -> bool {
    matches!(
        module.type_kind(ty),
        Some(SsaTypeKind::Boolean | SsaTypeKind::Char | SsaTypeKind::Integer { .. })
    )
}

pub(in crate::ssa) fn is_bitwise_integer(module: &Module, ty: Option<SsaTypeId>) -> bool {
    ty.is_some_and(|ty| {
        matches!(
            module.type_kind(ty),
            Some(SsaTypeKind::Integer { bits, .. })
                if lang_codegen_kernel::integer_fits_bound::is_bitwise_integer_width(*bits)
        )
    })
}

fn is_integer(module: &Module, ty: Option<SsaTypeId>) -> bool {
    ty.is_some_and(|ty| matches!(module.type_kind(ty), Some(SsaTypeKind::Integer { .. })))
}

fn is_equality_type(module: &Module, ty: Option<SsaTypeId>) -> bool {
    ty.is_some_and(|ty| {
        is_scalar(module, ty)
            || module
                .map_result_value(ty)
                .is_some_and(|value| is_scalar(module, value))
    })
}

pub(in crate::ssa) fn is_boolean(module: &Module, ty: SsaTypeId) -> bool {
    matches!(module.type_kind(ty), Some(SsaTypeKind::Boolean))
}

fn is_string_owner(module: &Module, ty: SsaTypeId) -> bool {
    matches!(module.type_kind(ty), Some(SsaTypeKind::StringOwner))
}

pub(in crate::ssa) fn single_value_result(types: &[EntityType]) -> Option<SsaTypeId> {
    match types {
        [EntityType::Value(ty)] => Some(*ty),
        _ => None,
    }
}

pub(in crate::ssa) fn value_type(function: &Function, value: ValueId) -> Option<SsaTypeId> {
    match entity_type(function, EntityId::Value(value)) {
        EntityType::Value(ty) => Some(ty),
        EntityType::Place(_) | EntityType::Loan { .. } => None,
    }
}

fn shared_owner_type(function: &Function, owner: EntityId) -> Option<SsaTypeId> {
    match entity_type(function, owner) {
        EntityType::Value(ty) | EntityType::Loan { target: ty, .. } => Some(ty),
        EntityType::Place(_) => None,
    }
}

fn place_type(function: &Function, place: super::model::PlaceId) -> Option<SsaTypeId> {
    match entity_type(function, EntityId::Place(place)) {
        EntityType::Place(ty) => Some(ty),
        EntityType::Value(_) | EntityType::Loan { .. } => None,
    }
}

pub(in crate::ssa) fn entity_type(function: &Function, entity: EntityId) -> EntityType {
    function
        .entity(entity)
        .expect("structure phase proved entity existence")
        .ty
}
