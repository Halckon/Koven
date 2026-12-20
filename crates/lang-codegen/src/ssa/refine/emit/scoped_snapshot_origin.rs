//! Resolve an authenticated immutable initializer by its own Refine slot, never by the capture.
use super::*;
use crate::ssa::model::{ClosureCaptureOperand, FunctionId, InstructionId, ScopedSnapshotOrigin};

#[derive(Clone, Copy, Debug)]
pub(in crate::ssa::refine) struct Planned {
    pub(in crate::ssa::refine) initializer: Slot,
    pub(in crate::ssa::refine) binding: Slot,
    pub(in crate::ssa::refine) callee: FunctionId,
    pub(in crate::ssa::refine) span: Span,
    pub(in crate::ssa::refine) call_span: Span,
    pub(in crate::ssa::refine) relay: FunctionId,
    pub(in crate::ssa::refine) terminal: FunctionId,
    pub(in crate::ssa::refine) thunk: FunctionId,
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
        if !matches!(&statement.op, ROp::ClosureConstruct { captures, thunk, .. }
            if captures.as_slice() == [planned.binding] && *thunk == planned.thunk)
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
        if self.0.is_empty() {
            return Ok(());
        }
        // Resolve written callsite identities independently of their pack operands.
        // A duplicate emitted edge for one written callsite fails closed.
        let mut ingresses = std::collections::HashMap::new();
        for instruction in &function.instructions {
            if let Operation::DirectCall { callee, .. } = instruction.operation {
                ingresses
                    .entry((instruction.origin.span(), callee))
                    .and_modify(|id| *id = None)
                    .or_insert(Some(instruction.id));
            }
        }
        let mut used_ingresses = BTreeSet::new();
        for &(formation, plan) in &self.0 {
            let invalid = || error(LoweringErrorKind::InvalidModel, plan.span);
            let Some(&EntityId::Value(initializer)) = definitions.get(&plan.initializer) else {
                return Err(invalid());
            };
            let origin = ScopedSnapshotOrigin {
                initializer,
                callee: plan.callee,
                span: plan.span,
                call_span: plan.call_span,
                ingress: ingresses
                    .get(&(plan.call_span, plan.relay))
                    .copied()
                    .flatten()
                    .ok_or_else(invalid)?,
                relay: plan.relay,
                terminal: plan.terminal,
                thunk: plan.thunk,
            };
            // Distinct physical formations may not claim the same written delivery.
            if !used_ingresses.insert(origin.ingress) {
                return Err(invalid());
            }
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
