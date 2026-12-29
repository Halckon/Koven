//! R01: two untouched incoming Shared Strings returning a scalar literal;
//! one independent two-String temporary caller and its actual conditional.
//! All normal signature/body/drop checks and the current builder remain.
use super::*;
use lang_frontend::{
    ownership_checking::OwnershipBindingKind,
    parser::{IntegerLiteralKind, NameMarker, ParameterModeMarker},
    type_checking::{Copyability, UnitItemId},
};

impl Checker<'_, '_> {
    pub(in crate::ssa::refine::subset) fn literal_or_same_root_string_driver(&self) -> bool {
        self.literal_borrow_comparison_driver().is_some()
            || self.r01_two_unused_shared_string_literal().is_some()
            || self.r01_two_string_conditional_driver().is_some()
            || self.r14_shared_string_bool_output().is_some()
    }

    fn r01_two_unused_shared_string_literal(&self) -> Option<()> {
        let inputs = self.inputs;
        let (
            Some(item),
            RefineBody::Expression(expression),
            [a, b],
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
        let int = inputs.typed.types().builtin(BuiltinType::Int)?;
        let string = inputs.typed.types().builtin(BuiltinType::String)?;
        if !self.ordinary_r05_caller()
            || a == b
            || inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || inputs.constant_owned.is_some()
            || !inputs.substitutions.is_empty()
            || !inputs.callables.is_empty()
            || inputs.direct_capture_worker.is_some()
            || inputs.return_type != int
            || inputs.typed.copyability(int) != Copyability::Copyable
            || inputs.typed.copyability(string) != Copyability::MoveOnly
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
        let [pa, pb] = parameters.as_slice() else {
            return None;
        };
        if !type_parameters.is_empty() || actual != expression {
            return None;
        }
        let signature = inputs.typed.signatures().declaration(decl)?.callable()?;
        let [sa, sb] = signature.parameters() else {
            return None;
        };
        if signature.receiver().is_some()
            || signature.return_type() != int
            || signature.result_source() != CallableResultSource::Owned
        {
            return None;
        }
        for ((formal, parameter), checked) in [(a, pa), (b, pb)].into_iter().zip([sa, sb]) {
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
                || inputs.typed.symbol_type(*formal) != Some(string)
                || self.symbol_type(*formal) != Some(string)
                || inputs.owned.binding_kind(*formal) != Some(OwnershipBindingKind::Shared)
                || checked.symbol() != Some(*formal)
                || checked.mode() != ParameterMode::Borrow
                || checked.ty() != string
            {
                return None;
            }
        }
        let root = ast.expressions().get(*expression).ok()?;
        let id = self.id(*expression);
        let span = root.span();
        let index = inputs.drop_index?;
        if !matches!(
            root.payload(),
            Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed))
        ) || span.source_id() != node.span().source_id()
            || span.start() < node.span().start()
            || span.end() > node.span().end()
            || inputs
                .references
                .range((span.start(), 0)..=(span.end(), usize::MAX))
                .next()
                .is_some()
            || inputs.typed.expression_type(id) != Some(int)
            || inputs.typed.expression_falls_through(id) != Some(true)
            || inputs.typed.call(id).is_some()
            || index.r05_typed_effect_present(inputs.typed, id)
            || inputs.typed.result_propagation(id).is_some()
            || index.call_loan_count(id, inputs.owned.loans()) != 0
            || index.direct_call_end_count(id, inputs.owned.direct_call_loan_ends()) != 0
        {
            return None;
        }
        let drops = inputs.owned.drops();
        let conditional = inputs.owned.conditional_receiver_drops();
        let point = UnitDropPoint::FunctionEntry(UnitItemId::new(inputs.source_unit, item));
        let mut points = vec![point];
        self.driver_expression_points(*expression, &mut points)?;
        if !index
            .candidates(inputs.names, inputs.source_unit, node.span(), drops)?
            .is_empty()
            || !index
                .conditional_candidates(inputs.names, inputs.source_unit, node.span(), conditional)?
                .is_empty()
        {
            return None;
        }
        points
            .into_iter()
            .all(|point| {
                driver_point_matches(
                    index.emission_rows(point, drops),
                    &[],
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

    fn r01_two_string_conditional_driver(&self) -> Option<()> {
        let (scope, body) = self.ordinary_unit_driver()?;
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        let int = inputs.typed.types().builtin(BuiltinType::Int)?;
        let string = inputs.typed.types().builtin(BuiltinType::String)?;
        let boolean = inputs.typed.types().builtin(BuiltinType::Boolean)?;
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
        let index = inputs.drop_index?;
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
        let [a, b] = arguments.as_slice() else {
            return None;
        };
        if !type_arguments.is_empty() || a.value == b.value {
            return None;
        }
        let operands = [self.id(a.value), self.id(b.value)];
        let spans = [
            ast.expressions().get(a.value).ok()?.span(),
            ast.expressions().get(b.value).ok()?.span(),
        ];
        for arg in [a, b] {
            let id = self.id(arg.value);
            if arg.mode_marker.is_some()
                || arg.named_prefix.is_some()
                || self.expression_type(arg.value) != Some(string)
                || !matches!(ast.expressions().get(arg.value).ok()?.payload(),Expression::String{parts} if parts.iter().all(|part|matches!(part,StringPart::Text(_))))
                || inputs.typed.call(id).is_some()
                || index.r05_typed_effect_present(inputs.typed, id)
                || inputs.typed.result_propagation(id).is_some()
                || index.call_loan_count(id, inputs.owned.loans()) != 0
            {
                return None;
            }
        }
        let call = self.id(*left);
        let target = self.driver_direct_target(
            call,
            *callee,
            &[string, string],
            &[ParameterMode::Borrow; 2],
            int,
        )?;
        if index.r05_typed_effect_present(inputs.typed, call)
            || inputs.typed.result_propagation(call).is_some()
        {
            return None;
        }
        let descriptor = inputs.typed.call(call)?;
        let [ma, mb] = descriptor.arguments() else {
            return None;
        };
        let signature = inputs.typed.signatures().declaration(target)?.callable()?;
        let [pa, pb] = signature.parameters() else {
            return None;
        };
        let contracts = inputs.owned.call_argument_contracts();
        let rows = index.argument_contract_rows(call, contracts);
        let loans = inputs.owned.loans();
        let a_loan = index.exact_call_loan(call, operands[0], loans)?;
        let b_loan = index.exact_call_loan(call, operands[1], loans)?;
        if rows.len() != 2
            || index.call_loan_count(call, loans) != 2
            || !index
                .value_delivery_rows(call, inputs.owned.value_deliveries())
                .is_empty()
        {
            return None;
        }
        for (pos, (mapping, formal)) in [(ma, pa), (mb, pb)].into_iter().enumerate() {
            let id = operands[pos];
            let span = spans[pos];
            let loan = [a_loan, b_loan][pos];
            let [contract] = rows
                .iter()
                .filter_map(|&row| contracts.get(row))
                .filter(|row| row.argument() == id)
                .collect::<Vec<_>>()[..]
            else {
                return None;
            };
            if mapping.argument_index() != pos
                || mapping.parameter_index() != pos
                || mapping.mode() != ParameterMode::Borrow
                || mapping.parameter_type() != string
                || mapping.category() != ExpressionCategory::Temporary
                || mapping.crosses_thread()
                || !inputs.owned.call_argument_completed(id)
                || inputs.typed.expression_falls_through(id) != Some(true)
                || contract.call() != call
                || contract.parameter_index() != pos
                || contract.parameter_type() != string
                || contract.category() != ExpressionCategory::Temporary
                || contract.kind() != UnitCallArgumentOwnershipKind::SharedLoan
                || contract.crosses_thread()
                || contract.argument_span() != span
                || contract.call_span() != node.span()
                || contract.parameter_span() != Some(formal.span())
                || contract.loan_begin_span() != span
                || loan.kind() != LoanKind::Shared
                || loan.target() != &UnitLoanTarget::Temporary(id)
                || loan.begin_span() != span
                || loan.end_span() != node.span()
                || loan.parameter_span() != Some(formal.span())
            {
                return None;
            }
        }
        let point = UnitDropPoint::CallReturn(call);
        let ends = inputs.owned.direct_call_loan_ends();
        let [be, ae] = index.direct_call_end_rows(point, ends) else {
            return None;
        };
        if index.direct_call_end_count(call, ends) != 2 {
            return None;
        }
        for (rank, (ordinal, loan)) in [(*be, b_loan), (*ae, a_loan)].into_iter().enumerate() {
            let end = ends.get(ordinal)?;
            if end.point() != point
                || end.loan() != loan
                || end.preceding_drops() != 0
                || end.preceding_call_loan_ends() != rank
            {
                return None;
            }
        }
        let drops = inputs.owned.drops();
        let [bd, ad] = index.emission_rows(point, drops) else {
            return None;
        };
        for (ordinal, pos) in [(*bd, 1), (*ad, 0)] {
            let row = drops.get(ordinal)?;
            if row.point() != point
                || row.target() != UnitDropTarget::Temporary(operands[pos])
                || row.value_origin() != spans[pos]
                || row.is_conditional_temporary()
            {
                return None;
            }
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
        self.exact_driver_drop_rows(scope, body, [*bd, *ad, output_row], &[point])
    }
}
