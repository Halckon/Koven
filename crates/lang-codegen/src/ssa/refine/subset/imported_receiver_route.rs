//! An imported shared parameter can forward its entry loan without taking ownership.
mod int_return;
use super::{Checker, RefineBody};
use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::{
        LoanKind, OwnershipBindingKind, UnitDropPoint, UnitDropTarget, UnitLoanTarget,
        UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget,
    },
    parser::{CallArgument, Expression, IntegerLiteralKind, Item, LiteralKind, Statement},
    type_checking::{
        BuiltinType, CallableResultSource, Copyability, ExpressionCategory, ParameterMode,
        UnitCallArgumentDescriptor, UnitCallReceiverOrigin, UnitCallTarget, UnitCallableTarget,
        UnitConstructionTarget, UnitExpressionId, UnitTypeKind,
    },
};

impl Checker<'_, '_> {
    /// This is an entry-loan forwarding route, not eligible for the owned receiver receipt.
    pub(super) fn imported_receiver_route(&self) -> Option<()> {
        if matches!(self.inputs.body, RefineBody::Expression(_)) {
            return self.imported_receiver_int_return();
        }
        let inputs = self.inputs;
        if inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || !inputs.substitutions.is_empty()
            || !self.unit(inputs.return_type)
            || !matches!(
                inputs.modes.as_slice(),
                [ParameterMode::Borrow] | [ParameterMode::Borrow, ParameterMode::Borrow]
            )
            || inputs.modes.len() != inputs.parameters.len()
        {
            return None;
        }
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
        if !type_parameters.is_empty()
            || parameters.len() != inputs.parameters.len()
            || parameters
                .iter()
                .any(|parameter| parameter.mode_marker.is_some())
        {
            return None;
        }
        let RefineBody::Block(body) = inputs.body else {
            return None;
        };
        let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
            return None;
        };
        if elements.is_empty() {
            return None;
        }
        let mut entry_roots = [None; 2];
        for (&symbol, slot) in inputs.parameters.iter().zip(&mut entry_roots) {
            let ty = self.symbol_type(symbol)?;
            if !self.class(ty)
                || !matches!(self.kind(ty), Some(UnitTypeKind::Nominal { arguments, .. }) if arguments.is_empty())
                || self.copyability_of(ty) != Copyability::MoveOnly
                || inputs.typed.is_resource_type(ty) != Some(false)
                || !inputs.single_receiver_facts.map_or_else(
                    || {
                        inputs.owned.bindings().iter().any(|binding| {
                            binding.symbol() == symbol
                                && binding.kind() == OwnershipBindingKind::Shared
                        })
                    },
                    |index| {
                        index
                            .binding(inputs.owned, symbol)
                            .is_some_and(|binding| binding.kind() == OwnershipBindingKind::Shared)
                    },
                )
            {
                return None;
            }
            *slot = Some((symbol, ty));
        }
        // Prove each ordered use of the imported loan independently. An exact
        // scalar operand cannot introduce a loan or a cleanup across call sites.
        let mut previous = None;
        let mut used_roots = [false; 2];
        let mut operand_sites = [None::<bool>; 2];
        let mut saw_named_int = false;
        let mut saw_complex_operands = false;
        for statement in elements {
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
            if !matches!(root_node.payload(), Expression::Name) {
                return None;
            }
            let symbol = self.reference(*root)?;
            let (slot, ty) = entry_roots.iter().enumerate().find_map(|(slot, root)| {
                root.filter(|(candidate, _)| *candidate == symbol)
                    .map(|(_, ty)| (slot, ty))
            })?;
            let id = self.id(*expression);
            let root_id = self.id(*root);
            let call = inputs.typed.call(id)?;
            let receiver = call.receiver()?;
            let UnitCallTarget::Symbol(member) = call.target() else {
                return None;
            };
            match (arguments.as_slice(), call.arguments()) {
                ([], []) => {}
                ([argument], [mapped]) => {
                    let named = argument.named_prefix.is_some();
                    if !self.imported_receiver_mapped_int(argument, mapped, false)
                        || mapped.argument_index() != 0
                        || mapped.parameter_index() != 0
                    {
                        return None;
                    }
                    let literal = matches!(
                        ast.expressions().get(argument.value).ok()?.payload(),
                        Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed))
                    );
                    // One named literal in the sequence is supported only at a
                    // checked single lexical/formal slot, after actual operand
                    // completion and with a real dispatch. Its label cannot
                    // reorder evaluation or change the mapped Value parameter.
                    if named
                        && (saw_named_int
                            || saw_complex_operands
                            || !literal
                            || !inputs
                                .owned
                                .call_argument_completed(self.id(argument.value))
                            || inputs.owned.call_may_dispatch(id) != Some(true))
                    {
                        return None;
                    }
                    if saw_named_int && !literal {
                        return None;
                    }
                    saw_named_int |= named;
                    saw_complex_operands |= !literal;
                    if inputs.parameters.len() == 2 {
                        // Distinct literal Value sites may forward the same imported
                        // Shared entry loan in order. Complex operands remain limited
                        // to a single site; repeated sites need actual completion.
                        if operand_sites[slot].is_some_and(|previous| !previous || !literal)
                            || operand_sites[1 - slot].is_some_and(|previous| !previous || !literal)
                            || (operand_sites[slot].is_some()
                                && (!inputs
                                    .owned
                                    .call_argument_completed(self.id(argument.value))
                                    || inputs.owned.call_may_dispatch(id) != Some(true)))
                        {
                            return None;
                        }
                        operand_sites[slot] = Some(literal);
                    }
                }
                (raw @ [_, _], mappings @ [_, _])
                    if inputs.parameters.len() == 1
                        && !saw_named_int
                        && inputs.owned.call_may_dispatch(id) == Some(true)
                        && self.imported_receiver_scalar_pair(raw, mappings) =>
                {
                    saw_complex_operands = true;
                }
                _ => return None,
            }
            if call.aborts()
                || !call.instance().type_arguments().is_empty()
                || call.result_source() != CallableResultSource::Owned
                || !(self.kind(self.c(call.return_type()))
                    == Some(&UnitTypeKind::Builtin(BuiltinType::Int))
                    || (arguments.is_empty() && self.unit(call.return_type())))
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
                && place.root() == symbol
                && fact.begin_span() == root_node.span()
                && fact.end_span() == call_node.span())
            {
                return None;
            }
            previous = Some((id, call_node.span().end()));
            used_roots[slot] = true;
        }
        used_roots[..inputs.parameters.len()]
            .iter()
            .all(|used| *used)
            .then_some(())
    }

    fn imported_receiver_mapped_int(
        &self,
        argument: &CallArgument,
        mapped: &UnitCallArgumentDescriptor,
        allow_single_input_producer: bool,
    ) -> bool {
        argument.mode_marker.is_none()
            && self.imported_receiver_int_operand(argument.value, allow_single_input_producer)
            && mapped.mode() == ParameterMode::Value
            && !mapped.crosses_thread()
            && self.kind(self.c(mapped.parameter_type()))
                == Some(&UnitTypeKind::Builtin(BuiltinType::Int))
            && self.inputs.typed.expression_type(self.id(argument.value))
                == Some(mapped.parameter_type())
    }

    fn imported_receiver_scalar_pair(
        &self,
        raw: &[CallArgument],
        mappings: &[UnitCallArgumentDescriptor],
    ) -> bool {
        // Treat lexical and ABI identity separately. Do not rely on descriptor
        // row order or the argument names; lower_call already sorts lexical
        // indices and writes their resulting values to the checked ABI slots.
        let mut lexical = [false; 2];
        let mut formal = [false; 2];
        for mapping in mappings {
            let index = mapping.argument_index();
            let (Some(argument), Some(seen_argument), Some(seen_formal)) = (
                raw.get(index),
                lexical.get_mut(index),
                formal.get_mut(mapping.parameter_index()),
            ) else {
                return false;
            };
            if std::mem::replace(seen_argument, true)
                || std::mem::replace(seen_formal, true)
                || !self
                    .inputs
                    .owned
                    .call_argument_completed(self.id(argument.value))
                || !self.imported_receiver_mapped_int(argument, mapping, true)
            {
                return false;
            }
        }
        lexical == [true; 2] && formal == [true; 2]
    }

    fn imported_receiver_int_operand(
        &self,
        value: ExpressionId,
        allow_single_input_producer: bool,
    ) -> bool {
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        let Ok(node) = ast.expressions().get(value) else {
            return false;
        };
        match node.payload() {
            Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed)) => true,
            Expression::Call {
                callee, arguments, ..
            } => {
                // Ordinary lowering completes this call and its source-qualified
                // CallReturn actions before exposing the returned Int to the next operand.
                let id = self.id(value);
                ast.expressions()
                    .get(*callee)
                    .is_ok_and(|callee| matches!(callee.payload(), Expression::Name))
                    && inputs.owned.call_may_dispatch(id) == Some(true)
                    && inputs.owned.call_argument_completed(id)
                    && inputs.typed.call(id).is_some_and(|producer| {
                        let UnitCallTarget::Declaration(declaration) = producer.target() else {
                            return false;
                        };
                        producer.receiver().is_none()
                            && match (arguments.as_slice(), producer.arguments()) {
                                ([], []) => true,
                                ([argument], [mapping]) if allow_single_input_producer => {
                                    self.imported_int_producer_literal(argument, mapping)
                                        || self
                                            .imported_int_producer_temporary(id, argument, mapping)
                                            .is_some()
                                }
                                _ => false,
                            }
                            && !producer.aborts()
                            && !producer.prints_line()
                            && producer.text_primitive().is_none()
                            && producer.instance().type_arguments().is_empty()
                            && producer.result_source() == CallableResultSource::Owned
                            && self.kind(self.c(producer.return_type()))
                                == Some(&UnitTypeKind::Builtin(BuiltinType::Int))
                            && inputs
                                .source_plan
                                .call_site(inputs.source_token, id)
                                .is_some_and(|site| {
                                    site.delegation().is_empty()
                                        && site.dispatch_key().is_some_and(|key| {
                                            key.target()
                                                == UnitCallableTarget::Declaration(declaration)
                                                && !key.is_specialized()
                                                && inputs.function_ids.contains_key(key)
                                        })
                                })
                    })
            }
            _ => false,
        }
    }

    fn imported_int_producer_literal(
        &self,
        argument: &CallArgument,
        mapping: &UnitCallArgumentDescriptor,
    ) -> bool {
        let inputs = self.inputs;
        let source = self.id(argument.value);
        // Only a completed, positionally mapped scalar literal can use
        // this branch. The enclosing producer still needs the exact typed
        // declaration, ordinary dispatch and a completed owned Int result.
        argument.named_prefix.is_none()
            && argument.mode_marker.is_none()
            && mapping.argument_index() == 0
            && mapping.parameter_index() == 0
            && mapping.mode() == ParameterMode::Value
            && mapping.category() == ExpressionCategory::Temporary
            && !mapping.crosses_thread()
            && inputs.typed.expression_category(source) == Some(ExpressionCategory::Temporary)
            && inputs.typed.expression_type(source) == Some(mapping.parameter_type())
            && self.kind(self.c(mapping.parameter_type()))
                == Some(&UnitTypeKind::Builtin(BuiltinType::Int))
            && inputs.owned.call_argument_completed(source)
            && inputs
                .parsed
                .ast()
                .expressions()
                .get(argument.value)
                .is_ok_and(|node| {
                    matches!(
                        node.payload(),
                        Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed))
                    )
                })
    }

    fn imported_int_producer_temporary(
        &self,
        producer: UnitExpressionId,
        argument: &CallArgument,
        mapping: &UnitCallArgumentDescriptor,
    ) -> Option<()> {
        let inputs = self.inputs;
        let source = self.id(argument.value);
        let source_node = inputs.parsed.ast().expressions().get(argument.value).ok()?;
        let Expression::Call { arguments, .. } = source_node.payload() else {
            return None;
        };
        let ty = self.c(mapping.parameter_type());
        let construction = inputs.typed.construction(source)?;
        if !arguments.is_empty()
            || argument.named_prefix.is_some()
            || argument.mode_marker.is_some()
            || mapping.argument_index() != 0
            || mapping.parameter_index() != 0
            || mapping.mode() != ParameterMode::Borrow
            || mapping.category() != ExpressionCategory::Temporary
            || mapping.crosses_thread()
            || inputs.typed.expression_category(source) != Some(ExpressionCategory::Temporary)
            || !inputs.owned.call_argument_completed(source)
            || !construction.arguments().is_empty()
            || !matches!(construction.target(), UnitConstructionTarget::Nominal(_))
            || self.c(construction.result_type()) != ty
            || inputs.typed.expression_type(source) != Some(construction.result_type())
            || !self.class(ty)
            || !matches!(self.kind(ty), Some(UnitTypeKind::Nominal { arguments, .. }) if arguments.is_empty())
            || self.class_has_deinit(ty)
            || inputs.typed.is_resource_type(ty) != Some(false)
        {
            return None;
        }

        // The existing indexed ownership products authorize a single shared
        // child loan, its end, and then exactly that temporary's drop. There
        // is no action of this producer to carry over to the next lexical operand.
        let index = inputs.drop_index?;
        let loan = index.exact_call_loan(producer, source, inputs.owned.loans())?;
        let point = UnitDropPoint::CallReturn(producer);
        if loan.kind() != LoanKind::Shared
            || loan.target() != &UnitLoanTarget::Temporary(source)
            || loan.begin_span() != source_node.span()
        {
            return None;
        }
        let ends = inputs.owned.direct_call_loan_ends();
        let [end] = index.direct_call_end_rows(point, ends) else {
            return None;
        };
        let end = ends.get(*end)?;
        if end.point() != point
            || end.loan() != loan
            || end.preceding_drops() != 0
            || end.preceding_call_loan_ends() != 0
        {
            return None;
        }
        let drops = inputs.owned.drops();
        let [drop] = index.emission_rows(point, drops) else {
            return None;
        };
        let drop = drops.get(*drop)?;
        (drop.point() == point
            && drop.target() == UnitDropTarget::Temporary(source)
            && !drop.is_conditional_temporary())
        .then_some(())
    }
}
