//! Admission and construction share the validated identity of a direct owned heap field.
use super::RefineInputs;
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    ownership_checking::{
        LoanKind, UnitLoanTarget, UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget,
    },
    parser::Expression,
    source::Span,
    type_checking::{
        Copyability, NominalKind, UnitAggregateProjectionKind, UnitAggregateProjectionReceiver,
        UnitCallReceiverOrigin, UnitExpressionId, UnitTypeId, UnitTypeKind,
    },
};

pub(super) struct InoutField {
    pub(super) owner: UnitSymbolId,
    pub(super) owner_ty: UnitTypeId,
    pub(super) field: UnitSymbolId,
    pub(super) target: UnitTypeId,
    pub(super) begin: Span,
}

impl RefineInputs<'_> {
    pub(super) fn inout_field(
        &self,
        call: UnitExpressionId,
        argument: ExpressionId,
        parameter: UnitTypeId,
    ) -> Option<InoutField> {
        let argument = UnitExpressionId::new(self.source_unit, argument);
        if call.source_unit() != self.source_unit {
            return None;
        }
        let mut field = self.direct_heap_field(argument, parameter)?;
        let mut loans = self
            .owned
            .loans()
            .iter()
            .filter(|loan| loan.call() == call && loan.argument() == argument);
        let loan = loans.next()?;
        if loans.next().is_some()
            || loan.kind() != LoanKind::Exclusive
            || loan.end_span()
                != self
                    .parsed
                    .ast()
                    .expressions()
                    .get(call.expression())
                    .ok()?
                    .span()
            || !matches!(loan.target(), UnitLoanTarget::Place(place)
                if place.root() == field.owner && place.fields() == [field.field] && place.element().is_none())
        {
            return None;
        }
        field.begin = loan.begin_span();
        Some(field)
    }

    /// The Map descriptor and the two-phase receiver receipt must name the same field.
    pub(super) fn map_put_field(&self, call: UnitExpressionId) -> Option<(InoutField, bool)> {
        let descriptor = self.typed.map_put(call)?;
        let receiver = descriptor.receiver();
        if call.source_unit() != self.source_unit
            || descriptor.expression() != call
            || descriptor.key().source_unit() != self.source_unit
            || descriptor.value().source_unit() != self.source_unit
        {
            return None;
        }
        let ty = self.typed.expression_type(receiver)?;
        let mut field = self.direct_heap_field(receiver, ty)?;
        let fact = self.single_receiver_facts.map_or_else(
            || self.owned.receiver_fact(call),
            |index| index.receiver(self.owned, call),
        )?;
        let falls_through = self.typed.expression_falls_through(call)?;
        if fact.call() != call
            || fact.source() != UnitCallReceiverOrigin::Expression(receiver)
            || fact.receiver_type() != ty
            || fact.kind() != UnitReceiverOwnershipKind::ExclusiveLoan
            || !fact.is_receiver_reservation()
            || fact.activation_point() != falls_through.then_some(call)
            || !matches!(fact.target(), UnitReceiverOwnershipTarget::Place(place)
                if place.root() == field.owner && place.fields() == [field.field] && place.element().is_none())
        {
            return None;
        }
        field.begin = fact.begin_span();
        Some((field, falls_through))
    }

    fn direct_heap_field(
        &self,
        argument: UnitExpressionId,
        parameter: UnitTypeId,
    ) -> Option<InoutField> {
        let nodes = self.parsed.ast().expressions();
        let ungrouped = |mut id| {
            while let Expression::Group { expression } = nodes.get(id).ok()?.payload() {
                id = *expression;
            }
            Some(id)
        };
        let projection_id =
            UnitExpressionId::new(self.source_unit, ungrouped(argument.expression())?);
        let projection = self.typed.aggregate_projection(projection_id)?;
        let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
            return None;
        };
        if argument.source_unit() != self.source_unit
            || receiver.source_unit() != self.source_unit
            || projection.kind() != UnitAggregateProjectionKind::Field
            || self.typed.non_null_use(argument).is_some()
        {
            return None;
        }
        let target = self.concrete(projection.ty())?;
        if target != self.concrete(parameter)?
            || self.concrete(self.typed.expression_type(argument)?)? != target
            || !matches!(
                self.typed.copyability(target),
                Copyability::Copyable | Copyability::MoveOnly
            )
        {
            return None;
        }
        let receiver = nodes.get(ungrouped(receiver.expression())?).ok()?;
        if !matches!(receiver.payload(), Expression::Name) {
            return None;
        }
        let span = receiver.span();
        let owner = *self.references.get(&(span.start(), span.end()))?;
        let owner_ty = self.concrete(self.typed.symbol_type(owner)?)?;
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = self.typed.types().get(owner_ty)?
        else {
            return None;
        };
        let nominal = self
            .typed
            .signatures()
            .declaration(*declaration)?
            .nominal()?;
        if nominal.kind() != NominalKind::Class || !arguments.is_empty() {
            return None;
        }
        let field = projection.field();
        Some(InoutField {
            owner,
            owner_ty,
            field,
            target,
            begin: span,
        })
    }
}
