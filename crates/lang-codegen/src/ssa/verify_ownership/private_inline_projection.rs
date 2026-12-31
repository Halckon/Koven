//! VPL-01 private physical contract. The source-to-slot emitter is deliberately absent.
//! Positive synthetic receipts test an independent physical gate only; they do not establish
//! an ordinary Unit admission or a frontend-issued source-to-SSA proof.
use super::*;
use crate::ssa::model::{
    Instruction, InstructionId, Ownership, SequentialContainerKind, SsaTypeKind,
    definition::{
        PrivateInlineConsumer, PrivateInlineParent, PrivateInlineProjection, PrivateInlineReceipt,
    },
};

const CONTRACT: &str = "private inline field projection must match its frozen exact receipt";

fn int(module: &Module, ty: SsaTypeId) -> bool {
    matches!(
        module.type_kind(ty),
        Some(SsaTypeKind::Integer {
            bits: 32,
            signed: true
        })
    )
}

fn list(module: &Module, ty: SsaTypeId) -> Option<SsaTypeId> {
    match module.type_kind(ty)? {
        SsaTypeKind::SequentialContainer {
            kind: SequentialContainerKind::MutableList,
            element,
        } => Some(*element),
        _ => None,
    }
}

pub(in crate::ssa) fn operation_contract(
    module: &Module,
    function: &Function,
    base: LoanId,
    field: usize,
    results: &[EntityType],
) -> bool {
    let Some(EntityType::Loan {
        kind: LoanKind::Exclusive,
        target: owner,
    }) = function
        .entity(EntityId::Loan(base))
        .map(|entity| entity.ty)
    else {
        return false;
    };
    let Some(fields) = module.aggregate_fields(owner) else {
        return false;
    };
    let Some(&target) = fields.get(field) else {
        return false;
    };
    if module.type_ownership(owner) != Some(Ownership::MoveOnly)
        || !list(module, target).is_some_and(|element| int(module, element))
        || results
            != [EntityType::Loan {
                kind: LoanKind::Exclusive,
                target,
            }]
    {
        return false;
    }
    // Exact first family: one non-null ordinary class sibling with a deinit;
    // other fields must be Copyable. This is not a generic aggregate loan.
    let mut resources = 0;
    for (index, &ty) in fields.iter().enumerate() {
        if index == field || module.type_ownership(ty) == Some(Ownership::Copyable) {
            continue;
        }
        if !matches!(
            module.type_kind(ty),
            Some(SsaTypeKind::HeapOwner {
                boxed: false,
                payload: Some(_),
                ..
            })
        ) || module.deinit(ty).is_none()
        {
            return false;
        }
        resources += 1;
    }
    resources == 1
}

fn defining(function: &Function, entity: EntityId) -> Option<&Instruction> {
    let Definition::InstructionResult {
        instruction,
        index: 0,
    } = function.entity(entity)?.definition
    else {
        return None;
    };
    function.instruction(instruction)
}

fn exact_parent(module: &Module, function: &Function, receipt: PrivateInlineReceipt) -> bool {
    let entity = EntityId::Loan(receipt.parent);
    if function.entity(entity).map(|data| data.ty)
        != Some(EntityType::Loan {
            kind: LoanKind::Exclusive,
            target: receipt.owner_type,
        })
    {
        return false;
    }
    match receipt.parent_origin {
        PrivateInlineParent::Parameter { entry_index } => {
            function.receiver.is_none()
                && function
                    .blocks
                    .first()
                    .and_then(|block| block.parameters.get(entry_index))
                    == Some(&entity)
                && matches!(function.entity(entity).map(|data| data.definition), Some(Definition::BlockParameter { block, index })
                    if Some(block) == function.entry_block() && index == entry_index)
        }
        PrivateInlineParent::Element {
            owner,
            place,
            index,
        } => {
            let Some(parent) = defining(function, entity) else {
                return false;
            };
            let Some(project) = defining(function, EntityId::Place(place)) else {
                return false;
            };
            if parent.operation
                != (Operation::BorrowBegin {
                    place,
                    kind: LoanKind::Exclusive,
                })
                || project.operation != (Operation::ContainerElementPlace { owner, index })
                || !function.entity(owner).is_some_and(|data| {
                    list(module, data.ty.semantic_type()) == Some(receipt.owner_type)
                })
                || !function
                    .entity(EntityId::Value(index))
                    .is_some_and(|data| int(module, data.ty.semantic_type()))
            {
                return false;
            }
            // Only direct named/incoming list storage; no field/borrow chain.
            match owner {
                EntityId::Loan(loan) => {
                    function.receiver.is_none()
                        && function
                            .blocks
                            .first()
                            .is_some_and(|entry| entry.parameters.contains(&EntityId::Loan(loan)))
                        && matches!(
                            function.entity(owner).map(|data| data.ty),
                            Some(EntityType::Loan {
                                kind: LoanKind::Exclusive,
                                ..
                            })
                        )
                }
                EntityId::Value(_) => defining(function, owner).is_some_and(|inst| {
                    matches!(inst.operation, Operation::ContainerConstruct { .. })
                }),
                _ => false,
            }
        }
    }
}

