//! Narrow Refine admission for a verified normal temporary String print.
use super::*;
use lang_frontend::{
    ownership_checking::{UnitDropPoint, UnitDropTarget, UnitLoanTarget},
    type_checking::{BuiltinType, CallableResultSource, ExpressionCategory},
};

impl Checker<'_, '_> {
    pub(super) fn checked_owned_string_print(
        &self,
        call: UnitExpressionId,
        argument: UnitExpressionId,
    ) -> bool {
        let inputs = self.inputs;
        let typed = inputs.typed;
        let (Some(consumer), Some(producer), Some(string), Some(unit)) = (
            typed.call(call),
            typed.call(argument),
            typed.types().builtin(BuiltinType::String),
            typed.types().builtin(BuiltinType::Unit),
        ) else {
            return false;
        };
        if call.source_unit() != inputs.source_unit
            || argument.source_unit() != inputs.source_unit
            || !matches!(consumer.target(), UnitCallTarget::External(_))
            || !consumer.prints_line()
            || consumer.aborts()
            || consumer.receiver().is_some()
            || consumer.return_type() != unit
            || consumer.result_source() != CallableResultSource::Owned
            || !matches!(consumer.arguments(), [parameter] if parameter.mode() == ParameterMode::Borrow
                && parameter.parameter_type() == string && parameter.argument_index() == 0
                && parameter.parameter_index() == 0)
            || !matches!(
                producer.target(),
                UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
            )
            || (producer.receiver().is_some()
                && self
                    .checked_named_receiver_owned_result(argument, producer)
                    .is_none()
                && self
                    .checked_imported_static_receiver_owned_result(argument, producer)
                    .is_none())
            || producer.aborts()
            || producer.result_source() != CallableResultSource::Owned
            || producer.return_type() != string
            || typed.expression_type(argument) != Some(string)
            || typed.expression_category(argument) != Some(ExpressionCategory::Temporary)
            || !inputs.owned.call_argument_completed(argument)
            || ![call, argument].into_iter().all(|expr| {
                inputs.owned.call_site_was_entered(expr)
                    && inputs.owned.call_may_dispatch(expr) == Some(true)
            })
        {
            return false;
        }
        inputs.closed_shared_temporary_argument(call, argument)
    }

