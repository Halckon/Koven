//! An imported shared parameter can forward its entry loan without taking ownership.
use super::{Checker, RefineBody};
use lang_frontend::{
    ownership_checking::{
        OwnershipBindingKind, UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget,
    },
    parser::{Expression, IntegerLiteralKind, Item, LiteralKind, Statement},
    type_checking::{
        BuiltinType, CallableResultSource, Copyability, ExpressionCategory, ParameterMode,
        UnitCallReceiverOrigin, UnitCallTarget, UnitCallableTarget, UnitTypeKind,
    },
};

impl Checker<'_, '_> {
    /// This is an entry-loan forwarding route, not eligible for the owned receiver receipt.
    pub(super) fn imported_receiver_route(&self) -> Option<()> {
        let inputs = self.inputs;
        if inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || !inputs.substitutions.is_empty()
            || !self.unit(inputs.return_type)
            || inputs.modes.as_slice() != [ParameterMode::Borrow]
        {
            return None;
        }
        let [symbol] = inputs.parameters.as_slice() else {
            return None;
        };
        let ast = inputs.parsed.ast();
        let Item::Function {
            parameters,
            type_parameters,
            extension_receiver: None,
            ..
        } = ast.items().get(inputs.function_item?).ok()?.payload()
        else {
            return None;
        };
        let [parameter] = parameters.as_slice() else {
            return None;
        };
        if !type_parameters.is_empty() || parameter.mode_marker.is_some() {
            return None;
        }
        let RefineBody::Block(body) = inputs.body else {
            return None;
        };
        let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
            return None;
        };
        if !(1..=2).contains(&elements.len()) {
            return None;
        }
        let ty = self.symbol_type(*symbol)?;
        if !self.class(ty)
            || !matches!(self.kind(ty), Some(UnitTypeKind::Nominal { arguments, .. }) if arguments.is_empty())
            || self.copyability_of(ty) != Copyability::MoveOnly
            || inputs.typed.is_resource_type(ty) != Some(false)
            || !inputs.single_receiver_facts.map_or_else(
                || {
                    inputs.owned.bindings().iter().any(|binding| {
                        binding.symbol() == *symbol
                            && binding.kind() == OwnershipBindingKind::Shared
                    })
                },
                |index| {
                    index
                        .binding(inputs.owned, *symbol)
                        .is_some_and(|binding| binding.kind() == OwnershipBindingKind::Shared)
                },
            )
        {
            return None;
        }
        // Each call independently proves its own direct dispatch on the same borrowed root.
        // The imported entry loan, not a fresh locally owned loan, serves both calls.
        let mut previous = None;
        let mut scalar_target = None;
        for (ordinal, statement) in elements.iter().enumerate() {
            let Statement::Expression { expression } =
                ast.statements().get(*statement).ok()?.payload()
            else {
                return None;
            };
            let call_node = ast.expressions().get(*expression).ok()?;
            let Expression::Call {
                callee, arguments, ..
            } = call_node.payload()
            else {
                return None;
            };
            let Expression::Member {
                receiver: root,
                safe: false,
                ..
            } = ast.expressions().get(*callee).ok()?.payload()
            else {
                return None;
            };
            let root_node = ast.expressions().get(*root).ok()?;
            if !matches!(root_node.payload(), Expression::Name)
                || self.reference(*root) != Some(*symbol)
            {
                return None;
            }
            let id = self.id(*expression);
            let root_id = self.id(*root);
            let call = inputs.typed.call(id)?;
            let receiver = call.receiver()?;
            let UnitCallTarget::Symbol(member) = call.target() else {
                return None;
            };
            match (arguments.as_slice(), call.arguments()) {
                ([], []) if scalar_target != Some(member) => {}
                // A second scalar must follow a proved scalar call to a distinct method.
                // Do not admit the reverse of the existing scalar-then-no-argument route.
                ([argument], [mapped])
                    if elements.len() == 2
                        && (ordinal == 0 || scalar_target.is_some_and(|first| first != member)) =>
                {
                    if argument.mode_marker.is_some()
                        || argument.named_prefix.is_some()
                        || !matches!(
                            ast.expressions().get(argument.value).ok()?.payload(),
                            Expression::Literal(LiteralKind::Integer(
                                IntegerLiteralKind::Unsuffixed
                            ))
                        )
                        || mapped.argument_index() != 0
                        || mapped.parameter_index() != 0
                        || mapped.mode() != ParameterMode::Value
                        || mapped.crosses_thread()
                        || self.kind(self.c(mapped.parameter_type()))
                            != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
                        || inputs.typed.expression_type(self.id(argument.value))
                            != Some(mapped.parameter_type())
                    {
                        return None;
                    }
                    scalar_target = Some(member);
                }
                _ => return None,
            }
            if call.aborts()
                || !call.instance().type_arguments().is_empty()
                || call.result_source() != CallableResultSource::Owned
                || self.kind(self.c(call.return_type()))
                    != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
                || receiver.mode() != ParameterMode::Borrow
                || receiver.category() != ExpressionCategory::Place
                || receiver.origin() != UnitCallReceiverOrigin::Expression(root_id)
                || self.c(receiver.ty()) != ty
                || inputs.typed.expression_type(root_id) != Some(receiver.ty())
            {
                return None;
            }
            let site = inputs.source_plan.call_site(inputs.source_token, id)?;
            let dispatch = site.dispatch_key()?;
            if dispatch.target() != UnitCallableTarget::Symbol(member)
                || !inputs.function_ids.contains_key(dispatch)
                || !site.delegation().is_empty()
                || previous
                    .is_some_and(|(earlier, end)| earlier == id || end > call_node.span().start())
            {
                return None;
            }
            let fact = inputs.single_receiver_facts.map_or_else(
                || inputs.owned.receiver_fact(id),
                |index| index.receiver(inputs.owned, id),
            )?;
            let UnitReceiverOwnershipTarget::Place(place) = fact.target() else {
                return None;
            };
            if !(fact.call() == id
                && fact.kind() == UnitReceiverOwnershipKind::SharedLoan
                && fact.source() == receiver.origin()
                && fact.receiver_type() == receiver.ty()
                && !fact.is_receiver_reservation()
                && fact.activation_point().is_none()
                && place.is_root()
                && place.root() == *symbol
                && fact.begin_span() == root_node.span()
                && fact.end_span() == call_node.span())
            {
                return None;
            }
            previous = Some((id, call_node.span().end()));
        }
        Some(())
    }
}
