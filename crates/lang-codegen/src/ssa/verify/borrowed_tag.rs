//! Exact true-edge proof for borrowing the payload of a shared tagged value.
use crate::ssa::model::{
    BlockId, ComparisonOperator, Definition, EntityId, Function, LoanId, Operation, ScalarConstant,
    TerminatorKind, ValueId,
};

/// Build once per function. Count both edges even if a conditional targets the same block.
pub(super) struct Proofs {
    incoming: Vec<Option<BlockId>>,
    counts: Vec<usize>,
}

impl Proofs {
    pub(super) fn new(function: &Function) -> Self {
        let mut result = Self {
            incoming: vec![None; function.blocks.len()],
            counts: vec![0; function.blocks.len()],
        };
        for block in &function.blocks {
            if let Some(term) = &block.terminator {
                for target in term.kind.targets() {
                    let index = target.index();
                    result.counts[index] += 1;
                    result.incoming[index] = Some(block.id);
                }
            }
        }
        result
    }

    /// Only a direct true successor can use this proof. Its branch argument must
    /// be the exact loan observed in the immediately preceding guard block.
    pub(super) fn proves(
        &self,
        function: &Function,
        block: BlockId,
        child_source: LoanId,
        variant: usize,
    ) -> bool {
        if self.counts[block.index()] != 1 {
            return false;
        }
        let Some(guard) = self.incoming[block.index()] else {
            return false;
        };
        let Some(TerminatorKind::Conditional {
            condition,
            when_true,
            when_false,
        }) = function.blocks[guard.index()]
            .terminator
            .as_ref()
            .map(|term| &term.kind)
        else {
            return false;
        };
        if when_true.target != block || when_false.target == block {
            return false;
        }

        let Some(parameter) = function.blocks[block.index()]
            .parameters
            .iter()
            .position(|entity| *entity == EntityId::Loan(child_source))
        else {
            return false;
        };
        let Some(&EntityId::Loan(guard_source)) = when_true.arguments.get(parameter) else {
            return false;
        };
        let Some(Operation::Compare {
            operator: ComparisonOperator::Equal,
            left,
            right,
        }) = local_value(function, guard, *condition)
        else {
            return false;
        };
        let matches_pair = |tag, constant| {
            matches!(local_value(function, guard, tag),
                Some(Operation::BorrowedTaggedDiscriminant { source }) if *source == guard_source)
                && matches!(local_value(function, guard, constant),
                    Some(Operation::Constant(ScalarConstant::Integer(value)))
                        if i128::try_from(variant).ok() == Some(*value))
        };
        matches_pair(*left, *right) || matches_pair(*right, *left)
    }
}

fn local_value(function: &Function, block: BlockId, value: ValueId) -> Option<&Operation> {
    let Definition::InstructionResult { instruction, .. } =
        function.entity(EntityId::Value(value))?.definition
    else {
        return None;
    };
    let instruction = function.instruction(instruction)?;
    (instruction.block == block).then_some(&instruction.operation)
}
