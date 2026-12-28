//! A normal Borrow member may receive a local List's original element loan.
use lang_frontend::{
    name_resolution::SymbolKind,
    name_resolution::UnitSymbolId,
    ownership_checking::{
        ElementIndexIdentity, UnitDropPoint, UnitDropTarget, UnitReceiverOwnershipFact,
        UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget,
    },
    parser::{Expression, LiteralKind},
    type_checking::{
        BuiltinType, CallableResultSource, ContainerConstructionKind, Copyability, ParameterMode,
        SequentialContainerKind, UnitCallDescriptor, UnitCallReceiverOrigin, UnitCallTarget,
        UnitExpressionId, UnitTypeId, UnitTypeKind, integer_literal_magnitude,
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
        #[cfg(test)]
        super::indexed_member_trace::record(self, call.expression(), "indexed-member-enter");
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
        #[cfg(test)]
        super::indexed_member_trace::record(self, id, "indexed-member-call-authenticated");
        let ungroup = |expression| {
            crate::ssa::borrow_result_support::ungroup(self.parsed, expression, self.span).ok()
        };
        let root = UnitExpressionId::new(self.source_unit, ungroup(operand.expression())?);
        let element = self.typed.element_place(root)?;
        let element_type = self.concrete(element.element_type())?;
        #[cfg(test)]
        super::indexed_member_trace::record(self, id, "indexed-member-element-typed");

        if !matches!(
            element.container(),
            SequentialContainerKind::List | SequentialContainerKind::MutableList
        ) || element.expression() != root
            || element.receiver().source_unit() != self.source_unit
            || element.index().source_unit() != self.source_unit
            || self.concrete(receiver.ty())? != element_type
            || self.concrete(self.typed.expression_type(root)?)? != element_type
            || self.typed.copyability(element_type) != Copyability::MoveOnly
            || self.typed.expression_falls_through(element.index()) != Some(true)
        {
            #[cfg(test)]
            super::indexed_member_trace::record(
                self,
                id,
                if !matches!(
                    element.container(),
                    SequentialContainerKind::List | SequentialContainerKind::MutableList
                ) {
                    "indexed-member-rejected-non-list"
                } else {
                    "indexed-member-rejected-other-type-check"
                },
            );
            return None;
        }
        #[cfg(test)]
        super::indexed_member_trace::record(self, id, "indexed-member-list-type-guard-passed");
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
        #[cfg(test)]
        super::indexed_member_trace::record(self, id, "indexed-member-place-guard-passed");
        if element.container() == SequentialContainerKind::MutableList {
            let valid = self
                .indexed_mutable_member_drop(call, fact, place.root(), element_type)
                .is_some();
            #[cfg(test)]
            super::indexed_member_trace::record(
                self,
                id,
                if valid {
                    "indexed-mutable-member-exact-drop-passed"
                } else {
                    "indexed-mutable-member-exact-drop-refused"
                },
            );
            if !valid {
                return None;
            }
        }
        Some((operand, place.root(), container_type))
    }
}

