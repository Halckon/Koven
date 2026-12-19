//! Resolve an authenticated immutable initializer by its own Refine slot, never by the capture.
use super::*;
use crate::ssa::model::{ClosureCaptureOperand, FunctionId, InstructionId, ScopedSnapshotOrigin};

#[derive(Clone, Copy, Debug)]
pub(in crate::ssa::refine) struct Planned {
    pub(in crate::ssa::refine) initializer: Slot,
    pub(in crate::ssa::refine) binding: Slot,
    pub(in crate::ssa::refine) callee: FunctionId,
    pub(in crate::ssa::refine) span: Span,
}

#[derive(Default)]
pub(in crate::ssa::refine) struct Emitted(Vec<(InstructionId, Planned)>);

impl Emitted {
    pub(in crate::ssa::refine) fn formation(
        &mut self,
        body: &RefinedBody,
        statement: &super::super::body::RStmt,
        instruction: InstructionId,
    ) -> Result<(), LoweringError> {
        let [result] = statement.results.as_slice() else {
            return Ok(());
        };
        let Some(planned) = body.scoped_snapshot_formations.get(result).copied() else {
            return Ok(());
        };
        if !matches!(&statement.op, ROp::ClosureConstruct { captures, .. }
            if captures.as_slice() == [planned.binding])
        {
            return Err(error(LoweringErrorKind::InvalidModel, statement.span));
        }
        self.0.push((instruction, planned));
        Ok(())
    }

    pub(super) fn finish(
        &self,
        function: &mut Function,
        definitions: &BTreeMap<Slot, EntityId>,
    ) -> Result<(), LoweringError> {
        for &(formation, plan) in &self.0 {
            let invalid = || error(LoweringErrorKind::InvalidModel, plan.span);
            let Some(&EntityId::Value(initializer)) = definitions.get(&plan.initializer) else {
                return Err(invalid());
            };
            let origin = ScopedSnapshotOrigin {
                initializer,
                callee: plan.callee,
                span: plan.span,
            };
            let Some(instruction) = function.instructions.get_mut(formation.index()) else {
                return Err(invalid());
            };
            let Operation::ClosureConstruct { captures, .. } = &mut instruction.operation else {
                return Err(invalid());
            };
            let [ClosureCaptureOperand::Owned(operand)] = captures.as_mut_slice() else {
                return Err(invalid());
            };
            // The refined operand was already checked against the immutable binding.
            // Its Copyable initializer has the same value on every path. Use the
            // original SSA definition, not a continuation block's synthetic
            // forwarding parameter; ordinary dominance verifies this direct use.
            *operand = initializer;
            if function
                .scoped_snapshot_origins
                .insert(formation, origin)
                .is_some()
            {
                return Err(invalid());
            }
        }
        Ok(())
    }
}
