//! R14: the original grouped-prefix consumer prints its first incoming
//! Shared String once or twice; the second incoming Borrow Boolean is unused.
//! The ordinary builder retains both incoming loans without locally ending
//! or retiring either. This is a family trigger, not a new lifetime rule.
use super::*;
use lang_frontend::{
    ownership_checking::OwnershipBindingKind,
    parser::{NameMarker, ParameterModeMarker},
    type_checking::{Copyability, UnitItemId},
};
use std::collections::BTreeSet;

impl Checker<'_, '_> {
    pub(super) fn r14_shared_string_bool_output(&self) -> Option<()> {
        let inputs = self.inputs;
        let (
            Some(item),
            RefineBody::Block(body),
            [text, flag],
            [ParameterMode::Borrow, ParameterMode::Borrow],
        ) = (
            inputs.function_item,
            &inputs.body,
            inputs.parameters.as_slice(),
            inputs.modes.as_slice(),
        )
        else {
            return None;
        };
        let string = inputs.typed.types().builtin(BuiltinType::String)?;
        let boolean = inputs.typed.types().builtin(BuiltinType::Boolean)?;
        if !self.ordinary_r05_caller()
            || text == flag
            || inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || inputs.constant_owned.is_some()
            || !inputs.substitutions.is_empty()
            || !inputs.callables.is_empty()
            || inputs.direct_capture_worker.is_some()
            || !self.unit(inputs.return_type)
            || inputs.typed.copyability(string) != Copyability::MoveOnly
            || inputs.typed.copyability(boolean) != Copyability::Copyable
        {
            return None;
        }
        let key = inputs.source_plan.source(inputs.source_token)?;
        let UnitCallableTarget::Declaration(decl) = key.target() else {
            return None;
        };
        let names = inputs.names.names();
        let record = names.index().declarations().get(decl.index())?;
        let source = names.source_units().get(inputs.source_unit.index())?;
        let indexed = names
            .index()
            .source_units()
            .get(inputs.source_unit.index())?;
        if record.id() != decl
            || record.kind() != SymbolKind::Function
            || record.source_unit() != inputs.source_unit
            || source.source_unit() != inputs.source_unit
            || indexed.id() != inputs.source_unit
            || indexed.source_id() != inputs.parsed.source_id()
            || !inputs.function_ids.contains_key(key)
            || source_function_item(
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
                    body: FunctionBody::Block(actual),
                    ..
                },
            ..
        } = node.payload()
        else {
            return None;
        };
        let [first, second] = parameters.as_slice() else {
            return None;
        };
        if actual != body || !type_parameters.is_empty() {
            return None;
        }
        let signature = inputs.typed.signatures().declaration(decl)?.callable()?;
        let [first_checked, second_checked] = signature.parameters() else {
            return None;
        };
        if signature.target() != UnitCallableTarget::Declaration(decl)
            || signature.name_span() != record.name_span()
            || !signature.has_body()
            || signature.receiver().is_some()
            || signature.return_type() != inputs.return_type
            || signature.result_source() != CallableResultSource::Owned
        {
            return None;
        }
        for ((formal, parameter, ty), checked) in [(text, first, string), (flag, second, boolean)]
            .into_iter()
            .zip([first_checked, second_checked])
        {
            let NameMarker::Present(marker) = parameter.name else {
                return None;
            };
            let symbol = source.resolution().symbols().get(formal.symbol().index())?;
            if formal.source_unit() != inputs.source_unit
                || symbol.id() != formal.symbol()
                || symbol.kind() != SymbolKind::ValueParameter
                || symbol.span() != marker
                || symbol.is_synthetic()
                || !matches!(
                    parameter.mode_marker,
                    None | Some(ParameterModeMarker::Borrow(_))
                )
                || inputs.typed.symbol_type(*formal) != Some(ty)
                || self.symbol_type(*formal) != Some(ty)
                || inputs.owned.binding_kind(*formal) != Some(OwnershipBindingKind::Shared)
                || checked.symbol() != Some(*formal)
                || checked.span() != parameter.span
                || checked.mode() != ParameterMode::Borrow
                || checked.ty() != ty
            {
                return None;
            }
        }
        let scope = node.span();
        let within = |span: Span| {
            span.source_id() == scope.source_id()
                && span.start() >= scope.start()
                && span.end() <= scope.end()
        };
        let block = ast.statements().get(*body).ok()?;
        let Statement::Block { elements } = block.payload() else {
            return None;
        };
        // Preserve the original singleton and admit only one adjacent direct
        // output of the same incoming Shared root, never a wider sequence.
        if !matches!(elements.as_slice(), [_] | [_, _]) {
            return None;
        }
        let index = inputs.drop_index?;
        let contracts = inputs.owned.call_argument_contracts();
        let loans = inputs.owned.loans();
        let ends = inputs.owned.direct_call_loan_ends();
        let mut seen = BTreeSet::new();
        let mut previous_end = None;
        let mut external_target = None;
        for statement in elements {
            let leaf = ast.statements().get(*statement).ok()?;
            let Statement::Expression { expression } = leaf.payload() else {
                return None;
            };
            let call_node = ast.expressions().get(*expression).ok()?;
            let Expression::Call {
                callee,
                arguments,
                type_arguments,
                type_arguments_span: None,
            } = call_node.payload()
            else {
                return None;
            };
            let [actual] = arguments.as_slice() else {
                return None;
            };
            let arg_node = ast.expressions().get(actual.value).ok()?;
            let callee_node = ast.expressions().get(*callee).ok()?;
            if ![
                block.span(),
                leaf.span(),
                call_node.span(),
                arg_node.span(),
                callee_node.span(),
            ]
            .into_iter()
            .all(within)
                || !matches!(callee_node.payload(), Expression::Name)
                || !matches!(arg_node.payload(), Expression::Name)
                || actual.mode_marker.is_some()
                || actual.named_prefix.is_some()
                || !type_arguments.is_empty()
                || self.reference(actual.value) != Some(*text)
            {
                return None;
            }
            let call = self.id(*expression);
            let argument = self.id(actual.value);
            let descriptor = inputs.typed.call(call)?;
            let UnitCallTarget::External(target) = descriptor.target() else {
                return None;
            };
            let [reference] = self.references_at(callee_node.span()) else {
                return None;
            };
            let exact_target = match reference.target() {
                UnitReferenceTarget::External(actual) => *actual == target,
                UnitReferenceTarget::ExternalOverloadSet(actual) => {
                    actual.iter().filter(|&&id| id == target).count() == 1
                }
                _ => false,
            };
            let [mapping] = descriptor.arguments() else {
                return None;
            };
            if !exact_target
                || reference.source_unit() != inputs.source_unit
                || ![call, argument, self.id(*callee)]
                    .into_iter()
                    .all(|id| seen.insert(id))
                || previous_end
                    .replace(leaf.span().end())
                    .is_some_and(|end| end > leaf.span().start())
                || external_target
                    .replace(target)
                    .is_some_and(|old| old != target)
                || descriptor.expression() != call
                || !descriptor.prints_line()
                || descriptor.aborts()
                || descriptor.receiver().is_some()
                || descriptor.result_source() != CallableResultSource::Owned
                || descriptor.return_type() != inputs.return_type
                || mapping.argument_index() != 0
                || mapping.parameter_index() != 0
                || mapping.mode() != ParameterMode::Borrow
                || mapping.category() != ExpressionCategory::Place
                || mapping.parameter_type() != string
                || mapping.crosses_thread()
                || inputs.typed.expression_type(argument) != Some(string)
                || inputs.typed.expression_category(argument) != Some(ExpressionCategory::Place)
                || inputs.typed.expression_type(call) != Some(inputs.return_type)
                || inputs.typed.expression_falls_through(argument) != Some(true)
                || inputs.typed.expression_falls_through(call) != Some(true)
                || inputs.statement_falls_through(*statement) != Some(true)
                || !inputs.owned.call_site_was_entered(call)
                || inputs.owned.call_may_dispatch(call) != Some(true)
                || !inputs.owned.call_argument_completed(argument)
            {
                return None;
            }
            let [row] = index.argument_contract_rows(call, contracts) else {
                return None;
            };
            let contract = contracts.get(*row)?;
            let loan = index.exact_call_loan(call, argument, loans)?;
            if contract.call() != call
                || contract.argument() != argument
                || contract.parameter_index() != 0
                || contract.parameter_type() != string
                || contract.category() != ExpressionCategory::Place
                || contract.kind() != UnitCallArgumentOwnershipKind::SharedLoan
                || contract.crosses_thread()
                || contract.argument_span() != arg_node.span()
                || contract.loan_begin_span() != arg_node.span()
                || contract.call_span() != call_node.span()
                || !index.value_delivery_rows(call, inputs.owned.value_deliveries()).is_empty()
                || index.call_loan_count(call, loans) != 1
                || loan.call() != call
                || loan.argument() != argument
                || loan.kind() != LoanKind::Shared
                || loan.begin_span() != arg_node.span()
                || loan.end_span() != call_node.span()
                || !matches!(loan.target(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == *text)
                // Incoming Shared custody is owned by the caller. This actual
                // print consumes no local loan end or owner retirement row.
                || index.direct_call_end_count(call, ends) != 0
            {
                return None;
            }
            for id in [call, argument, self.id(*callee)] {
                if index.r05_typed_effect_present(inputs.typed, id)
                    || index.r06_projection_present(inputs.typed, id)
                    || inputs.typed.result_propagation(id).is_some()
                    || (id != call
                        && (inputs.typed.call(id).is_some()
                            || index.call_loan_count(id, loans) != 0
                            || index.direct_call_end_count(id, ends) != 0))
                {
                    return None;
                }
            }
        }
        let drops = inputs.owned.drops();
        let conditional = inputs.owned.conditional_receiver_drops();
        if !index
            .candidates(inputs.names, inputs.source_unit, scope, drops)?
            .is_empty()
            || !index
                .conditional_candidates(inputs.names, inputs.source_unit, scope, conditional)?
                .is_empty()
        {
            return None;
        }
        let mut points = vec![UnitDropPoint::FunctionEntry(UnitItemId::new(
            inputs.source_unit,
            item,
        ))];
        self.driver_statement_points(*body, &mut points)?;
        points
            .into_iter()
            .all(|point| {
                driver_point_matches(
                    index.emission_rows(point, drops),
                    &[],
                    index
                        .first_conditional_emission(point, conditional)
                        .is_some(),
                    index.direct_call_end_rows(point, ends).len(),
                    0,
                    !index
                        .binding_end_rows(point, inputs.owned.borrow_results().ends())
                        .is_empty(),
                )
            })
            .then_some(())
    }
}
