//! Exact private RCB08 member call from a frozen ordinary source plan.
use super::*;
use crate::ssa::unit_plan::direct_owned_field::Request;
use lang_frontend::type_checking::UnitAggregateProjectionReceiver;

impl Builder<'_, '_> {
    pub(super) fn lend_direct_owned_field(
        &mut self,
        request: Request,
        view_ty: SsaTypeId,
        root: ExpressionId,
        span: Span,
    ) -> Result<ProjectionLoan, LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let projection = self
            .inputs
            .typed
            .aggregate_projection(request.projection)
            .ok_or_else(missing)?;
        let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
            return Err(missing());
        };
        let (Expression::Name, receiver_span) = self.node(receiver.expression())? else {
            return Err(missing());
        };
        if self.unit(root) != request.projection
            || receiver.source_unit() != self.inputs.source_unit
            || self.reference(receiver_span)? != request.holder
            || projection.field() != request.field
            || self.expression_type(receiver.expression())? != request.holder_type
            || self.borrowed.contains_key(&request.holder)
        {
            return Err(missing());
        }
        let owner = *self.bindings.get(&request.holder).ok_or_else(missing)?;
        let owner_type = self.ssa_type(request.holder_type, span)?;
        let payload = *self
            .types
            .heap_payloads
            .get(&owner_type)
            .ok_or_else(missing)?;
        let closure = self
            .inputs
            .callables
            .get(&request.formation)
            .ok_or_else(missing)?
            .callable;
        if self.body.slots[owner.0] != EntityType::Value(owner_type)
            || self
                .types
                .field_indices
                .get(&(request.holder_type, request.field))
                != Some(&0)
            || !matches!(self.types.ssa_types.get(payload.index()), Some(crate::ssa::model::SsaTypeKind::Aggregate{fields,..}) if fields.as_slice()==[closure])
        {
            return Err(missing());
        }
        let base = self.value(
            ROp::HeapPayloadPlace { owner },
            EntityType::Place(payload),
            receiver_span,
        )?;
        let place = self.value(
            ROp::FieldPlace { base, field: 0 },
            EntityType::Place(closure),
            self.span(root),
        )?;
        let source = self.value(
            ROp::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: closure,
            },
            self.span(root),
        )?;
        let view = self.value(
            ROp::CallableViewOf { source },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: view_ty,
            },
            span,
        )?;
        Ok((view, vec![source, view], vec![receiver.expression()]))
    }
}
