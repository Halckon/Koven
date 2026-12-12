//! Closed scalar forwarding from an imported shared resource-class loan.
use super::{Checker, RefineBody};
use lang_frontend::{
    ownership_checking::{
        OwnershipBindingKind, UnitDropPoint, UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget,
    },
    parser::Expression,
    type_checking::{
        CallableResultSource, ExpressionCategory, ParameterMode, UnitCallReceiverOrigin,
        UnitCallTarget, UnitCallableTarget, UnitTypeKind,
    },
};

impl Checker<'_, '_> {
    /// The existing call builder forwards the entry loan itself; nothing is
    /// released here. Route only after ordinary signature/body/drop admission.
    pub(super) fn imported_resource_receiver_route(&self) -> Option<()> {
        let inputs = self.inputs;
        let RefineBody::Expression(expression) = inputs.body else {
            return None;
        };
        let [root] = inputs.parameters.as_slice() else {
            return None;
        };
        if inputs.function_item.is_none()
            || inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || !inputs.substitutions.is_empty()
            || inputs.modes.as_slice() != [ParameterMode::Borrow]
            || !self.scalar(inputs.return_type)
        {
            return None;
        }
        let index = inputs.single_receiver_facts?;
        let ty = self.symbol_type(*root)?;
        if !self.class(ty)
            || !matches!(self.kind(ty), Some(UnitTypeKind::Nominal { arguments, .. }) if arguments.is_empty())
            || inputs.typed.is_resource_type(ty) != Some(true)
            || index.binding(inputs.owned, *root)?.kind() != OwnershipBindingKind::Shared
        {
            return None;
        }
        let nodes = inputs.parsed.ast().expressions();
        let call_node = nodes.get(expression).ok()?;
        let Expression::Call {
            callee, arguments, ..
        } = call_node.payload()
        else {
            return None;
        };
        let Expression::Member {
            receiver: source,
            safe: false,
            ..
        } = nodes.get(*callee).ok()?.payload()
        else {
            return None;
        };
        let source_node = nodes.get(*source).ok()?;
        let source_id = self.id(*source);
        let call_id = self.id(expression);
        let call = inputs.typed.call(call_id)?;
        let receiver = call.receiver()?;
        let UnitCallTarget::Symbol(member) = call.target() else {
            return None;
        };
        let site = inputs.source_plan.call_site(inputs.source_token, call_id)?;
        let dispatch = site.dispatch_key()?;
        if !matches!(source_node.payload(), Expression::Name)
            || self.reference(*source) != Some(*root)
            || inputs.typed.expression_type(source_id) != Some(receiver.ty())
            || !arguments.is_empty()
            || !call.arguments().is_empty()
            || call.expression() != call_id
            || !call.instance().type_arguments().is_empty()
            || call.aborts()
            || call.result_source() != CallableResultSource::Owned
            || self.c(call.return_type()) != inputs.return_type
            || self.expression_type(expression) != Some(inputs.return_type)
            || receiver.mode() != ParameterMode::Borrow
            || receiver.category() != ExpressionCategory::Place
            || receiver.origin() != UnitCallReceiverOrigin::Expression(source_id)
            || receiver.is_qualified_super()
            || self.c(receiver.ty()) != ty
            || dispatch.target() != UnitCallableTarget::Symbol(member)
            || !inputs.function_ids.contains_key(dispatch)
            || !site.delegation().is_empty()
            || inputs.owned.call_may_dispatch(call_id) != Some(true)
        {
            return None;
        }
        let fact = index.receiver(inputs.owned, call_id)?;
        let end = index.unique_call_return_end(inputs.owned, call_id)?;
        (fact.call() == call_id
            && fact.kind() == UnitReceiverOwnershipKind::SharedLoan
            && fact.source() == receiver.origin()
            && fact.receiver_type() == receiver.ty()
            && !fact.is_receiver_reservation()
            && fact.activation_point().is_none()
            && matches!(fact.target(), UnitReceiverOwnershipTarget::Place(place)
                if place.is_root() && place.root() == *root)
            && fact.begin_span() == source_node.span()
            && fact.end_span() == call_node.span()
            && end.receiver() == fact
            && end.point() == UnitDropPoint::CallReturn(call_id))
        .then_some(())
    }
}
