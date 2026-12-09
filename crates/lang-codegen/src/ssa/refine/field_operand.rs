//! Source-qualified shared field operands for Refine operations.

use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::{
        LoanKind, UnitIterationOwnershipPlan, UnitIterationSourceAccess, UnitLoanTarget,
        UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget,
    },
    parser::Expression,
    type_checking::{
        UnitAggregateProjectionDescriptor, UnitAggregateProjectionKind,
        UnitAggregateProjectionReceiver, UnitCallReceiverOrigin, UnitExpressionId, UnitTypeKind,
    },
};

use super::RefineInputs;

impl RefineInputs<'_> {
    /// Matches a sequential provider against a single field of a named, owned Result.Ok.
    pub(super) fn result_success_iteration_field(
        &self,
        plan: &UnitIterationOwnershipPlan,
        source: ExpressionId,
    ) -> Option<UnitAggregateProjectionDescriptor> {
        if plan.source_access() != UnitIterationSourceAccess::Owned
            || plan.descriptor().source() != UnitExpressionId::new(self.source_unit, source)
        {
            return None;
        }
        let UnitLoanTarget::Place(place) = plan.source()? else {
            return None;
        };
        let ungroup = |expression| {
            crate::ssa::borrow_result_support::ungroup(self.parsed, expression, self.span).ok()
        };
        let field = self
            .typed
            .aggregate_projection(UnitExpressionId::new(self.source_unit, ungroup(source)?))?;
        let UnitAggregateProjectionReceiver::Expression(parent) = field.receiver() else {
            return None;
        };
        let field_type = self.concrete(field.ty())?;
        if field.kind() != UnitAggregateProjectionKind::Field
            || parent.source_unit() != self.source_unit
            || Some(field_type) != self.concrete(plan.descriptor().source_type())
            || place.as_field_path() != Some(&[field.field()])
        {
            return None;
        }
        let types = self.typed.types();
        let UnitTypeKind::EnumCase { root, case } =
            types.get(self.typed.expression_type(parent)?)?
        else {
            return None;
        };
        let UnitTypeKind::Nominal { declaration, .. } = types.get(self.concrete(*root)?)? else {
            return None;
        };
        if Some(*declaration) != self.names.builtin_result_declaration() {
            return None;
        }
        let ok = self
            .typed
            .signatures()
            .declaration(*declaration)?
            .nominal()?
            .enum_cases()
            .iter()
            .find(|variant| variant.type_symbol() == *case && variant.name() == "Ok")?;
        let [payload] = ok.payloads() else {
            return None;
        };
        let owner = self
            .parsed
            .ast()
            .expressions()
            .get(ungroup(parent.expression())?)
            .ok()?;
        let span = owner.span();
        (payload.symbol() == field.field()
            && matches!(owner.payload(), Expression::Name)
            && self.references.get(&(span.start(), span.end())) == Some(&place.root()))
        .then_some(field)
    }

    pub(super) fn is_field_projection(&self, expression: ExpressionId) -> bool {
        let Ok(root) =
            crate::ssa::borrow_result_support::ungroup(self.parsed, expression, self.span)
        else {
            return false;
        };
        self.typed
            .aggregate_projection(UnitExpressionId::new(self.source_unit, root))
            .is_some_and(|projection| projection.kind() == UnitAggregateProjectionKind::Field)
    }

    pub(super) fn has_shared_field_operand_loan(
        &self,
        consumer: ExpressionId,
        operand: ExpressionId,
    ) -> bool {
        matches!(
            self.shared_field_operand_target(consumer, operand),
            Some(UnitLoanTarget::Place(_))
        )
    }

    // Retain the first exact shared operand fact. A later Place row must not
    // obscure a different first target when projection/materialization consume it.
    pub(super) fn shared_field_operand_target(
        &self,
        consumer: ExpressionId,
        operand: ExpressionId,
    ) -> Option<&UnitLoanTarget> {
        let id = |expression| UnitExpressionId::new(self.source_unit, expression);
        if !self.is_field_projection(operand) {
            return None;
        }
        self.owned
            .loans()
            .iter()
            .find(|loan| {
                loan.call() == id(consumer)
                    && loan.argument() == id(operand)
                    && loan.kind() == LoanKind::Shared
            })
            .map(|loan| loan.target())
    }

    /// getOrNull publishes a receiver fact instead of an argument loan.
    pub(super) fn get_or_null_field_receiver(
        &self,
        consumer: ExpressionId,
        operand: ExpressionId,
    ) -> bool {
        let id = |expression| UnitExpressionId::new(self.source_unit, expression);
        let Some(descriptor) = self.typed.container_get_or_null(id(consumer)) else {
            return false;
        };
        let receiver = id(operand);
        if descriptor.receiver() != receiver {
            return false;
        }
        let Ok(root) = crate::ssa::borrow_result_support::ungroup(self.parsed, operand, self.span)
        else {
            return false;
        };
        let Some(field) = self.typed.aggregate_projection(id(root)) else {
            return false;
        };
        field.kind() == UnitAggregateProjectionKind::Field
            && self.owned.receiver_fact(id(consumer)).is_some_and(|fact| {
                fact.source() == UnitCallReceiverOrigin::Expression(receiver)
                    && fact.kind() == UnitReceiverOwnershipKind::SharedLoan
                    && fact.receiver_type() == descriptor.container_type()
                    && matches!(fact.target(), UnitReceiverOwnershipTarget::Place(place)
                        if place.fields().last() == Some(&field.field()) && place.elements().is_empty())
            })
    }
}