    /// The generic source still names an interface requirement. Only its existing
    /// concrete, nondelegated override may reuse the imported root's Shared ABI.
    fn checked_imported_static_receiver_owned_result(
        &self,
        call: UnitExpressionId,
        producer: &lang_frontend::type_checking::UnitCallDescriptor,
    ) -> Option<()> {
        use lang_frontend::{
            ownership_checking::{
                OwnershipBindingKind, UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget,
            },
            parser::Expression,
            type_checking::{
                NominalKind, UnitCallReceiverOrigin, UnitCallableTarget, UnitTypeKind,
            },
        };
        let inputs = self.inputs;
        let [root] = inputs.parameters.as_slice() else {
            return None;
        };
        let receiver = producer.receiver()?;
        let UnitCallReceiverOrigin::Expression(source) = receiver.origin() else {
            return None;
        };
        let UnitCallTarget::Symbol(requirement) = producer.target() else {
            return None;
        };
        let typed = inputs.typed;
        let UnitTypeKind::TypeParameter(parameter) = typed.types().get(receiver.ty())? else {
            return None;
        };
        let concrete = *inputs.substitutions.get(parameter)?;
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = typed.types().get(concrete)?
        else {
            return None;
        };
        if !arguments.is_empty()
            || inputs.substitutions.len() != 1
            || inputs.function_item.is_none()
            || inputs.static_self.is_some()
            || inputs.receiver.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || inputs.modes.as_slice() != [ParameterMode::Borrow]
            || inputs.owned.binding_kind(*root) != Some(OwnershipBindingKind::Shared)
            || typed.symbol_type(*root) != Some(receiver.ty())
            || self.symbol_type(*root) != Some(concrete)
            || source.source_unit() != inputs.source_unit
            || !matches!(
                inputs
                    .parsed
                    .ast()
                    .expressions()
                    .get(source.expression())
                    .ok()?
                    .payload(),
                Expression::Name
            )
            || self.reference(source.expression()) != Some(*root)
            || receiver.mode() != ParameterMode::Borrow
            || receiver.is_qualified_super()
            || !producer.arguments().is_empty()
            || !producer.instance().type_arguments().is_empty()
            || !self.closed_nonresource_class(concrete)
            || typed.expression_falls_through(call) != Some(true)
            || !inputs.owned.call_site_was_entered(call)
            || inputs.owned.call_may_dispatch(call) != Some(true)
        {
            return None;
        }
        let nominal = typed.signatures().declaration(*declaration)?.nominal()?;
        let requirement = UnitCallableTarget::Symbol(requirement);
        let mut overrides = nominal
            .static_dispatch_overrides()
            .iter()
            .filter(|row| row.requirement() == requirement);
        let implementation = overrides.next()?;
        let UnitTypeKind::Nominal {
            declaration: interface,
            arguments,
        } = typed.types().get(implementation.requirement_owner())?
        else {
            return None;
        };
        if overrides.next().is_some()
            || !arguments.is_empty()
            || typed
                .signatures()
                .declaration(*interface)?
                .nominal()?
                .kind()
                != NominalKind::Interface
            || implementation.implementation_owner() != concrete
            || !nominal.members().iter().any(|callable| {
                callable.target() == implementation.implementation() && callable.has_body()
            })
        {
            return None;
        }
        let site = inputs.source_plan.call_site(inputs.source_token, call)?;
        let key = site.dispatch_key()?;
        if !site.delegation().is_empty()
            || key.is_specialized()
            || key.target() != implementation.implementation()
            || !inputs.function_ids.contains_key(key)
        {
            return None;
        }
        let index = inputs.single_receiver_facts?;
        let fact = index.receiver(inputs.owned, call)?;
        let end = index.unique_call_return_end(inputs.owned, call)?;
        let point = UnitDropPoint::CallReturn(call);
        let index = inputs.drop_index?;
        (fact.source() == receiver.origin()
            && fact.receiver_type() == receiver.ty()
            && fact.kind() == UnitReceiverOwnershipKind::SharedLoan
            && matches!(fact.target(), UnitReceiverOwnershipTarget::Place(place)
                if place.is_root() && place.root() == *root)
            && !fact.is_receiver_reservation()
            && fact.activation_point().is_none()
            && end.point() == point
            && end.receiver() == fact
            && index.call_loan_count(call, inputs.owned.loans()) == 0
            && index.direct_call_end_count(call, inputs.owned.direct_call_loan_ends()) == 0
            && [point, UnitDropPoint::AfterExpression(call)]
                .into_iter()
                .all(|point| index.emission_rows(point, inputs.owned.drops()).is_empty()))
        .then_some(())
    }

