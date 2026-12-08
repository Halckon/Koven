//! A normal Borrow member may receive a local List's original element loan.
use lang_frontend::{
    name_resolution::UnitSymbolId,
    ownership_checking::{
        ElementIndexIdentity, UnitReceiverOwnershipFact, UnitReceiverOwnershipKind,
        UnitReceiverOwnershipTarget,
    },
    parser::{Expression, LiteralKind},
    type_checking::{
        BuiltinType, CallableResultSource, Copyability, ParameterMode, SequentialContainerKind,
        UnitCallDescriptor, UnitCallReceiverOrigin, UnitCallTarget, UnitExpressionId, UnitTypeId,
        integer_literal_magnitude,
    },
};

use super::RefineInputs;

impl RefineInputs<'_> {
    /// Authenticate the same typed index, exact receiver fact and dispatch in admission and build.
    pub(super) fn indexed_member_receiver(
        &self,
        call: &UnitCallDescriptor,
        fact: &UnitReceiverOwnershipFact,
    ) -> Option<(UnitExpressionId, UnitSymbolId, UnitTypeId)> {
        let receiver = call.receiver()?;
        let UnitCallReceiverOrigin::Expression(operand) = receiver.origin() else {
            return None;
        };
        let UnitReceiverOwnershipTarget::Place(place) = fact.target() else {
            return None;
        };
        let id = call.expression();
        let planned = self.source_plan.call_site(self.source_token, id)?;
        let dispatch = planned.dispatch_key()?;
        if operand.source_unit() != self.source_unit
            || id.source_unit() != self.source_unit
            || fact.call() != id
            || fact.source() != receiver.origin()
            || fact.receiver_type() != receiver.ty()
            || fact.kind() != UnitReceiverOwnershipKind::SharedLoan
            || fact.is_receiver_reservation()
            || fact.activation_point().is_some()
            || receiver.mode() != ParameterMode::Borrow
            || receiver.is_qualified_super()
            || !matches!(
                call.target(),
                UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
            )
            || !call.arguments().is_empty()
            || call.aborts()
            || call.borrow_return().is_some()
            || call.result_source() != CallableResultSource::Owned
            || !planned.delegation().is_empty()
            || !self.function_ids.contains_key(dispatch)
            || self.owned.call_may_dispatch(id) != Some(true)
        {
            return None;
        }
        let ungroup = |expression| {
            crate::ssa::borrow_result_support::ungroup(self.parsed, expression, self.span).ok()
        };
        let root = UnitExpressionId::new(self.source_unit, ungroup(operand.expression())?);
        let element = self.typed.element_place(root)?;
        let element_type = self.concrete(element.element_type())?;
        if element.container() != SequentialContainerKind::List
            || element.expression() != root
            || element.receiver().source_unit() != self.source_unit
            || element.index().source_unit() != self.source_unit
            || self.concrete(receiver.ty())? != element_type
            || self.concrete(self.typed.expression_type(root)?)? != element_type
            || self.typed.copyability(element_type) != Copyability::MoveOnly
            || self.typed.expression_falls_through(element.index()) != Some(true)
        {
            return None;
        }
        let nodes = self.parsed.ast().expressions();
        let container = nodes.get(ungroup(element.receiver().expression())?).ok()?;
        let index = nodes.get(ungroup(element.index().expression())?).ok()?;
        let Expression::Literal(LiteralKind::Integer(kind)) = index.payload() else {
            return None;
        };
        let magnitude = integer_literal_magnitude(self.sources.slice(index.span()).ok()?, *kind)?;
        // Dynamic indices need their own evaluation/ownership handoff proof.
        let index_value = i128::try_from(magnitude).ok()?;
        let container_type = self.concrete(self.typed.expression_type(element.receiver())?)?;
        let (fields, indices) = place.as_terminal_element_path()?;
        if !matches!(container.payload(), Expression::Name)
            || self
                .references
                .get(&(container.span().start(), container.span().end()))
                .copied()
                != Some(place.root())
            || self.concrete(self.typed.expression_type(element.index())?)?
                != self.typed.types().builtin(BuiltinType::Int)?
            || !fields.is_empty()
            || indices != [ElementIndexIdentity::Known(index_value)]
        {
            return None;
        }
        Some((operand, place.root(), container_type))
    }
}
