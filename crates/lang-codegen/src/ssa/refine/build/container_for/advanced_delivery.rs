//! A guarded true successor may create one next sequential List element loan.
use super::*;
use crate::ssa::{
    model::SsaTypeId,
    refine::body::{BlockRef, Slot},
};

/// The exact true edge of a physically emitted cursor-vs-length guard.
pub(super) struct GuardedListDelivery {
    provider: UnitStatementId,
    previous: SeqForFrame,
    successor: BlockRef,
}

impl Builder<'_, '_> {
    pub(super) fn guard_advanced_list_delivery(
        &mut self,
        provider: UnitStatementId,
        seq: SeqForFrame,
        length: Slot,
        boolean: lang_frontend::type_checking::UnitTypeId,
        [header, successor, exhausted]: [BlockRef; 3],
        at: Span,
    ) -> Result<GuardedListDelivery, LoweringError> {
        let guard = self.enter(header);
        self.leave_unclaimed(guard, at)?;
        let condition = self.value(
            ROp::Compare {
                operator: ComparisonOperator::LessThan,
                left: seq.cursor,
                right: length,
            },
            EntityType::Value(self.ssa_type(boolean, at)?),
            at,
        )?;
        self.terminate(
            RTerm::Branch {
                condition,
                when_true: successor,
                when_false: exhausted,
            },
            at,
        )?;
        Ok(GuardedListDelivery {
            provider,
            previous: seq,
            successor,
        })
    }

    /// Deliver the element on a true guarded successor after cursor advance.
    /// This lexical carrier still admits only the existing Discard shape.
    pub(super) fn deliver_advanced_list_element(
        &mut self,
        delivery: GuardedListDelivery,
        element_ty: SsaTypeId,
        at: Span,
    ) -> Result<Slot, LoweringError> {
        let GuardedListDelivery {
            provider,
            previous: seq,
            successor,
        } = delivery;
        let missing = || error(LoweringErrorKind::MissingFact, at);
        let frame = self.loops.last().ok_or_else(missing)?;
        let active = frame.seq_for.ok_or_else(missing)?;
        if self.block != Some(successor)
            || frame.statement != provider
            || active.source_loan != seq.source_loan
            || active.cursor != seq.cursor
            || active.elem_loan != seq.elem_loan
        {
            return Err(missing());
        }
        let element = self.value(
            ROp::ContainerElementPlace {
                owner: seq.source_loan,
                index: seq.cursor,
            },
            EntityType::Place(element_ty),
            at,
        )?;
        let loan = self.value(
            ROp::BorrowBegin {
                place: element,
                kind: LoanKind::Shared,
            },
            self.body.slots[seq.elem_loan.0],
            at,
        )?;
        self.loops
            .last_mut()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, at))?
            .seq_for
            .as_mut()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, at))?
            .elem_loan = loan;
        Ok(loan)
    }
}