    /// Validate normal last use of a named class receiver independently of
    /// the separately owned result consumed by the surrounding expression.
    pub(in crate::ssa::refine::subset) fn checked_named_receiver_owned_result(
        &self,
        call: UnitExpressionId,
        producer: &lang_frontend::type_checking::UnitCallDescriptor,
    ) -> Option<(
        lang_frontend::name_resolution::UnitSymbolId,
        lang_frontend::source::Span,
        UnitTypeId,
    )> {
        use lang_frontend::{
            name_resolution::SymbolKind,
            ownership_checking::{UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget},
            parser::Expression,
            type_checking::{UnitCallReceiverOrigin, UnitCallableTarget},
        };
        let inputs = self.inputs;
        let receiver = producer.receiver()?;
        let UnitCallReceiverOrigin::Expression(origin) = receiver.origin() else {
            return None;
        };
        let UnitCallTarget::Symbol(method) = producer.target() else {
            return None;
        };
        let index = inputs.single_receiver_facts?;
        let actual = index.receiver(inputs.owned, call)?;
        let end = index.unique_call_return_end(inputs.owned, call)?;
        let UnitReceiverOwnershipTarget::Place(place) = actual.target() else {
            return None;
        };
        let symbol = place.root();
        let owner = self.c(receiver.ty());
        let declared = inputs
            .names
            .names()
            .source_units()
            .get(symbol.source_unit().index())?
            .resolution()
            .symbols()
            .get(symbol.symbol().index())?;
        let point = UnitDropPoint::CallReturn(call);
        let site = inputs.source_plan.call_site(inputs.source_token, call)?;
        let key = site.dispatch_key()?;
        if origin.source_unit() != inputs.source_unit
            || receiver.mode() != ParameterMode::Borrow
            || receiver.is_qualified_super()
            || !producer.arguments().is_empty()
            || !producer.instance().type_arguments().is_empty()
            || !self.closed_nonresource_class(owner)
            || !place.is_root()
            || self.reference(origin.expression()) != Some(symbol)
            || self.symbol_type(symbol) != Some(owner)
            || !matches!(
                inputs
                    .parsed
                    .ast()
                    .expressions()
                    .get(origin.expression())
                    .ok()?
                    .payload(),
                Expression::Name
            )
            || declared.kind() != SymbolKind::Variable
            || producer.result_source() != CallableResultSource::Owned
            || producer.aborts()
            || !inputs.owned.call_site_was_entered(call)
            || inputs.owned.call_may_dispatch(call) != Some(true)
            || inputs.typed.expression_falls_through(call) != Some(true)
            || inputs
                .owned
                .formed_owned_locals()
                .binary_search(&symbol)
                .is_err()
            || actual.source() != receiver.origin()
            || actual.receiver_type() != receiver.ty()
            || actual.kind() != UnitReceiverOwnershipKind::SharedLoan
            || actual.is_receiver_reservation()
            || actual.activation_point().is_some()
            || end.receiver() != actual
            || end.point() != point
            || !site.delegation().is_empty()
            || key.is_specialized()
            || key.target() != UnitCallableTarget::Symbol(method)
            || !inputs.function_ids.contains_key(key)
        {
            return None;
        }
        let drops = inputs.owned.drops();
        let [drop] = inputs.drop_index?.emission_rows(point, drops) else {
            return None;
        };
        let drop = drops.get(*drop)?;
        (drop.point() == point
            && drop.target() == UnitDropTarget::Named(symbol)
            && drop.value_origin() == declared.span()
            && !drop.is_conditional_temporary())
        .then_some((symbol, declared.span(), owner))
    }
}

impl Checker<'_, '_> {
    pub(in crate::ssa::refine::subset) fn imported_string_field_output(&self) -> Option<()> {
        #[cfg(not(test))]
        {
            self.checked_imported_string_field_output()
        }
        #[cfg(test)]
        {
            let accepted = self.checked_imported_string_field_output();
            if matches!(self.inputs.body, RefineBody::Expression(_)) {
                crate::ssa::refine::route_gate_trace::expression_field_output(
                    self.inputs.span,
                    accepted.is_some(),
                );
            }
            accepted
        }
    }