fn exact_use(
    module: &Module,
    function: &Function,
    child: LoanId,
    receipt: PrivateInlineReceipt,
) -> bool {
    let Some(consumer) = function.instruction(receipt.consumer) else {
        return false;
    };
    if consumer.origin.span() != receipt.call_span || !consumer.results.is_empty() {
        return false;
    }
    match (&receipt.use_, &consumer.operation) {
        (
            PrivateInlineConsumer::Append { element },
            Operation::ContainerAppendInout {
                loan,
                element: actual,
            },
        ) => {
            *loan == child
                && element == actual
                && function
                    .entity(EntityId::Value(*actual))
                    .is_some_and(|data| int(module, data.ty.semantic_type()))
        }
        (
            PrivateInlineConsumer::Direct { callee, parameter },
            Operation::DirectCall {
                receiver: None,
                callee: actual,
                arguments,
            },
        ) => {
            let Some(target) = module.function(*callee) else {
                return false;
            };
            callee == actual
                && target.receiver.is_none()
                && target.return_types.is_empty()
                && target.borrow_return.is_none()
                && target.carrier_return.is_none()
                && !target.never_returns
                && arguments.get(*parameter) == Some(&EntityId::Loan(child))
                && target
                    .blocks
                    .first()
                    .and_then(|entry| entry.parameters.get(*parameter))
                    .and_then(|formal| target.entity(*formal))
                    .is_some_and(|data| {
                        data.ty
                            == EntityType::Loan {
                                kind: LoanKind::Exclusive,
                                target: receipt.field_type,
                            }
                    })
                && arguments.iter().enumerate().all(|(index, argument)| {
                    index == *parameter
                        || matches!(argument, EntityId::Value(_))
                            && function
                                .entity(*argument)
                                .is_some_and(|data| int(module, data.ty.semantic_type()))
                })
        }
        _ => false,
    }
}

fn receipt_matches(
    module: &Module,
    function: &Function,
    child: LoanId,
    receipt: PrivateInlineReceipt,
    uses: &BTreeMap<EntityId, Vec<InstructionId>>,
) -> bool {
    let Some(projection) = function.instruction(receipt.formation) else {
        return false;
    };
    let Some(end) = function.instruction(receipt.end) else {
        return false;
    };
    if projection.operation
        != (Operation::PrivateExclusiveInlineFieldLoan(PrivateInlineProjection {
            base: receipt.parent,
            field: receipt.field_index,
        }))
        || projection.results != [EntityId::Loan(child)]
        || projection.origin.span() != receipt.projection_span
        || function.entity(EntityId::Loan(child)).map(|data| data.ty)
            != Some(EntityType::Loan {
                kind: LoanKind::Exclusive,
                target: receipt.field_type,
            })
        || module
            .type_origin(receipt.owner_type)
            .map(|origin| origin.declaration)
            != Some(receipt.nominal_span)
        || receipt.field_span.source_id() != receipt.nominal_span.source_id()
        || receipt.projection_span.source_id() != receipt.call_span.source_id()
        || receipt.call_span.start() > receipt.projection_span.start()
        || receipt.projection_span.end() > receipt.call_span.end()
        || !exact_parent(module, function, receipt)
        || !exact_use(module, function, child, receipt)
        || end.operation != (Operation::BorrowEnd { loan: child })
        || !end.results.is_empty()
        || end.origin.span() != receipt.call_span
        || uses.get(&EntityId::Loan(child)).map(Vec::as_slice)
            != Some(&[receipt.consumer, receipt.end][..])
    {
        return false;
    }
    // Consecutive operations in one block are the whole extent. No parent use,
    // transport, branch, terminator, extra call or alias-producing operation in between.
    function.block(projection.block).is_some_and(|block| {
        block
            .instructions
            .windows(3)
            .any(|ids| ids == [receipt.formation, receipt.consumer, receipt.end])
    }) && function.blocks.iter().all(|block| {
        !block
            .terminator
            .as_ref()
            .is_some_and(|term| term.kind.entities().contains(&EntityId::Loan(child)))
    })
}

