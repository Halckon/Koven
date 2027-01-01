//! Narrow ordinary caller families. These are route admission, not lowering.
mod r01_same_root;
mod r05_local_owners;
mod r08_string_conditional;
mod r14_shared_output;
mod tm03b_string;
use super::{Checker, RefineBody, source_function_identity::source_function_item};
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::{DeclarationId, SymbolKind, UnitReferenceTarget},
    ownership_checking::{
        LoanKind, UnitCallArgumentOwnershipKind, UnitDropPoint, UnitDropTarget, UnitLoanTarget,
    },
    parser::{
        BinaryOperator, Expression, FunctionBody, FunctionForm, Item, LiteralKind, PrefixOperator,
        Statement, StringPart,
    },
    source::Span,
    type_checking::{
        BuiltinType, CallableResultSource, ExpressionCategory, ParameterMode, UnitCallTarget,
        UnitCallableTarget, UnitStatementId,
    },
};

impl Checker<'_, '_> {
    /// Two concrete Borrow(Int,String) calls in a source-authored && comparison.
    /// The old caller is ordinary: the existing condition, argument and drop
    /// builder already handles this shape, but scalar-only family admission
    /// excluded the independently owned literal String temporaries.
    pub(super) fn literal_borrow_comparison_driver(&self) -> Option<()> {
        let (scope, body) = self.ordinary_unit_driver()?;
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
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
            operator: BinaryOperator::LogicalAnd,
            right,
            ..
        } = ast.expressions().get(*condition).ok()?.payload()
        else {
            return None;
        };
        let boolean = inputs.typed.types().builtin(BuiltinType::Boolean)?;
        if self.expression_type(*condition) != Some(boolean)
            || self.condition_outcomes(*left) != (true, true)
            || self.condition_outcomes(*right) != (true, true)
            || !self.logical_reaches_rhs(self.id(*condition), *left, BinaryOperator::LogicalAnd)
        {
            return None;
        }
        let (first, a) = self.literal_borrow_comparison(*left)?;
        let (second, b) = self.literal_borrow_comparison(*right)?;
        // The comparison helper returns an actual checked declaration and
        // the unique literal retirement row, not an inferred route class.
        if first != second || a == b {
            return None;
        }
        let (Statement::ControlBody { elements } | Statement::Block { elements }) =
            ast.statements().get(*then_branch).ok()?.payload()
        else {
            return None;
        };
        let [output] = elements.as_slice() else {
            return None;
        };
        let output_row = self.driver_literal_output(*output)?;
        let facts = inputs.owned.drops();
        self.exact_driver_drop_rows(
            scope,
            body,
            [a, b, output_row],
            &[facts.get(a)?.point(), facts.get(b)?.point()],
        )
    }

    fn ordinary_unit_driver(&self) -> Option<(Span, StatementId)> {
        let inputs = self.inputs;
        let (Some(item), RefineBody::Block(body)) = (inputs.function_item, &inputs.body) else {
            return None;
        };
        if inputs.receiver.is_some()
            || inputs.function_owner.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || inputs.constant_owned.is_some()
            || !inputs.substitutions.is_empty()
            || !inputs.callables.is_empty()
            || inputs.direct_capture_worker.is_some()
            || !inputs.parameters.is_empty()
            || !inputs.modes.is_empty()
            || !self.unit(inputs.return_type)
        {
            return None;
        }
        let key = inputs.source_plan.source(inputs.source_token)?;
        let UnitCallableTarget::Declaration(decl) = key.target() else {
            return None;
        };
        if key.is_specialized() || key.deinit_owner().is_some() {
            return None;
        }
        let names = inputs.names.names();
        let record = names.index().declarations().get(decl.index())?;
        let source = names
            .index()
            .source_units()
            .get(inputs.source_unit.index())?;
        if record.id() != decl
            || record.kind() != SymbolKind::Function
            || record.source_unit() != inputs.source_unit
            || source.id() != inputs.source_unit
            || source.source_id() != inputs.parsed.source_id()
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
        let node = inputs.parsed.ast().items().get(item).ok()?;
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
        (type_parameters.is_empty() && parameters.is_empty() && actual == body)
            .then_some((node.span(), *body))
    }

    fn literal_borrow_comparison(
        &self,
        comparison: ExpressionId,
    ) -> Option<(DeclarationId, usize)> {
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        let int = inputs.typed.types().builtin(BuiltinType::Int)?;
        let string = inputs.typed.types().builtin(BuiltinType::String)?;
        let boolean = inputs.typed.types().builtin(BuiltinType::Boolean)?;
        let Expression::Binary {
            left,
            operator: BinaryOperator::Equal,
            right,
            ..
        } = ast.expressions().get(comparison).ok()?.payload()
        else {
            return None;
        };
        if self.expression_type(comparison) != Some(boolean)
            || self.expression_type(*left) != Some(int)
            || self.expression_type(*right) != Some(int)
            || !matches!(
                ast.expressions().get(*right).ok()?.payload(),
                Expression::Literal(LiteralKind::Integer(_))
            )
        {
            return None;
        }
        let expression = *left;
        let node = ast.expressions().get(expression).ok()?;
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
        if !type_arguments.is_empty()
            || [a, b]
                .iter()
                .any(|arg| arg.mode_marker.is_some() || arg.named_prefix.is_some())
        {
            return None;
        }
        let a_node = ast.expressions().get(a.value).ok()?;
        let b_node = ast.expressions().get(b.value).ok()?;
        let scalar = match a_node.payload() {
            Expression::Literal(LiteralKind::Integer(_)) => true,
            Expression::Prefix {
                operator: PrefixOperator::Minus,
                operand,
                ..
            } => matches!(
                ast.expressions().get(*operand).ok()?.payload(),
                Expression::Literal(LiteralKind::Integer(_))
            ),
            _ => false,
        };
        if !scalar
            || self.expression_type(a.value) != Some(int)
            || self.expression_type(b.value) != Some(string)
            || !matches!(b_node.payload(),Expression::String{parts,..} if parts.iter().all(|part|matches!(part,StringPart::Text(_))))
        {
            return None;
        }
        let call = self.id(expression);
        let call_desc = inputs.typed.call(call)?;
        let target = self.driver_direct_target(
            call,
            *callee,
            [int, string].as_slice(),
            &[ParameterMode::Borrow, ParameterMode::Borrow],
            int,
        )?;
        let [a_map, b_map] = call_desc.arguments() else {
            return None;
        };
        let operands = [self.id(a.value), self.id(b.value)];
        let spans = [a_node.span(), b_node.span()];
        let index = inputs.drop_index?;
        let contracts = inputs.owned.call_argument_contracts();
        let contract_rows = index.argument_contract_rows(call, contracts);
        let signature = inputs.typed.signatures().declaration(target)?.callable()?;
        let [p0, p1] = signature.parameters() else {
            return None;
        };
        if contract_rows.len() != 2
            || !index
                .value_delivery_rows(call, inputs.owned.value_deliveries())
                .is_empty()
        {
            return None;
        }
        let loans = inputs.owned.loans();
        let a_loan = index.exact_call_loan(call, operands[0], loans)?;
        let b_loan = index.exact_call_loan(call, operands[1], loans)?;
        for (pos, ((mapping, ty), param)) in [(a_map, int), (b_map, string)]
            .into_iter()
            .zip([p0, p1])
            .enumerate()
        {
            let id = operands[pos];
            let span = spans[pos];
            let loan = [a_loan, b_loan][pos];
            let [contract] = contract_rows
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
                || mapping.parameter_type() != ty
                || mapping.category() != ExpressionCategory::Temporary
                || mapping.crosses_thread()
                || !inputs.owned.call_argument_completed(id)
                || inputs.typed.expression_falls_through(id) != Some(true)
                || contract.call() != call
                || contract.parameter_index() != pos
                || contract.parameter_type() != ty
                || contract.category() != ExpressionCategory::Temporary
                || contract.kind() != UnitCallArgumentOwnershipKind::SharedLoan
                || contract.crosses_thread()
                || contract.argument_span() != span
                || contract.call_span() != node.span()
                || contract.parameter_span() != Some(param.span())
                || contract.loan_begin_span() != span
                || loan.kind() != LoanKind::Shared
                || loan.target() != &UnitLoanTarget::Temporary(id)
                || loan.begin_span() != span
                || loan.end_span() != node.span()
                || loan.parameter_span() != Some(param.span())
            {
                return None;
            }
        }
        let point = UnitDropPoint::CallReturn(call);
        let ends = inputs.owned.direct_call_loan_ends();
        let [b_end, a_end] = index.direct_call_end_rows(point, ends) else {
            return None;
        };
        if index.call_loan_count(call, loans) != 2 || index.direct_call_end_count(call, ends) != 2 {
            return None;
        }
        for (rank, (ordinal, loan)) in [(*b_end, b_loan), (*a_end, a_loan)].into_iter().enumerate()
        {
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
        let [row] = index.emission_rows(point, drops) else {
            return None;
        };
        let drop = drops.get(*row)?;
        (drop.point() == point
            && drop.target() == UnitDropTarget::Temporary(operands[1])
            && drop.value_origin() == spans[1]
            && !drop.is_conditional_temporary())
        .then_some((target, *row))
    }

    pub(super) fn driver_direct_target(
        &self,
        call: lang_frontend::type_checking::UnitExpressionId,
        callee: ExpressionId,
        types: &[lang_frontend::type_checking::UnitTypeId],
        modes: &[ParameterMode],
        result: lang_frontend::type_checking::UnitTypeId,
    ) -> Option<DeclarationId> {
        let inputs = self.inputs;
        let desc = inputs.typed.call(call)?;
        let UnitCallTarget::Declaration(target) = desc.target() else {
            return None;
        };
        let node = inputs.parsed.ast().expressions().get(callee).ok()?;
        let [reference] = inputs
            .names
            .names()
            .references_at(inputs.source_unit, node.span())
        else {
            return None;
        };
        let decl = inputs
            .names
            .names()
            .index()
            .declarations()
            .get(target.index())?;
        let signature = inputs.typed.signatures().declaration(target)?.callable()?;
        let site = inputs.source_plan.call_site(inputs.source_token, call)?;
        let dispatch = site.dispatch_key()?;
        if !matches!(node.payload(), Expression::Name)
            || reference.target() != &UnitReferenceTarget::Declaration(target)
            || decl.id() != target
            || decl.source_unit() != inputs.source_unit
            || decl.kind() != SymbolKind::Function
            || signature.target() != UnitCallableTarget::Declaration(target)
            || !signature.has_body()
            || signature.receiver().is_some()
            || signature.extension_receiver_symbol().is_some()
            || !signature.type_parameters().is_empty()
            || signature.return_type() != result
            || signature.result_source() != CallableResultSource::Owned
            || signature.parameters().len() != types.len()
            || types.len() != modes.len()
            || !signature
                .parameters()
                .iter()
                .zip(types.iter().zip(modes))
                .all(|(param, (ty, mode))| param.ty() == *ty && param.mode() == *mode)
            || desc.expression() != call
            || desc.return_type() != result
            || desc.result_source() != CallableResultSource::Owned
            || desc.receiver().is_some()
            || desc.aborts()
            || desc.borrow_return().is_some()
            || !desc.instance().type_arguments().is_empty()
            || !site.delegation().is_empty()
            || dispatch.is_specialized()
            || dispatch.target() != UnitCallableTarget::Declaration(target)
            || !inputs.function_ids.contains_key(dispatch)
            || !inputs.owned.call_site_was_entered(call)
            || inputs.owned.call_may_dispatch(call) != Some(true)
            || inputs.typed.expression_falls_through(call) != Some(true)
        {
            return None;
        }
        Some(target)
    }

    pub(super) fn driver_literal_output(&self, statement: StatementId) -> Option<usize> {
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        let Statement::Expression { expression } = ast.statements().get(statement).ok()?.payload()
        else {
            return None;
        };
        crate::ssa::refine::nullable_when::static_output(
            inputs,
            *expression,
            Some(UnitStatementId::new(inputs.source_unit, statement)),
        )?;
        let Expression::Call { arguments, .. } = ast.expressions().get(*expression).ok()?.payload()
        else {
            return None;
        };
        let [arg] = arguments.as_slice() else {
            return None;
        };
        let call = self.id(*expression);
        let operand = self.id(arg.value);
        let descriptor = inputs.typed.call(call)?;
        let [formal] = descriptor.arguments() else {
            return None;
        };
        let string = inputs.typed.types().builtin(BuiltinType::String)?;
        let span = ast.expressions().get(arg.value).ok()?.span();
        let index = inputs.drop_index?;
        let loans = inputs.owned.loans();
        let loan = index.exact_call_loan(call, operand, loans)?;
        if !matches!(descriptor.target(), UnitCallTarget::External(_))
            || formal.argument_index() != 0
            || formal.parameter_index() != 0
            || formal.mode() != ParameterMode::Borrow
            || formal.parameter_type() != string
            || formal.category() != ExpressionCategory::Temporary
            || formal.crosses_thread()
            || !inputs.owned.call_site_was_entered(call)
            || !inputs.owned.call_argument_completed(operand)
            || inputs.owned.call_may_dispatch(call) != Some(true)
            || index.call_loan_count(call, loans) != 1
            || loan.kind() != LoanKind::Shared
            || loan.target() != &UnitLoanTarget::Temporary(operand)
            || loan.begin_span() != span
            || index.direct_call_end_count(call, inputs.owned.direct_call_loan_ends()) != 0
            || !index
                .value_delivery_rows(call, inputs.owned.value_deliveries())
                .is_empty()
        {
            return None;
        }
        let point = UnitDropPoint::CallReturn(call);
        let facts = inputs.owned.drops();
        let [row] = index.emission_rows(point, facts) else {
            return None;
        };
        let drop = facts.get(*row)?;
        (drop.point() == point
            && drop.target() == UnitDropTarget::Temporary(operand)
            && drop.value_origin() == span
            && !drop.is_conditional_temporary())
        .then_some(*row)
    }

    fn exact_driver_drop_rows<const N: usize>(
        &self,
        scope: Span,
        body: StatementId,
        mut wanted: [usize; N],
        end_points: &[UnitDropPoint],
    ) -> Option<()> {
        let inputs = self.inputs;
        let index = inputs.drop_index?;
        let facts = inputs.owned.drops();
        let mut rows = index.candidates(inputs.names, inputs.source_unit, scope, facts)?;
        rows.sort_unstable();
        wanted.sort_unstable();
        if rows != wanted
            || !index
                .conditional_candidates(
                    inputs.names,
                    inputs.source_unit,
                    scope,
                    inputs.owned.conditional_receiver_drops(),
                )?
                .is_empty()
        {
            return None;
        }
        // Scope ranges index origins, not the execution point. Walk only the
        // already admitted small source tree, and inspect every real point
        // independently of the origin range (including skipped/exit edges).
        let mut points = Vec::new();
        points.push(UnitDropPoint::FunctionEntry(
            lang_frontend::type_checking::UnitItemId::new(
                inputs.source_unit,
                inputs.function_item?,
            ),
        ));
        self.driver_statement_points(body, &mut points)?;
        for &row in &wanted {
            if !points.contains(&facts.get(row)?.point()) {
                return None;
            }
        }
        let ends = inputs.owned.direct_call_loan_ends();
        #[cfg(test)]
        let mut tested_hidden = false;
        for point in points {
            let expected = wanted
                .iter()
                .copied()
                .filter(|&row| facts[row].point() == point)
                .collect::<Vec<_>>();
            let ordinary = index.emission_rows(point, facts);
            let conditional = index
                .first_conditional_emission(point, inputs.owned.conditional_receiver_drops())
                .is_some();
            let count = index.direct_call_end_rows(point, ends).len();
            let binding = !index
                .binding_end_rows(point, inputs.owned.borrow_results().ends())
                .is_empty();
            let wanted_ends = if end_points.contains(&point) { 2 } else { 0 };
            if !driver_point_matches(
                ordinary,
                &expected,
                conditional,
                count,
                wanted_ends,
                binding,
            ) {
                return None;
            }
            #[cfg(test)]
            if !tested_hidden && ordinary.is_empty() && wanted_ends == 0 {
                // The actual accepted source supplies a true different-origin
                // drop row. Model an unexpected index entry at this point,
                // independent of scope-origin results; never manufacture FE facts.
                let &wrong = wanted.first()?;
                assert!(!driver_point_matches(
                    &[wrong],
                    &expected,
                    false,
                    count,
                    wanted_ends,
                    false
                ));
                assert!(!driver_point_matches(
                    ordinary,
                    &expected,
                    true,
                    count,
                    wanted_ends,
                    false
                ));
                assert!(!driver_point_matches(
                    ordinary,
                    &expected,
                    false,
                    1,
                    wanted_ends,
                    false
                ));
                tested_hidden = true;
            }
        }
        Some(())
    }

    fn driver_statement_points(
        &self,
        id: StatementId,
        points: &mut Vec<UnitDropPoint>,
    ) -> Option<()> {
        let unit = UnitStatementId::new(self.inputs.source_unit, id);
        points.extend([
            UnitDropPoint::AfterStatement(unit),
            UnitDropPoint::LoopExit(unit),
        ]);
        let ast = self.inputs.parsed.ast();
        match ast.statements().get(id).ok()?.payload() {
            Statement::Block { elements } | Statement::ControlBody { elements } => {
                for &element in elements {
                    self.driver_statement_points(element, points)?;
                }
            }
            Statement::Expression { expression } => {
                self.driver_expression_points(*expression, points)?
            }
            Statement::LocalVariable { declaration } => {
                let Item::Variable { initializer, .. } =
                    ast.items().get(*declaration).ok()?.payload()
                else {
                    return None;
                };
                self.driver_expression_points(*initializer, points)?;
            }
            _ => return None,
        }
        Some(())
    }
    fn driver_expression_points(
        &self,
        expression: ExpressionId,
        points: &mut Vec<UnitDropPoint>,
    ) -> Option<()> {
        let id = self.id(expression);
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
        let ast = self.inputs.parsed.ast();
        match ast.expressions().get(expression).ok()?.payload() {
            Expression::If {
                condition,
                then_branch,
                else_branch: None,
                ..
            } => {
                self.driver_expression_points(*condition, points)?;
                self.driver_statement_points(*then_branch, points)?;
            }
            Expression::Binary { left, right, .. } => {
                self.driver_expression_points(*left, points)?;
                self.driver_expression_points(*right, points)?;
            }
            Expression::Call {
                callee, arguments, ..
            } => {
                self.driver_expression_points(*callee, points)?;
                for argument in arguments {
                    self.driver_expression_points(argument.value, points)?;
                }
            }
            Expression::Prefix { operand, .. } => {
                self.driver_expression_points(*operand, points)?
            }
            Expression::Literal(_) | Expression::String { .. } | Expression::Name => {}
            _ => return None,
        }
        Some(())
    }
}