    fn checked_imported_string_field_output(&self) -> Option<()> {
        use super::super::RefineBody;
        use lang_frontend::{
            ownership_checking::OwnershipBindingKind,
            parser::{Expression, Statement},
            type_checking::UnitAggregateProjectionReceiver,
        };
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        let typed = inputs.typed;
        let [root] = inputs.parameters.as_slice() else {
            return None;
        };
        let (expression, indexed_projection) = match inputs.body {
            RefineBody::Expression(expression) => (
                expression,
                Some(self.direct_expression_field_output_source(expression, *root)?),
            ),
            RefineBody::Block(body) => {
                let Statement::Block { elements } = ast.statements().get(body).ok()?.payload()
                else {
                    return None;
                };
                let [statement] = elements.as_slice() else {
                    return None;
                };
                let Statement::Expression { expression } =
                    ast.statements().get(*statement).ok()?.payload()
                else {
                    return None;
                };
                (*expression, None)
            }
            _ => return None,
        };
        let Expression::Call { arguments, .. } = ast.expressions().get(expression).ok()?.payload()
        else {
            return None;
        };
        let [argument] = arguments.as_slice() else {
            return None;
        };
        let call = self.id(expression);
        let arg = self.id(argument.value);
        let owner = self.symbol_type(*root)?;
        let string = typed.types().builtin(BuiltinType::String)?;
        let consumer = typed.call(call)?;
        // Preserve the already supported Block lookup. The new expression
        // lane carries its one duplicate-aware indexed projection into the
        // common proof, without scanning the Unit a second time.
        let projection = match indexed_projection {
            Some(projection) => projection,
            None => typed.aggregate_projection(arg)?,
        };
        let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
            return None;
        };
        if inputs.function_item.is_none()
            || inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || !inputs.substitutions.is_empty()
            || !self.unit(inputs.return_type)
            || inputs.modes.as_slice() != [ParameterMode::Borrow]
            || inputs.owned.binding_kind(*root) != Some(OwnershipBindingKind::Shared)
            || !self.closed_nonresource_class(owner)
            || !self.class_field(owner, projection.field())
            || projection.ty() != string
            || typed.expression_category(arg) != Some(ExpressionCategory::Place)
            || receiver.source_unit() != inputs.source_unit
            || self.reference(receiver.expression()) != Some(*root)
            || !matches!(
                ast.expressions().get(receiver.expression()).ok()?.payload(),
                Expression::Name
            )
            || consumer.expression() != call
            || !matches!(consumer.target(), UnitCallTarget::External(_))
            || !consumer.prints_line()
            || consumer.aborts()
            || consumer.receiver().is_some()
            || consumer.result_source() != CallableResultSource::Owned
            || !self.unit(consumer.return_type())
            || !matches!(consumer.arguments(), [parameter] if parameter.mode() == ParameterMode::Borrow
                && parameter.parameter_type() == string && parameter.argument_index() == 0
                && parameter.parameter_index() == 0)
            || !inputs.owned.call_argument_completed(arg)
            || !inputs.owned.call_site_was_entered(call)
            || inputs.owned.call_may_dispatch(call) != Some(true)
        {
            return None;
        }
        let index = inputs.drop_index?;
        let loans = inputs.owned.loans();
        let loan = index.exact_call_loan(call, arg, loans)?;
        let UnitLoanTarget::Place(place) = loan.target() else {
            return None;
        };
        let point = UnitDropPoint::CallReturn(call);
        let drops = inputs.owned.drops();
        let ends = inputs.owned.direct_call_loan_ends();
        let ([end], 1) = (
            index.direct_call_end_rows(point, ends),
            index.direct_call_end_count(call, ends),
        ) else {
            return None;
        };
        let end = ends.get(*end)?;
        if matches!(inputs.body, RefineBody::Expression(_))
            && (loan.begin_span() != ast.expressions().get(argument.value).ok()?.span()
                || loan.end_span() != ast.expressions().get(expression).ok()?.span())
        {
            return None;
        }
        (index.call_loan_count(call, loans) == 1
            && loan.kind() == LoanKind::Shared
            && place.root() == *root
            && place.as_field_path() == Some(&[projection.field()][..])
            && end.point() == point
            && end.loan() == loan
            && end.preceding_drops() == 0
            && end.preceding_call_loan_ends() == 0
            && index.emission_rows(point, drops).is_empty())
        .then_some(())
    }

    // Only extend the existing completed single Shared-field print proof to
    // this exact ordinary expression body. No new lowering or ownership lane.
    fn direct_expression_field_output_source(
        &self,
        expression: ExpressionId,
        root: UnitSymbolId,
    ) -> Option<lang_frontend::type_checking::UnitAggregateProjectionDescriptor> {
        use lang_frontend::{
            name_resolution::SymbolKind,
            parser::{FunctionBody, FunctionForm, Item},
            type_checking::{UnitAggregateProjectionKind, UnitCallableTarget, UnitItemId},
        };
        let inputs = self.inputs;
        let item = inputs.function_item?;
        if inputs.function_owner.is_some()
            || inputs.constant_owned.is_some()
            || inputs.direct_capture_worker.is_some()
            || !inputs.callables.is_empty()
            || root.source_unit() != inputs.source_unit
        {
            return None;
        }
        let key = inputs.source_plan.source(inputs.source_token)?;
        let UnitCallableTarget::Declaration(declaration) = key.target() else {
            return None;
        };
        let names = inputs.names.names();
        let record = names.index().declarations().get(declaration.index())?;
        let source = names
            .index()
            .source_units()
            .get(inputs.source_unit.index())?;
        if key.is_specialized()
            || key.deinit_owner().is_some()
            || record.id() != declaration
            || record.kind() != SymbolKind::Function
            || record.source_unit() != inputs.source_unit
            || source.id() != inputs.source_unit
            || source.source_id() != inputs.parsed.source_id()
            || super::super::source_function_identity::source_function_item(
                inputs.parsed,
                record.root(),
                record.name_span(),
                item,
                &inputs.body,
            )?
        {
            return None;
        }
        let ast = inputs.parsed.ast();
        let node = ast.items().get(item).ok()?;
        let Item::Function {
            extension_receiver: None,
            type_parameters,
            parameters,
            form:
                FunctionForm::Explicit {
                    result_source: None,
                    body:
                        FunctionBody::Expression {
                            expression: actual, ..
                        },
                    ..
                },
            ..
        } = node.payload()
        else {
            return None;
        };
        let signature = inputs
            .typed
            .signatures()
            .declaration(declaration)?
            .callable()?;
        let [formal] = signature.parameters() else {
            return None;
        };
        if *actual != expression
            || !type_parameters.is_empty()
            || parameters.len() != 1
            || signature.target() != UnitCallableTarget::Declaration(declaration)
            || signature.name_span() != record.name_span()
            || !signature.has_body()
            || !signature.type_parameters().is_empty()
            || signature.receiver().is_some()
            || signature.extension_receiver_symbol().is_some()
            || signature.result_source() != CallableResultSource::Owned
            || !self.unit(signature.return_type())
            || formal.symbol() != Some(root)
            || formal.mode() != ParameterMode::Borrow
            || self.symbol_type(root) != Some(formal.ty())
        {
            return None;
        }
        let call = self.id(expression);
        let Expression::Call {
            callee,
            type_arguments,
            arguments,
            ..
        } = ast.expressions().get(expression).ok()?.payload()
        else {
            return None;
        };
        let [argument] = arguments.as_slice() else {
            return None;
        };
        let callee = self.id(*callee);
        let arg = self.id(argument.value);
        let index = inputs.drop_index?;
        let string = inputs.typed.types().builtin(BuiltinType::String)?;
        // Grouping preserves the syntactic place but not the expression ID.
        // The original argument is still the exact CallReturn loan operand;
        // only field-projection lookup follows the authenticated group chain.
        let mut operand_chain = vec![arg];
        let mut leaf = argument.value;
        while let Expression::Group { expression: inner } =
            ast.expressions().get(leaf).ok()?.payload()
        {
            let group = self.id(leaf);
            if index.r06_projection_present(inputs.typed, group) {
                return None;
            }
            leaf = *inner;
            operand_chain.push(self.id(leaf));
        }
        if !operand_chain.iter().all(|&operand| {
            inputs.typed.expression_type(operand) == Some(string)
                && inputs.typed.expression_category(operand) == Some(ExpressionCategory::Place)
                && inputs.typed.expression_falls_through(operand) == Some(true)
                && index
                    .fresh_non_null_use(operand, inputs.typed.non_null_uses())
                    .is_none()
        }) {
            return None;
        }
        let Expression::Member {
            receiver,
            safe: false,
            ..
        } = ast.expressions().get(leaf).ok()?.payload()
        else {
            return None;
        };
        let receiver = self.id(*receiver);
        let leaf = self.id(leaf);
        let projection = *index.r06_projection(inputs.typed, leaf)?;
        if !type_arguments.is_empty()
            || argument.named_prefix.is_some()
            || argument.mode_marker.is_some()
            || !matches!(
                ast.expressions().get(callee.expression()).ok()?.payload(),
                Expression::Name
            )
            || !matches!(
                ast.expressions().get(receiver.expression()).ok()?.payload(),
                Expression::Name
            )
            || projection.expression() != leaf
            || projection.kind() != UnitAggregateProjectionKind::Field
            || projection.receiver()
                != lang_frontend::type_checking::UnitAggregateProjectionReceiver::Expression(
                    receiver,
                )
            // This is an absence guard, not unique proof selection: the
            // existing first-row index rejects even duplicated non-null uses.
            || index.fresh_non_null_use(receiver, inputs.typed.non_null_uses()).is_some()
            || self.expression_type_of(receiver) != Some(formal.ty())
            || inputs.typed.expression_falls_through(call) != Some(true)
            || inputs.typed.expression_falls_through(arg) != Some(true)
        {
            return None;
        }
        let drops = inputs.owned.drops();
        let conditional = inputs.owned.conditional_receiver_drops();
        if !index
            .candidates(inputs.names, inputs.source_unit, node.span(), drops)?
            .is_empty()
            || !index
                .conditional_candidates(inputs.names, inputs.source_unit, node.span(), conditional)?
                .is_empty()
        {
            return None;
        }
        let ends = inputs.owned.direct_call_loan_ends();
        let points = [
            UnitDropPoint::FunctionEntry(UnitItemId::new(inputs.source_unit, item)),
            UnitDropPoint::AfterExpression(callee),
            UnitDropPoint::AfterExpression(receiver),
            UnitDropPoint::AfterExpression(call),
            UnitDropPoint::CallReturn(call),
        ];
        points
            .into_iter()
            .chain(
                operand_chain
                    .into_iter()
                    .map(UnitDropPoint::AfterExpression),
            )
            .all(|point| {
                index.emission_rows(point, drops).is_empty()
                    && index
                        .first_conditional_emission(point, conditional)
                        .is_none()
                    && index
                        .binding_end_rows(point, inputs.owned.borrow_results().ends())
                        .is_empty()
                    && index.direct_call_end_rows(point, ends).len()
                        == usize::from(point == UnitDropPoint::CallReturn(call))
            })
            .then_some(projection)
    }
}

