//! Refine admission for direct inout places and authenticated exclusive loans.
use super::*;

impl Checker<'_, '_> {
    /// `&x` for an `Inout` parameter: a known local with supported storage, or an `Inout`
    /// parameter passed on, whose exclusive loan the ownership facts publish.
    pub(in crate::ssa::refine::subset) fn inout_argument(
        &mut self,
        call: ExpressionId,
        value: ExpressionId,
        parameter: UnitTypeId,
    ) -> bool {
        self.migrated = true;
        if let Some(element) =
            self.inputs
                .inout_array_element_argument(self.id(call), value, parameter)
        {
            return self.named_container_binding(element.receiver, element.container)
                == Some(element.owner)
                && self.is_int_index(element.index)
                && self.expression(element.index);
        }
        if let Some(field) = self.inputs.inout_field(self.id(call), value, parameter) {
            return self.known.contains(&field.owner)
                && matches!(
                    self.parameter_mode(field.owner),
                    None | Some(ParameterMode::Inout)
                )
                && self.class_field(field.owner_ty, field.field)
                && self.storage_type(field.target);
        }
        if let Some(field) = self
            .inputs
            .receiver_field_projection(self.id(call), value, parameter)
        {
            return self.class_field(field.owner_type, field.field)
                && self.storage_type(self.c(parameter));
        }
        let Some(symbol) = self.direct_place_symbol(value) else {
            return false;
        };
        let (call, value_id) = (self.id(call), self.id(value));
        let typed = self.inputs.typed;
        self.known.contains(&symbol)
            && matches!(
                self.parameter_mode(symbol),
                None | Some(ParameterMode::Inout)
            )
            && typed.non_null_use(value_id).is_none()
            && self.symbol_type(symbol).is_some_and(|ty| {
                self.storage_type(ty) && self.expression_type_of(value_id) == Some(ty)
            })
            && (self.inputs.owned.loans().iter().any(|loan| {
                loan.call() == call
                    && loan.argument() == value_id
                    && loan.kind() == lang_frontend::ownership_checking::LoanKind::Exclusive
                    && matches!(loan.target(), lang_frontend::ownership_checking::UnitLoanTarget::Place(place)
                        if place.is_root() && place.root() == symbol)
            }) || self.inputs.owned.receiver_fact(call).is_some_and(|fact| {
                fact.source()
                    == lang_frontend::type_checking::UnitCallReceiverOrigin::Expression(value_id)
                    && fact.kind()
                        == lang_frontend::ownership_checking::UnitReceiverOwnershipKind::ExclusiveLoan
                    && matches!(fact.target(), lang_frontend::ownership_checking::UnitReceiverOwnershipTarget::Place(place)
                        if place.is_root() && place.root() == symbol)
            }))
    }

    pub(in crate::ssa::refine::subset) fn direct_place_symbol(
        &self,
        mut expression: ExpressionId,
    ) -> Option<lang_frontend::name_resolution::UnitSymbolId> {
        loop {
            let node = self
                .inputs
                .parsed
                .ast()
                .expressions()
                .get(expression)
                .ok()?;
            match node.payload() {
                Expression::Name => return self.reference(expression),
                Expression::This if self.inputs.receiver.is_none() => {
                    return self.reference(expression);
                }
                Expression::Group { expression: inner } => expression = *inner,
                _ => return None,
            }
        }
    }
}