pub(super) fn verify(function: &Function, module: &Module, errors: &mut Vec<VerifyError>) {
    let mut projections = Vec::new();
    for instruction in &function.instructions {
        if matches!(
            instruction.operation,
            Operation::PrivateExclusiveInlineFieldLoan(_)
        ) {
            projections.push(instruction);
        }
    }
    if projections.is_empty() && function.private_inline_receipts.is_empty() {
        return;
    }
    // This experimental slice proves one formation per function only.
    let mut uses = BTreeMap::<_, Vec<_>>::new();
    for instruction in &function.instructions {
        for entity in instruction.operation.entities() {
            uses.entry(entity).or_default().push(instruction.id);
        }
    }
    let valid = match (
        projections.as_slice(),
        function.private_inline_receipts.len(),
    ) {
        ([projection], 1) => match projection.results.as_slice() {
            [EntityId::Loan(child)] => {
                function
                    .private_inline_receipts
                    .get(child)
                    .is_some_and(|row| {
                        row.matches_source(module, function)
                            && receipt_matches(module, function, *child, row.receipt, &uses)
                    })
            }
            _ => false,
        },
        _ => false,
    };
    if !valid {
        errors.push(error(
            VerifyErrorKind::OperationContract { reason: CONTRACT },
            projections
                .first()
                .map_or(VerifyLocation::Function(function.id), |inst| {
                    VerifyLocation::Instruction(inst.id)
                }),
            &function.origin,
        ));
    }
}

pub(super) fn apply(
    _function: &Function,
    instruction: &Instruction,
    aliases: &AliasRoots,
    reborrows: &ReborrowDependencies,
    state: &BlockState,
    errors: &mut Vec<VerifyError>,
) {
    let Operation::PrivateExclusiveInlineFieldLoan(projection) = instruction.operation else {
        return;
    };
    let base = projection.base;
    let kind = if !state.loans.contains(&base) {
        Some(VerifyErrorKind::LoanInactive { loan: base })
    } else {
        state
            .loans
            .iter()
            .copied()
            .find(|active| {
                *active != base
                    && !reborrows.has_exact_ancestor(base, *active)
                    && aliases.overlap(EntityId::Loan(base), EntityId::Loan(*active))
            })
            .map(|dependent| VerifyErrorKind::LoanDependencyActive {
                parent: base,
                dependent,
            })
    };
    if let Some(kind) = kind {
        errors.push(error(
            kind,
            VerifyLocation::Instruction(instruction.id),
            &instruction.origin,
        ));
    }
}

pub(super) fn selected_append(function: &Function, loan: LoanId, operation: &Operation) -> bool {
    function.private_inline_receipts.get(&loan).is_some_and(|row| {
        let receipt = row.receipt;
        matches!(receipt.use_, PrivateInlineConsumer::Append { .. })
            && function.instruction(receipt.consumer).is_some_and(|inst| &inst.operation == operation)
            && matches!(operation, Operation::ContainerAppendInout { loan: actual, .. } if *actual == loan)
    })
}

pub(super) fn selected_direct(
    function: &Function,
    loan: LoanId,
    instruction: &Instruction,
    parameter: usize,
) -> bool {
    function.private_inline_receipts.get(&loan).is_some_and(|row| {
        let receipt = row.receipt;
        receipt.consumer == instruction.id && matches!(receipt.use_, PrivateInlineConsumer::Direct { parameter: index, .. } if index == parameter)
            && matches!(&instruction.operation, Operation::DirectCall { arguments, receiver: None, .. }
                if arguments.get(parameter) == Some(&EntityId::Loan(loan)))
    })
}

#[path = "private_inline_projection/tests.rs"]
mod tests;
