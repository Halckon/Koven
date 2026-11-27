//! Consume the authenticated pair marker before emitting either borrowed operand.
use super::*;

impl Builder<'_, '_> {
    pub(in crate::ssa::refine::build) fn require_linked_borrow_return(
        &self,
        call: UnitExpressionId,
        arguments: &[CallArgument],
        span: Span,
    ) -> Result<(), LoweringError> {
        let [left, right, control] = arguments else {
            return Ok(());
        };
        let reject = || error(LoweringErrorKind::MissingFact, span);
        let pair_row = |argument: ExpressionId| {
            let argument = self.unit(argument);
            let usage = self.inputs.synchronous_borrow_use(call, argument)?;
            let producer = usage.source_loan().call();
            let rows = self.inputs.owned.return_borrow_retirements_at(producer);
            match rows {
                [row] => Some((producer, row)),
                _ => None,
            }
        };
        let rows = [pair_row(left.value), pair_row(right.value)];
        if rows.iter().all(Option::is_none) {
            return Ok(());
        }
        if let [Some((producer, row)), None] = rows
            && let Some(proof) = self.inputs.paired_range_proof(call, arguments)
            && proof.is_mixed()
            && let Some(list) = self
                .inputs
                .synchronous_borrow_use(call, self.unit(left.value))
            && let UnitLoanTarget::Place(place) = list.origin()
        {
            let [consumer, source] = row.ended_loans();
            if producer != self.unit(left.value)
                || row.peer().is_some()
                || row.control() != proof.control()
                || row.exit() != proof.exit()
                || consumer != &proof.children()[0]
                || (source.call(), source.argument())
                    != (list.source_loan().call(), list.source_loan().argument())
                || source.target() != list.origin()
                || row.owner_drop().point() != UnitDropPoint::ControlTransfer(proof.exit())
                || row.owner_drop().target() != UnitDropTarget::Named(place.root())
            {
                return Err(reject());
            }
            return Ok(());
        }
        let [Some((x, a)), Some((y, b))] = rows else {
            return Err(reject());
        };
        if x == y
            || a.peer() != Some(y)
            || b.peer() != Some(x)
            || a.control() != self.unit(control.value)
            || b.control() != a.control()
            || a.exit() != b.exit()
            || a.owner_drop().target() == b.owner_drop().target()
        {
            return Err(reject());
        }
        // Individual exact loans/roots still pass the original nested-operand
        // and lowering checks. The linked pair is validated here only once.
        Ok(())
    }
}
