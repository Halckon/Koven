//! Read, lend and transfer authorized payloads of unique Box owners.
use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::UnitDropPoint,
    source::Span,
    type_checking::{Copyability, UnitExpressionId},
};

use super::{Builder, Lowered};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind, SsaTypeId},
    refine::{
        body::{ROp, Slot},
        box_value::BoxValueAccess,
    },
};

impl Builder<'_, '_> {
    pub(super) fn box_unbox(
        &mut self,
        call: UnitExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let access = self
            .inputs
            .box_unbox_access(call)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let declared_box = self.ssa_type(access.box_type, span)?;
        let payload = self.ssa_type(access.payload, span)?;
        let owner = self
            .required(access.receiver)?
            .ok_or_else(|| error(LoweringErrorKind::InvalidModel, span))?;
        if self.body.slots[owner.0] != EntityType::Value(declared_box)
            || self.types.heap_payloads.get(&declared_box) != Some(&payload)
        {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        self.deliver(access.receiver);
        let value = self.value(ROp::BoxUnbox { owner }, EntityType::Value(payload), span)?;
        self.drops(UnitDropPoint::CallReturn(call))?;
        Ok(Lowered::Value(value))
    }

    fn box_value_place(
        &mut self,
        access: BoxValueAccess,
        span: Span,
    ) -> Result<(Slot, SsaTypeId), LoweringError> {
        let owner = if let Some(symbol) = access.owner {
            *self
                .bindings
                .get(&symbol)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
        } else {
            let Lowered::Value(slot) = self.expression_inner(access.receiver)? else {
                return Err(error(LoweringErrorKind::InvalidModel, span));
            };
            self.register_temporary(access.receiver, slot)?;
            slot
        };
        let target = self.ssa_type(access.payload, span)?;
        let owner_type = self.ssa_type(access.box_type, span)?;
        if self.body.slots[owner.0] != EntityType::Value(owner_type)
            || self.types.heap_payloads.get(&owner_type) != Some(&target)
        {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        let place = self.value(
            ROp::HeapPayloadPlace { owner },
            EntityType::Place(target),
            span,
        )?;
        Ok((place, target))
    }

    pub(super) fn box_value_copy(
        &mut self,
        access: BoxValueAccess,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        if self.copyability_of(access.payload) != Copyability::Copyable {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        let receiver = self.unit(access.receiver);
        let (place, target) = self.box_value_place(access, span)?;
        let value = self.value(ROp::ReadPlace { place }, EntityType::Value(target), span)?;
        self.drops(UnitDropPoint::AfterExpression(receiver))?;
        Ok(Lowered::Value(value))
    }

    pub(super) fn box_value_call_loan(
        &mut self,
        access: BoxValueAccess,
        span: Span,
    ) -> Result<(Slot, ExpressionId), LoweringError> {
        let receiver = access.receiver;
        let (place, target) = self.box_value_place(access, span)?;
        let loan = self.value(
            ROp::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            },
            span,
        )?;
        Ok((loan, receiver))
    }
}
