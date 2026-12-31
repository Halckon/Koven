//! MBC01: independently authenticate the narrow source-issued direct Map receiver handoff.
use super::RefineInputs;
use lang_frontend::{
    ownership_checking::{
        BorrowSourceLoan, LoanKind, UnitDropPoint, UnitLoanTarget, UnitReceiverOwnershipFact,
        UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget,
    },
    parser::Expression,
    type_checking::{
        BuiltinType, CallableResultSource, Copyability, IntrinsicTypeConstructor, ParameterMode,
        UnitCallDescriptor, UnitCallReceiverOrigin, UnitCallTarget, UnitExpressionId,
        UnitMapRequireValueDescriptor, UnitTypeKind,
    },
};

#[derive(Clone)]
pub(super) struct MapReceiverResult {
    pub(super) inner: UnitExpressionId,
    pub(super) map: UnitMapRequireValueDescriptor,
    pub(super) source: BorrowSourceLoan<UnitExpressionId>,
    pub(super) receiver: UnitReceiverOwnershipFact,
}

impl RefineInputs<'_> {
    pub(super) fn map_receiver_requires_proof(&self, origin: UnitCallReceiverOrigin) -> bool {
        let UnitCallReceiverOrigin::Expression(inner) = origin else {
            return false;
        };
        inner.source_unit() == self.source_unit
            && self
                .drop_index
                .is_some_and(|index| index.map_receiver_require_present(inner, self.typed))
    }
    pub(super) fn map_receiver_result(
        &self,
        call: UnitExpressionId,
        outer: &UnitCallDescriptor,
    ) -> Option<MapReceiverResult> {
        if call.source_unit() != self.source_unit || self.function_item.is_none() {
            return None;
        }
        let typed = self.typed;
        if outer.expression() != call || outer.aborts() {
            return None;
        }
        let receiver = outer.receiver()?;
        let UnitCallReceiverOrigin::Expression(inner) = receiver.origin() else {
            return None;
        };
        if inner.source_unit() != self.source_unit
            || receiver.mode() != ParameterMode::Borrow
            || outer.result_source() != CallableResultSource::Owned
            || !matches!(outer.target(), UnitCallTarget::Symbol(_))
        {
            return None;
        }
        let index = self.drop_index?;
        let map = index.map_receiver_require(inner, typed)?;
        let (usage, fact) = index.map_receiver_rows(
            call,
            inner,
            self.owned.borrow_results().call_uses(),
            self.owned.receiver_facts(),
        )?;
        let source = usage.source_loan();
        if usage.expression() != inner
            || usage.call() != call
            || usage.argument() != inner
            || usage.parent().is_some()
            || usage.end_point() != UnitDropPoint::CallReturn(call)
            || source.call() != inner
            || source.argument() != map.receiver()
            || receiver.ty() != map.value_type()
            || map.receiver().source_unit() != self.source_unit
            || map.key().source_unit() != self.source_unit
            || fact.call() != call
            || fact.source() != receiver.origin()
            || fact.is_receiver_reservation()
            || fact.activation_point().is_some()
            || fact.kind() != UnitReceiverOwnershipKind::SharedLoan
            || fact.receiver_type() != receiver.ty()
        {
            return None;
        }
        let UnitLoanTarget::Place(place) = usage.origin() else {
            return None;
        };
        if !place.is_root()
            || place.root().source_unit() != self.source_unit
            || fact.target() != &UnitReceiverOwnershipTarget::Place(place.clone())
        {
            return None;
        }
        let node = self
            .parsed
            .ast()
            .expressions()
            .get(map.receiver().expression())
            .ok()?;
        let root = place.root();
        if !matches!(node.payload(), Expression::Name)
            || self
                .references
                .get(&(node.span().start(), node.span().end()))
                != Some(&root)
            || !self
                .parameters
                .iter()
                .zip(&self.modes)
                .any(|(parameter, mode)| *parameter == root && *mode == ParameterMode::Inout)
        {
            return None;
        }
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = typed.types().get(map.value_type())?
        else {
            return None;
        };
        if !arguments.is_empty()
            || typed.copyability(map.value_type()) != Copyability::MoveOnly
            || !typed
                .signatures()
                .declaration(*declaration)
                .and_then(|signature| signature.nominal())
                .is_some_and(|nominal| {
                    matches!(
                        nominal.kind(),
                        lang_frontend::type_checking::NominalKind::Class
                            | lang_frontend::type_checking::NominalKind::ValueClass
                    )
                })
        {
            return None;
        }
        let map_ty = typed.expression_type(map.receiver())?;
        if !matches!(typed.types().get(map_ty), Some(UnitTypeKind::Intrinsic { constructor: IntrinsicTypeConstructor::MutableMap, arguments }) if arguments.as_slice() == [map.key_type(), map.value_type()])
        {
            return None;
        }
        let expressions = self.parsed.ast().expressions();
        let inner_node = expressions.get(inner.expression()).ok()?;
        let outer_node = expressions.get(call.expression()).ok()?;
        let key_node = expressions.get(map.key().expression()).ok()?;
        let Expression::Call {
            callee, arguments, ..
        } = inner_node.payload()
        else {
            return None;
        };
        let Expression::Member {
            receiver: map_receiver,
            safe: false,
            ..
        } = expressions.get(*callee).ok()?.payload()
        else {
            return None;
        };
        if *map_receiver != map.receiver().expression()
            || arguments.len() != 1
            || arguments[0].value != map.key().expression()
            || arguments[0].mode_marker.is_some()
            || arguments[0].named_prefix.is_some()
            || typed.expression_type(inner) != Some(map.value_type())
            || typed.expression_type(map.key()) != Some(map.key_type())
            || typed.expression_falls_through(inner) != Some(true)
            || typed.expression_falls_through(call) != Some(true)
            || key_node.span().source_id() != self.parsed.source_id()
            || [node.span(), inner_node.span(), outer_node.span()]
                .iter()
                .any(|span| span.source_id() != self.parsed.source_id())
            || !self.owned.call_site_was_entered(inner)
            || !self.owned.call_site_was_entered(call)
            || self.owned.call_may_dispatch(inner) != Some(true)
            || self.owned.call_may_dispatch(call) != Some(true)
            || !self.owned.call_argument_completed(map.key())
        {
            return None;
        }
        let loan = index.exact_call_loan(inner, map.receiver(), self.owned.loans())?;
        if loan.call() != inner
            || loan.argument() != map.receiver()
            || loan.kind() != LoanKind::Shared
            || loan.target() != usage.origin()
            || loan.begin_span() != node.span()
            || loan.end_span() != inner_node.span()
            || fact.begin_span() != inner_node.span()
            || fact.end_span() != outer_node.span()
        {
            return None;
        }
        let propagation =
            index.map_receiver_propagation(call, self.parsed, self.source_unit, typed)?;
        let propagated = typed.result_propagation(propagation)?;
        if propagated.operand() != call
            || propagated.operand_carrier() != outer.return_type()
            || typed.types().get(propagated.success_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
        {
            return None;
        }
        let site = self.source_plan.call_site(self.source_token, call)?;
        if site.dispatch_key().is_none() || !site.delegation().is_empty() {
            return None;
        }
        let independent_name = |id: UnitExpressionId| {
            if id.source_unit() != self.source_unit {
                return false;
            }
            let Ok(node) = self.parsed.ast().expressions().get(id.expression()) else {
                return false;
            };
            matches!(node.payload(), Expression::Name)
                && self
                    .references
                    .get(&(node.span().start(), node.span().end()))
                    .is_some_and(|symbol| *symbol != root)
        };
        if !independent_name(map.key()) {
            return None;
        }
        let node = self
            .parsed
            .ast()
            .expressions()
            .get(call.expression())
            .ok()?;
        let Expression::Call {
            callee, arguments, ..
        } = node.payload()
        else {
            return None;
        };
        let Expression::Member {
            receiver: member_receiver,
            safe: false,
            ..
        } = expressions.get(*callee).ok()?.payload()
        else {
            return None;
        };
        if *member_receiver != inner.expression()
            || arguments.len() != outer.arguments().len()
            || !arguments.iter().enumerate().all(|(ordinal, argument)| {
                let id = UnitExpressionId::new(self.source_unit, argument.value);
                argument.named_prefix.is_none()
                    && argument.mode_marker.is_none()
                    && independent_name(id)
                    && self.owned.call_argument_completed(id)
                    && outer.arguments().iter().any(|parameter| {
                        parameter.argument_index() == ordinal
                            && !parameter.crosses_thread()
                            && typed.expression_type(id) == Some(parameter.parameter_type())
                            && (parameter.mode() == ParameterMode::Borrow
                                || (parameter.mode() == ParameterMode::Value
                                    && typed.copyability(parameter.parameter_type())
                                        == Copyability::Copyable))
                    })
            })
        {
            return None;
        }
        Some(MapReceiverResult {
            inner,
            map,
            source,
            receiver: fact.clone(),
        })
    }
}
