//! TM03b: a literal owned String delivered to one exact checked generic
//! scalar call. The existing ordinary checker and builder still validate all
//! expressions and cleanup; this is only the last caller family gate.
use super::*;
use lang_frontend::{
    name_resolution::UnitReferenceTarget,
    ownership_checking::{OwnershipBindingKind, UnitValueDeliveryKind, UnitValueDeliverySource},
    parser::IntegerLiteralKind,
    type_checking::{Copyability, UnitTypeKind, UnitTypeParameterBound, UnitTypeRefId},
};

impl Checker<'_, '_> {
    pub(in crate::ssa::refine::subset) fn tm03b_owned_literal_string_driver(&self) -> bool {
        let accepted = self.tm03b_string_driver_proof().is_some();
        #[cfg(test)]
        super::super::super::route_gate_trace::tm03b_string_driver(self.inputs.span, accepted);
        accepted
    }

    fn tm03b_string_driver_proof(&self) -> Option<()> {
        let (scope, body) = self.ordinary_unit_driver()?;
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        let int = inputs.typed.types().builtin(BuiltinType::Int)?;
        let string = inputs.typed.types().builtin(BuiltinType::String)?;
        let boolean = inputs.typed.types().builtin(BuiltinType::Boolean)?;
        let index = inputs.drop_index?;
        if inputs.typed.copyability(int) != Copyability::Copyable
            || inputs.typed.copyability(string) != Copyability::MoveOnly
        {
            return None;
        }
        let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
            return None;
        };
        let [only] = elements.as_slice() else {
            return None;
        };
        let Statement::Expression { expression } = ast.statements().get(*only).ok()?.payload()
        else {
            return None;
        };
        let Expression::If {
            condition,
            then_branch,
            else_branch: None,
            ..
        } = ast.expressions().get(*expression).ok()?.payload()
        else {
            return None;
        };
        let Expression::Binary {
            left,
            operator: BinaryOperator::Equal,
            right,
            ..
        } = ast.expressions().get(*condition).ok()?.payload()
        else {
            return None;
        };
        for (expr, ty) in [
            (*expression, inputs.return_type),
            (*condition, boolean),
            (*right, int),
        ] {
            let id = self.id(expr);
            if self.expression_type(expr) != Some(ty)
                || inputs.typed.expression_falls_through(id) != Some(true)
                || inputs.typed.call(id).is_some()
                || index.r05_typed_effect_present(inputs.typed, id)
                || inputs.typed.result_propagation(id).is_some()
                || index.call_loan_count(id, inputs.owned.loans()) != 0
            {
                return None;
            }
        }
        if !matches!(
            ast.expressions().get(*right).ok()?.payload(),
            Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed))
        ) || inputs.typed.ordinary_boolean_outcomes(self.id(*condition)) != (true, true)
            || inputs.typed.syntactic_if_outcomes(self.id(*expression)) != (true, true)
            || self.expression_type(*left) != Some(int)
        {
            return None;
        }
        let node = ast.expressions().get(*left).ok()?;
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = node.payload()
        else {
            return None;
        };
        let ([arg], [type_ref]) = (arguments.as_slice(), type_arguments.as_slice()) else {
            return None;
        };
        if inputs
            .typed
            .type_ref_type(UnitTypeRefId::new(inputs.source_unit, *type_ref))
            != Some(string)
            || arg.mode_marker.is_some()
            || arg.named_prefix.is_some()
            || self.expression_type(arg.value) != Some(string)
        {
            return None;
        }
        let operand_node = ast.expressions().get(arg.value).ok()?;
        if !matches!(operand_node.payload(), Expression::String { parts } if parts.iter().all(|part| matches!(part, StringPart::Text(_))))
        {
            return None;
        }
        let call = self.id(*left);
        let operand = self.id(arg.value);
        let desc = inputs.typed.call(call)?;
        let UnitCallTarget::Declaration(target) = desc.target() else {
            return None;
        };
        let names = inputs.names.names();
        let record = names.index().declarations().get(target.index())?;
        let target_source = names
            .index()
            .source_units()
            .get(record.source_unit().index())?;
        let target_names = names.source_units().get(record.source_unit().index())?;
        let declared_id = names.declaration_symbol(target)?;
        let declared_symbol = target_names
            .resolution()
            .symbols()
            .get(declared_id.symbol().index())?;
        let signature = inputs.typed.signatures().declaration(target)?.callable()?;
        let [type_parameter] = signature.type_parameters() else {
            return None;
        };
        let [formal] = signature.parameters() else {
            return None;
        };
        let formal_id = formal.symbol()?;
        let formal_symbol = target_names
            .resolution()
            .symbols()
            .get(formal_id.symbol().index())?;
        if record.id() != target
            || record.kind() != SymbolKind::Function
            || target_source.id() != record.source_unit()
            || target_source.package() != record.package()
            || target_names.source_unit() != record.source_unit()
            || declared_id.source_unit() != record.source_unit()
            || declared_symbol.id() != declared_id.symbol()
            || declared_symbol.kind() != SymbolKind::Function
            || declared_symbol.is_synthetic()
            || declared_symbol.span() != record.name_span()
            || record.name_span().source_id() != target_source.source_id()
            || inputs.sources.slice(record.name_span()).ok()? != record.name()
            || signature.target() != UnitCallableTarget::Declaration(target)
            || !signature.has_body()
            || signature.receiver().is_some()
            || signature.extension_receiver_symbol().is_some()
            || signature.return_type() != int
            || signature.result_source() != CallableResultSource::Owned
            || formal.mode() != ParameterMode::Value
            || inputs.typed.types().get(formal.ty())
                != Some(&UnitTypeKind::TypeParameter(*type_parameter))
            || inputs
                .typed
                .signatures()
                .type_parameter(*type_parameter)?
                .bound()
                != UnitTypeParameterBound::Any
            || type_parameter.source_unit() != record.source_unit()
            || formal_id.source_unit() != record.source_unit()
            || formal_symbol.id() != formal_id.symbol()
            || formal_symbol.kind() != SymbolKind::ValueParameter
            || formal_symbol.is_synthetic()
            || formal.span().source_id() != target_source.source_id()
            || formal_symbol.span().source_id() != target_source.source_id()
            || formal_symbol.span().start() < formal.span().start()
            || formal_symbol.span().end() > formal.span().end()
            || inputs.owned.binding_kind(formal_id) != Some(OwnershipBindingKind::Owned)
        {
            return None;
        }
        // The exact Name or checked package qualifier, never a runtime member
        // receiver. The qualified token is only used to authenticate this call.
        let callee_node = ast.expressions().get(*callee).ok()?;
        let (callee_span, qualifier) = match callee_node.payload() {
            Expression::Name => (callee_node.span(), None),
            Expression::Member {
                receiver,
                name_span,
                safe: false,
                ..
            } => {
                let receiver_node = ast.expressions().get(*receiver).ok()?;
                if !matches!(receiver_node.payload(), Expression::Name) {
                    return None;
                }
                let [package] = self.references_at(receiver_node.span()) else {
                    return None;
                };
                if package.target() != &UnitReferenceTarget::Package(record.package()) {
                    return None;
                }
                (*name_span, Some(*receiver))
            }
            _ => return None,
        };
        let [reference] = self.references_at(callee_span) else {
            return None;
        };
        if reference.source_unit() != inputs.source_unit
            || reference.target() != &UnitReferenceTarget::Declaration(target)
        {
            return None;
        }
        let site = inputs.source_plan.call_site(inputs.source_token, call)?;
        let dispatch = site.dispatch_key()?;
        let callee_id = inputs.function_ids.get(dispatch)?;
        let caller_id = inputs
            .function_ids
            .get(inputs.source_plan.source(inputs.source_token)?)?;
        if callee_id == caller_id
            || desc.expression() != call
            || desc.receiver().is_some()
            || desc.return_type() != int
            || desc.result_source() != CallableResultSource::Owned
            || desc.aborts()
            || desc.borrow_return().is_some()
            || desc.instance().target() != UnitCallTarget::Declaration(target)
            || desc.instance().type_arguments() != [string]
            || dispatch.target() != UnitCallableTarget::Declaration(target)
            || dispatch.type_arguments() != [string]
            || dispatch.static_self().is_some()
            || dispatch.deinit_owner().is_some()
            || !dispatch.callable_arguments().is_empty()
            || !site.delegation().is_empty()
            || !inputs.owned.call_site_was_entered(call)
            || inputs.owned.call_may_dispatch(call) != Some(true)
            || !inputs.owned.call_argument_completed(operand)
            || inputs.typed.expression_falls_through(call) != Some(true)
            || inputs.typed.expression_falls_through(operand) != Some(true)
            || index.r05_typed_effect_present(inputs.typed, call)
            || index.r05_typed_effect_present(inputs.typed, operand)
            || inputs.typed.call(operand).is_some()
            || inputs.typed.result_propagation(call).is_some()
            || inputs.typed.result_propagation(operand).is_some()
        {
            return None;
        }
        let [mapping] = desc.arguments() else {
            return None;
        };
        let contracts = inputs.owned.call_argument_contracts();
        let [c] = index.argument_contract_rows(call, contracts) else {
            return None;
        };
        let contract = contracts.get(*c)?;
        let deliveries = inputs.owned.value_deliveries();
        let [d] = index.value_delivery_rows(call, deliveries) else {
            return None;
        };
        let delivery = deliveries.get(*d)?;
        let span = operand_node.span();
        if mapping.argument_index() != 0
            || mapping.parameter_index() != 0
            || mapping.mode() != ParameterMode::Value
            || mapping.category() != ExpressionCategory::Temporary
            || mapping.parameter_type() != string
            || mapping.crosses_thread()
            || contract.call() != call
            || contract.argument() != operand
            || contract.parameter_index() != 0
            || contract.parameter_type() != string
            || contract.kind() != UnitCallArgumentOwnershipKind::Value
            || contract.category() != ExpressionCategory::Temporary
            || contract.crosses_thread()
            || contract.argument_span() != span
            || contract.call_span() != node.span()
            || contract.parameter_span() != Some(formal.span())
            || delivery.call() != call
            || delivery.argument() != operand
            || delivery.kind() != UnitValueDeliveryKind::Temporary
            || delivery.source() != &UnitValueDeliverySource::Temporary(operand)
            || delivery.span() != span
            || delivery.parameter_span() != Some(formal.span())
            || index.call_loan_count(call, inputs.owned.loans()) != 0
            || index.direct_call_end_count(call, inputs.owned.direct_call_loan_ends()) != 0
            || index.call_loan_count(operand, inputs.owned.loans()) != 0
        {
            return None;
        }
        let (Statement::Block { elements } | Statement::ControlBody { elements }) =
            ast.statements().get(*then_branch).ok()?.payload()
        else {
            return None;
        };
        let [output] = elements.as_slice() else {
            return None;
        };
        let output_row = self.driver_literal_output(*output)?;
        if self.exact_literal_output_statement(*output)? != output_row {
            return None;
        }

        // Validate every real point of the bounded tree. The ordinary driver
        // walker accepts only Name callees; this one already authenticated
        // Member is enumerated locally as a non-evaluated package leaf.
        let drops = inputs.owned.drops();
        let conditional = inputs.owned.conditional_receiver_drops();
        if index.candidates(inputs.names, inputs.source_unit, scope, drops)? != [output_row]
            || !index
                .conditional_candidates(inputs.names, inputs.source_unit, scope, conditional)?
                .is_empty()
        {
            return None;
        }
        let mut points = vec![UnitDropPoint::FunctionEntry(
            lang_frontend::type_checking::UnitItemId::new(
                inputs.source_unit,
                inputs.function_item?,
            ),
        )];
        for statement in [body, *only, *then_branch] {
            let id = UnitStatementId::new(inputs.source_unit, statement);
            points.extend([
                UnitDropPoint::AfterStatement(id),
                UnitDropPoint::LoopExit(id),
            ]);
        }
        for expr in [*expression, *condition, *left, *right, *callee, arg.value]
            .into_iter()
            .chain(qualifier)
        {
            let id = self.id(expr);
            points.extend([
                UnitDropPoint::AfterExpression(id),
                UnitDropPoint::AfterBinaryOperands(id),
                UnitDropPoint::CallReturn(id),
                UnitDropPoint::ControlTransfer(id),
                UnitDropPoint::LambdaEntry(id),
                UnitDropPoint::BeforeReplacement(id),
                UnitDropPoint::AfterReplacement(id),
            ]);
            for branch in 0..2 {
                points.extend([
                    UnitDropPoint::BranchEntry {
                        control: id,
                        branch,
                    },
                    UnitDropPoint::BranchExit {
                        control: id,
                        branch,
                    },
                ]);
            }
        }
        self.driver_statement_points(*output, &mut points)?;
        let output_point = drops.get(output_row)?.point();
        if !points.contains(&output_point) {
            return None;
        }
        points
            .into_iter()
            .all(|point| {
                let expected = if point == output_point {
                    std::slice::from_ref(&output_row)
                } else {
                    &[]
                };
                driver_point_matches(
                    index.emission_rows(point, drops),
                    expected,
                    index
                        .first_conditional_emission(point, conditional)
                        .is_some(),
                    index
                        .direct_call_end_rows(point, inputs.owned.direct_call_loan_ends())
                        .len(),
                    0,
                    !index
                        .binding_end_rows(point, inputs.owned.borrow_results().ends())
                        .is_empty(),
                )
            })
            .then_some(())
    }
}
