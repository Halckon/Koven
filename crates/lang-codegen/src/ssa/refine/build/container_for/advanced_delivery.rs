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
    // Used only after the caller has entered the authenticated true successor.
    // The same actual source, cursor, and element type feed place and loan.
    pub(super) fn deliver_shared_sequential_element(
        &mut self,
        source: Slot,
        cursor: Slot,
        element_ty: SsaTypeId,
        loan_type: EntityType,
        range_view: bool,
        at: Span,
    ) -> Result<Slot, LoweringError> {
        let projection = if range_view {
            ROp::RangeElementPlace {
                view: source,
                index: cursor,
            }
        } else {
            ROp::ContainerElementPlace {
                owner: source,
                index: cursor,
            }
        };
        let place = self.value(projection, EntityType::Place(element_ty), at)?;
        self.value(
            ROp::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            },
            loan_type,
            at,
        )
    }

    pub(super) fn guard_advanced_list_delivery(
        &mut self,
        provider: UnitStatementId,
        seq: SeqForFrame,
        length: Slot,
        boolean: lang_frontend::type_checking::UnitTypeId,
        [header, successor, exhausted]: [BlockRef; 3],
        at: Span,
    ) -> Result<GuardedListDelivery, LoweringError> {
        self.guard_list_delivery_edge(
            seq.cursor,
            length,
            boolean,
            [header, successor, exhausted],
            at,
        )?;
        Ok(GuardedListDelivery {
            provider,
            previous: seq,
            successor,
        })
    }

    pub(super) fn guard_list_delivery_edge(
        &mut self,
        cursor: Slot,
        length: Slot,
        boolean: lang_frontend::type_checking::UnitTypeId,
        [header, successor, exhausted]: [BlockRef; 3],
        at: Span,
    ) -> Result<(), LoweringError> {
        let guard = self.enter(header);
        self.leave_unclaimed(guard, at)?;
        let condition = self.value(
            ROp::Compare {
                operator: ComparisonOperator::LessThan,
                left: cursor,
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
        Ok(())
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
        let loan = self.deliver_shared_sequential_element(
            seq.source_loan,
            seq.cursor,
            element_ty,
            self.body.slots[seq.elem_loan.0],
            false,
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