fn driver_point_matches(
    ordinary: &[usize],
    wanted: &[usize],
    conditional: bool,
    ends: usize,
    wanted_ends: usize,
    binding: bool,
) -> bool {
    ordinary == wanted && !conditional && ends == wanted_ends && !binding
}

impl Checker<'_, '_> {
    /// Three fresh, fieldless, concrete non-resource class temporaries handed
    /// to one ordinary owning call. The unused returned local's real early
    /// retirement (before independent output) is not a caller argument drop.
    pub(super) fn fresh_three_owner_driver(&self) -> Option<()> {
        use lang_frontend::{
            ownership_checking::{
                ConstructionRootKind, UnitValueDeliveryKind, UnitValueDeliverySource,
            },
            parser::{NameMarker, VariableKind},
            type_checking::{Copyability, UnitConstructionTarget, UnitTypeKind},
        };
        let (scope, body) = self.ordinary_unit_driver()?;
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
            return None;
        };
        let [local, output] = elements.as_slice() else {
            return None;
        };
        let Statement::LocalVariable { declaration } = ast.statements().get(*local).ok()?.payload()
        else {
            return None;
        };
        let Item::Variable {
            kind: VariableKind::Val,
            name: NameMarker::Present(marker),
            initializer,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        let ty = self.expression_type(*initializer)?;
        if !self.closed_nonresource_class(ty)
            || self.inputs.typed.copyability(ty) != Copyability::MoveOnly
            || !self.class_fields(ty)?.is_empty()
            || self.class_has_deinit(ty)
        {
            return None;
        }
        let UnitTypeKind::Nominal {
            declaration: nominal,
            arguments: types,
        } = inputs.typed.types().get(ty)?
        else {
            return None;
        };
        if !types.is_empty() {
            return None;
        }
        let node = ast.expressions().get(*initializer).ok()?;
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = node.payload()
        else {
            return None;
        };
        let [a, b, c] = arguments.as_slice() else {
            return None;
        };
        if !type_arguments.is_empty() {
            return None;
        }
        let call = self.id(*initializer);
        let target =
            self.driver_direct_target(call, *callee, &[ty; 3], &[ParameterMode::Value; 3], ty)?;
        let desc = inputs.typed.call(call)?;
        let [m0, m1, m2] = desc.arguments() else {
            return None;
        };
        let signature = inputs.typed.signatures().declaration(target)?.callable()?;
        let [p0, p1, p2] = signature.parameters() else {
            return None;
        };
        let index = inputs.drop_index?;
        let contracts = inputs.owned.call_argument_contracts();
        let contract_rows = index.argument_contract_rows(call, contracts);
        let deliveries = inputs.owned.value_deliveries();
        let delivery_rows = index.value_delivery_rows(call, deliveries);
        if contract_rows.len() != 3
            || delivery_rows.len() != 3
            || index.call_loan_count(call, inputs.owned.loans()) != 0
            || index.direct_call_end_count(call, inputs.owned.direct_call_loan_ends()) != 0
            || !index
                .emission_rows(UnitDropPoint::CallReturn(call), inputs.owned.drops())
                .is_empty()
        {
            return None;
        }
        let mut actual = std::collections::BTreeSet::new();
        for (ordinal, ((argument, mapping), formal)) in [a, b, c]
            .into_iter()
            .zip([m0, m1, m2])
            .zip([p0, p1, p2])
            .enumerate()
        {
            let expression = argument.value;
            let id = self.id(expression);
            let arg_node = ast.expressions().get(expression).ok()?;
            let span = arg_node.span();
            let Expression::Call {
                callee: constructor,
                arguments: ctor_args,
                type_arguments: ctor_types,
                ..
            } = arg_node.payload()
            else {
                return None;
            };
            let ctor_node = ast.expressions().get(*constructor).ok()?;
            if !actual.insert(id)
                || argument.mode_marker.is_some()
                || argument.named_prefix.is_some()
                || !ctor_args.is_empty()
                || !ctor_types.is_empty()
                || !matches!(ctor_node.payload(), Expression::Name)
                || self.expression_type(expression) != Some(ty)
                || mapping.argument_index() != ordinal
                || mapping.parameter_index() != ordinal
                || mapping.mode() != ParameterMode::Value
                || mapping.category() != ExpressionCategory::Temporary
                || mapping.parameter_type() != ty
                || mapping.crosses_thread()
                || !inputs.owned.call_argument_completed(id)
                || inputs.typed.expression_falls_through(id) != Some(true)
            {
                return None;
            }
            let constructor = inputs.typed.construction(id)?;
            let plan = inputs.unique_construction_plan(id)?;
            let root = plan.root_obligation()?;
            if constructor.expression() != id
                || constructor.target() != UnitConstructionTarget::Nominal(*nominal)
                || constructor.result_type() != ty
                || !constructor.arguments().is_empty()
                || !constructor.instance().type_arguments().is_empty()
                || plan.construction() != id
                || plan.target() != constructor.target()
                || !plan.deliveries().is_empty()
                || plan.terminating_operand().is_some()
                || root.construction() != id
                || root.result_type() != ty
                || root.kind() != ConstructionRootKind::HeapOwner
            {
                return None;
            }
            let [contract] = contract_rows
                .iter()
                .filter_map(|&row| contracts.get(row))
                .filter(|row| row.argument() == id)
                .collect::<Vec<_>>()[..]
            else {
                return None;
            };
            let [delivery] = delivery_rows
                .iter()
                .filter_map(|&row| deliveries.get(row))
                .filter(|row| row.argument() == id)
                .collect::<Vec<_>>()[..]
            else {
                return None;
            };
            if contract.call() != call
                || contract.parameter_index() != ordinal
                || contract.parameter_type() != ty
                || contract.category() != ExpressionCategory::Temporary
                || contract.kind() != UnitCallArgumentOwnershipKind::Value
                || contract.crosses_thread()
                || contract.argument_span() != span
                || contract.call_span() != node.span()
                || contract.parameter_span() != Some(formal.span())
                || delivery.call() != call
                || delivery.kind() != UnitValueDeliveryKind::Temporary
                || delivery.source() != &UnitValueDeliverySource::Temporary(id)
                || delivery.span() != span
                || delivery.parameter_span() != Some(formal.span())
            {
                return None;
            }
        }
        let point = UnitDropPoint::AfterStatement(UnitStatementId::new(inputs.source_unit, *local));
        let drops = inputs.owned.drops();
        let [row] = index.emission_rows(point, drops) else {
            return None;
        };
        let drop = drops.get(*row)?;
        let UnitDropTarget::Named(root) = drop.target() else {
            return None;
        };
        let source = inputs
            .names
            .names()
            .source_units()
            .get(inputs.source_unit.index())?;
        let local = source.resolution().symbols().get(root.symbol().index())?;
        if root.source_unit() != inputs.source_unit
            || source.source_unit() != inputs.source_unit
            || local.id() != root.symbol()
            || local.kind() != SymbolKind::Variable
            || local.is_synthetic()
            || local.span() != *marker
            || self.symbol_type(root) != Some(ty)
            || inputs
                .owned
                .formed_owned_locals()
                .binary_search(&root)
                .is_err()
            || drop.point() != point
            || drop.value_origin() != *marker
            || drop.is_conditional_temporary()
        {
            return None;
        }
        let output_row = self.driver_literal_output(*output)?;
        self.exact_driver_drop_rows(scope, body, [*row, output_row], &[])
    }
}
