//! The exact ordinary local borrowed-result call with one distinct, short
//! non-source Inout argument. Keep the existing BorrowCall and writeback ABI.
use lang_frontend::{ownership_checking::UnitDropPoint, parser::Expression, source::Span};

use super::Builder;
use crate::ssa::{
    borrow_result_support::non_source_inout::NonSourceInoutCallProof,
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, FunctionId, LoanKind, SsaTypeId},
    refine::body::{ROp, Slot},
};

impl Builder<'_, '_> {
    pub(super) fn lower_non_source_inout_borrow_call(
        &mut self,
        proof: NonSourceInoutCallProof,
        callee: FunctionId,
        target: SsaTypeId,
        span: Span,
    ) -> Result<(Slot, Vec<Slot>), LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let call = proof.source_loan.call();
        let (source_expr, source_span) = self.node(proof.source_arg.expression())?;
        let (aux_expr, aux_span) = self.node(proof.aux_arg.expression())?;
        if self.unit(proof.source_arg.expression()) != proof.source_arg
            || self.unit(proof.aux_arg.expression()) != proof.aux_arg
            || !matches!(source_expr, Expression::Name)
            || !matches!(aux_expr, Expression::Name)
            || self.reference(source_span)? != proof.source_root
            || self.reference(aux_span)? != proof.aux_root
            || self
                .borrow_binding_initializer(call.expression(), Some(proof.binding))
                .is_none()
            || self.borrowed.contains_key(&proof.source_root)
            || self.borrowed.contains_key(&proof.aux_root)
        {
            return Err(invalid());
        }
        let source_owner = *self.bindings.get(&proof.source_root).ok_or_else(invalid)?;
        let aux_owner = *self.bindings.get(&proof.aux_root).ok_or_else(invalid)?;
        if source_owner == aux_owner
            || self.body.slots.get(source_owner.0) != Some(&EntityType::Value(target))
            || self.body.slots.get(aux_owner.0) != Some(&EntityType::Value(target))
        {
            return Err(invalid());
        }
        // The shared source is formed before the later Exclusive operand and
        // must remain live until the borrowed result consumes its actual End.
        let Some((source, created, read)) =
            self.borrow_call_operand_loan(proof.source_arg.expression(), None, source_span)?
        else {
            return Err(invalid());
        };
        if created.as_slice() != [source]
            || read.is_some()
            || self.body.slots.get(source.0)
                != Some(&EntityType::Loan {
                    kind: LoanKind::Shared,
                    target,
                })
        {
            return Err(invalid());
        }
        self.pending_call_loans.push(source);
        let (auxiliary, Some(writeback)) = self.inout_argument(proof.aux_arg.expression())? else {
            return Err(invalid());
        };
        if auxiliary == source
            || self.body.slots.get(auxiliary.0)
                != Some(&EntityType::Loan {
                    kind: LoanKind::Exclusive,
                    target,
                })
        {
            return Err(invalid());
        }
        self.pending_call_loans.push(auxiliary);
        let result = self.value(
            ROp::BorrowCall {
                callee,
                arguments: vec![source, auxiliary],
                source,
            },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            },
            span,
        )?;
        // The proof binds the auxiliary's unique End to this CallReturn.
        // It is never part of the result's continued source loan ledger.
        self.push(ROp::BorrowEnd { loan: auxiliary }, Vec::new(), span)?;
        self.pending_call_loans
            .retain(|&loan| loan != auxiliary && loan != source);
        self.write_back(writeback)?;
        self.drops(UnitDropPoint::CallReturn(call))?;
        Ok((result, created))
    }
}