impl Checker<'_, '_> {
    /// Observation through the callee's imported ABI loan does not form a
    /// caller-local child to close. Prove the exact shared root, then keep
    /// the ordinary print and its SSA lifetime behavior unchanged.
    pub(in crate::ssa::refine::subset) fn imported_string_root_output(&self) -> Option<()> {
        use super::super::RefineBody;
        use lang_frontend::{ownership_checking::OwnershipBindingKind, parser::Statement};
        let inputs = self.inputs;
        let [root] = inputs.parameters.as_slice() else {
            return None;
        };
        if inputs.function_item.is_none()
            || inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || !inputs.substitutions.is_empty()
            || !self.unit(inputs.return_type)
            || inputs.modes.as_slice() != [ParameterMode::Borrow]
            || inputs.owned.binding_kind(*root) != Some(OwnershipBindingKind::Shared)
            || !self.symbol_type(*root).is_some_and(|ty| self.string(ty))
        {
            return None;
        }
        let RefineBody::Block(body) = inputs.body else {
            return None;
        };
        let ast = inputs.parsed.ast();
        let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
            return None;
        };
        let [stmt] = elements.as_slice() else {
            return None;
        };
        self.checked_imported_string_print(*root, *stmt, body)
    }

    /// Observe the incoming String loan, then return a typed Int literal or an
    /// owned copy of a distinct Int loan. The latter also admits a second
    /// independently checked observation of the very same String loan.
    pub(in crate::ssa::refine::subset) fn imported_string_print_then_int_return(
        &self,
    ) -> Option<()> {
        use super::super::RefineBody;
        use lang_frontend::{
            ownership_checking::{OwnershipBindingKind, UnitDropPoint},
            parser::{Expression, Item, LiteralKind, Statement},
            type_checking::{Copyability, UnitItemId, UnitStatementId},
        };

        let inputs = self.inputs;
        let item = inputs.function_item?;
        let ast = inputs.parsed.ast();
        let Item::Function {
            type_parameters, ..
        } = ast.items().get(item).ok()?.payload()
        else {
            return None;
        };
        let int = inputs.typed.types().builtin(BuiltinType::Int)?;
        let string = inputs.typed.types().builtin(BuiltinType::String)?;
        if inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || !inputs.substitutions.is_empty()
            || !type_parameters.is_empty()
            || inputs.return_type != int
            || self.copyability_of(int) != Copyability::Copyable
        {
            return None;
        }
        let shared = |&formal: &lang_frontend::name_resolution::UnitSymbolId| {
            formal.source_unit() == inputs.source_unit
                && inputs.owned.binding_kind(formal) == Some(OwnershipBindingKind::Shared)
        };
        let (text, scalar) = match (inputs.parameters.as_slice(), inputs.modes.as_slice()) {
            ([only], [ParameterMode::Borrow])
                if shared(only) && inputs.typed.symbol_type(*only) == Some(string) =>
            {
                (*only, None)
            }
            ([first, second], [ParameterMode::Borrow, ParameterMode::Borrow])
                if first != second && shared(first) && shared(second) =>
            {
                match (
                    inputs.typed.symbol_type(*first),
                    inputs.typed.symbol_type(*second),
                ) {
                    (Some(left), Some(right)) if left == string && right == int => {
                        (*first, Some(*second))
                    }
                    (Some(left), Some(right)) if left == int && right == string => {
                        (*second, Some(*first))
                    }
                    _ => return None,
                }
            }
            _ => return None,
        };
        let RefineBody::Block(body) = inputs.body else {
            return None;
        };
        let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
            return None;
        };
        let (prints, ret) = match elements.as_slice() {
            [print, ret] => (std::slice::from_ref(print), ret),
            [_, _, ret] if scalar.is_some() => (&elements[..2], ret),
            _ => return None,
        };
        let Statement::Expression { expression } = ast.statements().get(*ret).ok()?.payload()
        else {
            return None;
        };
        let Expression::Return {
            value: Some(value), ..
        } = ast.expressions().get(*expression).ok()?.payload()
        else {
            return None;
        };
        let value_id = self.id(*value);
        let return_id = self.id(*expression);
        let operand = ast.expressions().get(*value).ok()?;
        let category = inputs.typed.expression_category(value_id);
        let admitted_operand = match (operand.payload(), scalar) {
            (Expression::Name, Some(scalar)) => {
                self.reference(*value) == Some(scalar)
                    && category == Some(ExpressionCategory::Place)
            }
            (Expression::Literal(LiteralKind::Integer(_)), None) => {
                category == Some(ExpressionCategory::Temporary)
            }
            _ => false,
        };
        if !admitted_operand
            || inputs.typed.expression_type(value_id) != Some(int)
            || inputs.typed.non_null_use(value_id).is_some()
            || inputs.typed.expression_falls_through(value_id) != Some(true)
            || inputs.typed.expression_falls_through(return_id) != Some(false)
        {
            return None;
        }
        for &print in prints {
            self.checked_imported_string_print(text, print, body)?;
        }

        // Neither primitive operation forms a new owner or closes an imported loan.
        let index = inputs.drop_index?;
        let drops = inputs.owned.drops();
        let ends = inputs.owned.direct_call_loan_ends();
        [
            UnitDropPoint::FunctionEntry(UnitItemId::new(inputs.source_unit, item)),
            UnitDropPoint::AfterExpression(value_id),
            UnitDropPoint::ControlTransfer(return_id),
            UnitDropPoint::AfterExpression(return_id),
            UnitDropPoint::AfterStatement(UnitStatementId::new(inputs.source_unit, *ret)),
        ]
        .into_iter()
        .all(|point| {
            index.emission_rows(point, drops).is_empty()
                && index.direct_call_end_rows(point, ends).is_empty()
        })
        .then_some(())
    }

    fn checked_imported_string_print(
        &self,
        root: lang_frontend::name_resolution::UnitSymbolId,
        stmt: lang_frontend::ast::StatementId,
        body: lang_frontend::ast::StatementId,
    ) -> Option<()> {
        use lang_frontend::parser::{Expression, Statement};

        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        let Statement::Expression { expression } = ast.statements().get(stmt).ok()?.payload()
        else {
            return None;
        };
        let Expression::Call {
            arguments,
            type_arguments,
            ..
        } = ast.expressions().get(*expression).ok()?.payload()
        else {
            return None;
        };
        let [arg] = arguments.as_slice() else {
            return None;
        };
        let call = self.id(*expression);
        let operand = self.id(arg.value);
        let consumer = inputs.typed.call(call)?;
        let string = inputs.typed.types().builtin(BuiltinType::String)?;
        if arg.mode_marker.is_some()
            || arg.named_prefix.is_some()
            || !type_arguments.is_empty()
            || !matches!(
                ast.expressions().get(arg.value).ok()?.payload(),
                Expression::Name
            )
            || self.reference(arg.value) != Some(root)
            || self.expression_type(arg.value) != Some(string)
            || inputs.typed.expression_category(operand) != Some(ExpressionCategory::Place)
            || inputs.typed.non_null_use(operand).is_some()
            || consumer.expression() != call
            || !matches!(consumer.target(), UnitCallTarget::External(_))
            || !consumer.prints_line()
            || consumer.aborts()
            || consumer.receiver().is_some()
            || consumer.result_source() != CallableResultSource::Owned
            || !self.unit(consumer.return_type())
            || !matches!(consumer.arguments(), [parameter] if parameter.mode() == ParameterMode::Borrow
                && parameter.parameter_type() == string && parameter.argument_index() == 0
                && parameter.parameter_index() == 0 && parameter.category() == ExpressionCategory::Place
                && !parameter.crosses_thread())
            || !inputs.owned.call_argument_completed(operand)
            || !inputs.owned.call_site_was_entered(call)
            || inputs.owned.call_may_dispatch(call) != Some(true)
            || inputs.typed.expression_falls_through(call) != Some(true)
        {
            return None;
        }
        let index = inputs.drop_index?;
        let loans = inputs.owned.loans();
        let loan = index.exact_call_loan(call, operand, loans)?;
        let ends = inputs.owned.direct_call_loan_ends();
        let drops = inputs.owned.drops();
        (index.call_loan_count(call, loans) == 1
            && loan.kind() == LoanKind::Shared
            && matches!(loan.target(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == root)
            && index.direct_call_end_count(call, ends) == 0
            && [UnitDropPoint::CallReturn(call), UnitDropPoint::AfterExpression(operand),
                UnitDropPoint::AfterExpression(call), UnitDropPoint::AfterStatement(
                    lang_frontend::type_checking::UnitStatementId::new(inputs.source_unit, stmt)),
                UnitDropPoint::AfterStatement(lang_frontend::type_checking::UnitStatementId::new(
                    inputs.source_unit, body))]
                .into_iter().all(|point| index.emission_rows(point, drops).is_empty()
                    && index.direct_call_end_rows(point, ends).is_empty()))
            .then_some(())
    }
}