impl RefineInputs<'_> {
    pub(super) fn indexed_member_local_owner(
        &self,
        initializer: UnitExpressionId,
        raw_initializer: UnitExpressionId,
        root: UnitSymbolId,
        declared: UnitTypeId,
    ) -> bool {
        if self
            .typed
            .container_construction(initializer)
            .is_some_and(|construction| {
                construction.expression() == initializer
                    && construction.container() == SequentialContainerKind::List
                    && self
                        .concrete(construction.container_type())
                        .unwrap_or(construction.container_type())
                        == declared
            })
        {
            return true;
        }
        self.indexed_mutable_member_birth(initializer, raw_initializer, root, declared)
            .is_some()
    }

    fn indexed_mutable_member_birth(
        &self,
        initializer: UnitExpressionId,
        raw_initializer: UnitExpressionId,
        root: UnitSymbolId,
        declared: UnitTypeId,
    ) -> Option<()> {
        if initializer != raw_initializer
            || initializer.source_unit() != self.source_unit
            || root.source_unit() != self.source_unit
            || self.function_item.is_none()
            || self.function_owner.is_some()
            || !self.substitutions.is_empty()
            || self.static_self.is_some()
            || self.constant_owned.is_some()
            || self
                .owned
                .formed_owned_locals()
                .binary_search(&root)
                .is_err()
        {
            return None;
        }
        let construction = self.drop_index?.r06_container(self.typed, initializer)?;
        if construction.container() != SequentialContainerKind::MutableList
            || construction.kind() != ContainerConstructionKind::ListForm
            || construction.parameter_modes() != [ParameterMode::Value]
            || construction.container_type() != declared
            || self.typed.expression_type(initializer) != Some(declared)
        {
            return None;
        }
        let ast = self.parsed.ast().expressions();
        let Expression::Call {
            callee, arguments, ..
        } = ast.get(initializer.expression()).ok()?.payload()
        else {
            return None;
        };
        let callee = ast.get(*callee).ok()?;
        let [arg] = arguments.as_slice() else {
            return None;
        };
        if !matches!(callee.payload(), Expression::Name)
            || self.sources.slice(callee.span()).ok()? != "mutableListOf"
            || arg.named_prefix.is_some()
            || arg.mode_marker.is_some()
            || self
                .typed
                .expression_type(UnitExpressionId::new(self.source_unit, arg.value))
                != Some(construction.element_type())
            || !matches!(self.typed.types().get(construction.element_type()),Some(UnitTypeKind::Nominal{arguments,..}) if arguments.is_empty())
            || self.typed.copyability(construction.element_type()) != Copyability::MoveOnly
            || self.typed.is_resource_type(construction.element_type()) != Some(false)
        {
            return None;
        }
        Some(())
    }

    /// MutableList support is confined to an ordinary last-use local Shared
    /// member with the real unique Named drop at this call's return. No new
    /// receiver cleanup is synthesized; the existing member builder ends
    /// its short physical receiver loan before replaying this exact drop.
    fn indexed_mutable_member_drop(
        &self,
        call: &UnitCallDescriptor,
        fact: &UnitReceiverOwnershipFact,
        root: UnitSymbolId,
        element_type: UnitTypeId,
    ) -> Option<()> {
        let UnitCallTarget::Symbol(method) = call.target() else {
            return None;
        };
        if method.source_unit() != self.source_unit
            || !call.instance().type_arguments().is_empty()
            || root.source_unit() != self.source_unit
            || self.function_item.is_none()
            || self.function_owner.is_some()
            || !self.substitutions.is_empty()
            || self.static_self.is_some()
            || self.constant_owned.is_some()
            || self
                .owned
                .formed_owned_locals()
                .binary_search(&root)
                .is_err()
            || !matches!(self.typed.types().get(element_type),Some(UnitTypeKind::Nominal{arguments,..}) if arguments.is_empty())
            || self.typed.is_resource_type(element_type) != Some(false)
            || self.typed.types().builtin(BuiltinType::Int) != Some(call.return_type())
        {
            return None;
        }
        let source = self
            .names
            .names()
            .source_units()
            .get(root.source_unit().index())?;
        if source.source_unit() != self.source_unit {
            return None;
        }
        let symbol = source.resolution().symbols().get(root.symbol().index())?;
        if symbol.id() != root.symbol()
            || symbol.kind() != SymbolKind::Variable
            || symbol.is_synthetic()
            || symbol.span().source_id() != self.span.source_id()
            || symbol.span().start() < self.span.start()
            || symbol.span().end() > self.span.end()
        {
            return None;
        }
        let id = call.expression();
        let point = UnitDropPoint::CallReturn(id);
        let facts = self.owned.drops();
        let index = self.drop_index?;
        let drop = index.unique_named_drop(root, facts)?;
        let [ordinal] = index.emission_rows(point, facts) else {
            return None;
        };
        if facts.get(*ordinal) != Some(drop)
            || drop.point() != point
            || drop.target() != UnitDropTarget::Named(root)
            || drop.value_origin() != symbol.span()
            || drop.is_conditional_temporary()
            || self.single_receiver_facts?.receiver(self.owned, id) != Some(fact)
            || self
                .single_receiver_facts?
                .has_end(self.owned, id, |_| true)
        {
            return None;
        }
        Some(())
    }
}
