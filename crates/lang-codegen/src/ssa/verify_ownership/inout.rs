//! Call-time exclusive loan checks and MoveOnly snapshot writeback.
use super::*;
use crate::ssa::model::{Instruction, Ownership};

/// 借用覆盖一处长期存储：`inout` 形参，或 ADR-0036 的根槽。两者都在原地改写，没有要写回的 SSA 快照。
pub(super) fn is_parameter_loan(
    function: &Function,
    reborrows: &ReborrowDependencies,
    loan: LoanId,
) -> bool {
    let Some(entry) = function.blocks.first() else {
        return false;
    };
    reborrows.flows.origins.get(&loan).is_some_and(|origins| {
        !origins.is_empty()
            && origins.iter().all(|origin| {
                entry.parameters[usize::from(function.receiver.is_some())..]
                    .contains(&EntityId::Loan(*origin))
                    || capture_slot::is_slot_origin(function, *origin)
            })
    })
}

pub(super) fn check_instruction(
    state: &BlockState,
    instruction: &Instruction,
    errors: &mut Vec<VerifyError>,
) {
    for entity in instruction.operation.entities() {
        let EntityId::Value(owner) = entity else {
            continue;
        };
        let pending = state.inout_writebacks.get(&owner).copied();
        let matches_take = pending.is_some_and(|place| {
            matches!(instruction.operation, Operation::RootPlaceTake {
                owner: source, place: actual,
            } if source == owner && actual == place)
        });
        if lang_codegen_kernel::inout_alias_disjointness::is_value_blocked_by_writeback(
            pending.is_some(),
            matches_take,
        ) {
            errors.push(error(
                VerifyErrorKind::ValueUnavailable { value: owner },
                VerifyLocation::Instruction(instruction.id),
                &instruction.origin,
            ));
        }
    }
}

pub(super) fn record_call(
    module: &Module,
    function: &Function,
    instruction: &Instruction,
    reborrows: &ReborrowDependencies,
    aliases: &AliasRoots,
    state: &mut BlockState,
    errors: &mut Vec<VerifyError>,
) {
    let (receiver, arguments) = match &instruction.operation {
        Operation::DirectCall {
            receiver,
            arguments,
            ..
        } => (*receiver, arguments),
        Operation::ContainerGenerate { arguments, .. } => {
            // The worker lends exactly its entry arguments in order. Resolve
            // block parameters first so equally typed captures cannot be swapped.
            let inputs = &function.blocks[0].parameters;
            if !arguments.is_empty()
                && (inputs.len() != arguments.len()
                    || !arguments.iter().zip(inputs).all(|(arg, original)| {
                        let (EntityId::Loan(arg), EntityId::Loan(original)) = (arg, original)
                        else {
                            return false;
                        };
                        reborrows
                            .flows
                            .origins
                            .get(arg)
                            .is_some_and(|roots| roots.len() == 1 && roots.contains(original))
                    }))
            {
                reject(
                    instruction,
                    errors,
                    "initializer loans must match the ordered worker inputs",
                );
            }
            (None, arguments)
        }
        Operation::BorrowCall { arguments, .. }
        | Operation::RangeCall { arguments, .. }
        | Operation::CallableInvoke { arguments, .. }
        | Operation::CallableInvokeView { arguments, .. } => (None, arguments),
        _ => return,
    };
    for (index, argument) in arguments.iter().enumerate() {
        let EntityId::Loan(loan) = argument else {
            continue;
        };
        let Some(EntityType::Loan {
            kind: LoanKind::Exclusive,
            target,
        }) = function.entity(*argument).map(|data| data.ty)
        else {
            continue;
        };
        let other_loans = arguments[..index]
            .iter()
            .chain(&arguments[index + 1..])
            .copied()
            .chain(receiver)
            .filter(|entity| matches!(entity, EntityId::Loan(_)));
        if other_loans.into_iter().any(|other| {
            let same = *argument == other;
            let overlap = !same && aliases.overlap(*argument, other);
            let fields_disjoint = overlap && aliases.direct_fields.disjoint(*argument, other);
            !lang_codegen_kernel::inout_alias_disjointness::is_exclusive_loan_disjoint(
                same,
                overlap,
                fields_disjoint,
            )
        }) {
            reject(
                instruction,
                errors,
                "Inout arguments must be disjoint from other loans",
            );
            continue;
        }
        #[cfg(test)]
        if vpl::selected_direct(function, *loan, instruction, index) {
            // Exact validated private inline storage is not a local SSA snapshot;
            // this does not classify it as a generic heap/parameter loan.
            continue;
        }
        let is_move_only = module.type_ownership(target) == Some(Ownership::MoveOnly);
        let is_param = is_move_only && is_parameter_loan(function, reborrows, *loan);
        let uses_heap =
            is_move_only && !is_param && loan_uses_heap_storage(function, reborrows, *loan);
        if !lang_codegen_kernel::inout_alias_disjointness::requires_local_root_writeback(
            is_move_only,
            is_param,
            uses_heap,
        ) {
            continue;
        }
        let Some((owner, place)) = local_root(function, reborrows, *loan) else {
            reject(
                instruction,
                errors,
                "MoveOnly Inout requires a parameter loan or a direct root place",
            );
            continue;
        };
        let value_ok = state.values.contains(&owner);
        let place_ok = state.places.contains(&place);
        let already_pending =
            value_ok && place_ok && state.inout_writebacks.insert(owner, place).is_some();
        if !lang_codegen_kernel::inout_alias_disjointness::can_activate_inout_writeback(
            value_ok,
            place_ok,
            already_pending,
        ) {
            reject(
                instruction,
                errors,
                "MoveOnly Inout requires an available root and one writeback",
            );
            continue;
        }
        // Another place built from the old value still contains the stale snapshot.
        state.places.retain(|&other| {
            other == place || !aliases.overlap(EntityId::Value(owner), EntityId::Place(other))
        });
    }
}

