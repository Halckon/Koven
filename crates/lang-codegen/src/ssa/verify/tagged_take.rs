//! A consuming tagged projection requires the exact owner on a matching incoming edge.
use super::{Definition, EntityId, Function, VerifyError, VerifyErrorKind, VerifyLocation};
use crate::ssa::model::{ComparisonOperator, Operation, ScalarConstant, TerminatorKind, ValueId};

pub(super) fn verify_tagged_takes(function: &Function, errors: &mut Vec<VerifyError>) {
    let mut takes = function
        .instructions
        .iter()
        .filter_map(|instruction| {
            let Operation::TaggedTake { owner, variant } = instruction.operation else {
                return None;
            };
            Some((instruction, owner, variant))
        })
        .peekable();
    if takes.peek().is_none() {
        return;
    }

    let mut incoming = vec![Vec::new(); function.blocks.len()];
    for block in &function.blocks {
        if let Some(terminator) = &block.terminator {
            for target in terminator.kind.targets() {
                incoming[target.index()].push(&terminator.kind);
            }
        }
    }
    for (instruction, owner, variant) in takes {
        let matched = match incoming[instruction.block.index()].as_slice() {
            [
                TerminatorKind::Conditional {
                    condition,
                    when_true,
                    ..
                },
            ] if when_true.target == instruction.block => {
                let Some(Definition::BlockParameter { block, index }) = function
                    .entity(EntityId::Value(owner))
                    .map(|data| data.definition)
                else {
                    errors.push(invalid_take(instruction));
                    continue;
                };
                block == instruction.block
                    && when_true.arguments.get(index).is_some_and(|argument| {
                        let EntityId::Value(source) = *argument else {
                            return false;
                        };
                        matching_tag_test(function, *condition, source, variant)
                    })
            }
            _ => false,
        };
        if !matched {
            errors.push(invalid_take(instruction));
        }
    }
}

fn invalid_take(instruction: &crate::ssa::model::Instruction) -> VerifyError {
    VerifyError {
        kind: VerifyErrorKind::OperationContract {
            reason: "tagged take requires the exact owner from the matching tag-test edge",
        },
        location: VerifyLocation::Instruction(instruction.id),
        origin: Some(instruction.origin.clone()),
    }
}

fn matching_tag_test(
    function: &Function,
    condition: ValueId,
    owner: ValueId,
    variant: usize,
) -> bool {
    let definition = |value| {
        let Definition::InstructionResult { instruction, .. } =
            function.entity(EntityId::Value(value))?.definition
        else {
            return None;
        };
        function
            .instruction(instruction)
            .map(|inst| &inst.operation)
    };
    let Some(Operation::Compare {
        operator: ComparisonOperator::Equal,
        left,
        right,
    }) = definition(condition)
    else {
        return false;
    };
    matches!(
        (definition(*left), definition(*right)),
        (
            Some(Operation::TaggedDiscriminant { owner: tested }),
            Some(Operation::Constant(ScalarConstant::Integer(tag))),
        ) if *tested == owner && usize::try_from(*tag) == Ok(variant)
    )
}