/// Heap-backed places do not expose the local SSA value snapshot that RootPlace stores.
fn loan_uses_heap_storage(
    function: &Function,
    reborrows: &ReborrowDependencies,
    loan: LoanId,
) -> bool {
    if element_swap::is_exclusive_field_loan(function, reborrows, loan) {
        return true;
    }
    reborrows.flows.origins.get(&loan).is_some_and(|origins| {
        !origins.is_empty()
            && origins.iter().all(|&origin| {
                let Some(mut place) = borrowed_place(function, origin) else {
                    return false;
                };
                while let Some(Operation::FieldPlace { base, .. }) =
                    defining_operation(function, EntityId::Place(place))
                {
                    place = *base;
                }
                matches!(
                    defining_operation(function, EntityId::Place(place)),
                    Some(
                        Operation::HeapPayloadPlace { .. }
                            | Operation::ContainerElementPlace { .. }
                    )
                )
            })
    })
}

fn borrowed_place(function: &Function, loan: LoanId) -> Option<PlaceId> {
    match defining_operation(function, EntityId::Loan(loan))? {
        Operation::BorrowBegin {
            place,
            kind: LoanKind::Exclusive,
        } => Some(*place),
        _ => None,
    }
}

fn local_root(
    function: &Function,
    reborrows: &ReborrowDependencies,
    loan: LoanId,
) -> Option<(ValueId, PlaceId)> {
    let origins = reborrows.flows.origins.get(&loan)?;
    let mut origins = origins.iter();
    let origin = *origins.next()?;
    if origins.next().is_some() {
        return None;
    }
    let place = borrowed_place(function, origin)?;
    match defining_operation(function, EntityId::Place(place))? {
        Operation::RootPlace { owner } => Some((*owner, place)),
        _ => None,
    }
}

fn defining_operation(function: &Function, entity: EntityId) -> Option<&Operation> {
    let Definition::InstructionResult { instruction, .. } = function.entity(entity)?.definition
    else {
        return None;
    };
    Some(&function.instruction(instruction)?.operation)
}

fn reject(instruction: &Instruction, errors: &mut Vec<VerifyError>, reason: &'static str) {
    errors.push(error(
        VerifyErrorKind::OperationContract { reason },
        VerifyLocation::Instruction(instruction.id),
        &instruction.origin,
    ));
}
