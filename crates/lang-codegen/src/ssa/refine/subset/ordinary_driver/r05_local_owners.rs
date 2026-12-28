//! R05 exact one/two/three local scalar-payload owners, positional move,
//! and independent literal output. Reuse the ordinary Unit driver's actual
//! source/dispatch and point inventory; do not select a new ABI or emitter.
use super::*;
use lang_frontend::{
    name_resolution::{Namespace, UnitSymbolId},
    ownership_checking::{
        ConstructionDeliveryKind, ConstructionRootKind, UnitValueDeliveryKind,
        UnitValueDeliverySource,
    },
    parser::{IntegerLiteralKind, NameMarker, ParameterModeMarker, VariableKind},
    type_checking::{
        Copyability, UnitConstructionTarget, UnitExpressionId, UnitTypeId, UnitTypeKind,
    },
};

#[derive(Clone, Copy)]
struct LocalOwner {
    symbol: UnitSymbolId,
    ty: UnitTypeId,
    construction: UnitExpressionId,
}

impl Checker<'_, '_> {
    pub(in crate::ssa::refine::subset) fn r05_owner_driver(&self) -> bool {
        self.fresh_three_owner_driver().is_some()
            || self.r05_local_owner_driver().is_some()
            || self.r05_return_owner_driver().is_some()
    }

    fn r05_local_owner_driver(&self) -> Option<()> {
        let (scope, body) = self.ordinary_unit_driver()?;
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
            return None;
        };
        let [locals @ .., transfer, output] = elements.as_slice() else {
            return None;
        };
        if !matches!(locals.len(), 1..=3) {
            return None;
        }
        let Statement::Expression { expression } = ast.statements().get(*transfer).ok()?.payload()
        else {
            return None;
        };
        self.r05_owned_call_inputs(locals, *expression, inputs.return_type)?;
        // The only caller cleanup belongs to the independently borrowed
        // literal. Every constructed local moved to the actual call; no
        // caller drop or loan ending may appear anywhere in the exact body.
        let output_row = self.driver_literal_output(*output)?;
        self.exact_driver_drop_rows(scope, body, [output_row], &[])
    }

    // Exact source-bound positional moves shared by the two bounded drivers.
    // The caller selects the already checked ordinary result type independently.
    fn r05_owned_call_inputs(
        &self,
        locals: &[StatementId],
        expression: ExpressionId,
        result: UnitTypeId,
    ) -> Option<Vec<LocalOwner>> {
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        if !matches!(locals.len(), 1..=3) {
            return None;
        }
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
        if arguments.len() != locals.len() || !type_arguments.is_empty() {
            return None;
        }
        let mut roots = Vec::<LocalOwner>::new();
        for (&local, arg) in locals.iter().zip(arguments) {
            if arg.mode_marker.is_some()
                || arg.named_prefix.is_some()
                || !matches!(
                    ast.expressions().get(arg.value).ok()?.payload(),
                    Expression::Name
                )
            {
                return None;
            }
            let symbol = self.reference(arg.value)?;
            let owner = self.r05_constructed_local(local, symbol)?;
            if roots.iter().any(|prior| {
                prior.symbol == owner.symbol
                    || prior.ty == owner.ty
                    || prior.construction == owner.construction
            }) {
                return None;
            }
            roots.push(owner);
        }
        let types = roots.iter().map(|root| root.ty).collect::<Vec<_>>();
        let modes = vec![ParameterMode::Value; roots.len()];
        let call = self.id(expression);
        let target = self.driver_direct_target(call, *callee, &types, &modes, result)?;
        let descriptor = inputs.typed.call(call)?;
        let signature = inputs.typed.signatures().declaration(target)?.callable()?;
        let names = inputs.names.names();
        let target_decl = names.index().declarations().get(target.index())?;
        let Item::Function {
            parameters,
            extension_receiver: None,
            type_parameters,
            ..
        } = ast.items().get(target_decl.root()).ok()?.payload()
        else {
            return None;
        };
        if !type_parameters.is_empty()
            || parameters.len() != roots.len()
            || parameters
                .iter()
                .any(|p| !matches!(p.mode_marker, Some(ParameterModeMarker::Own(_))))
        {
            return None;
        }
        let index = inputs.drop_index?;
        let contracts = inputs.owned.call_argument_contracts();
        let contract_rows = index.argument_contract_rows(call, contracts);
        let deliveries = inputs.owned.value_deliveries();
        let delivery_rows = index.value_delivery_rows(call, deliveries);
        if contract_rows.len() != roots.len()
            || delivery_rows.len() != roots.len()
            || descriptor.arguments().len() != roots.len()
            || index.call_loan_count(call, inputs.owned.loans()) != 0
            || index.direct_call_end_count(call, inputs.owned.direct_call_loan_ends()) != 0
        {
            return None;
        }
        for (ordinal, (((root, arg), mapping), formal)) in roots
            .iter()
            .zip(arguments)
            .zip(descriptor.arguments())
            .zip(signature.parameters())
            .enumerate()
        {
            let id = self.id(arg.value);
            let span = ast.expressions().get(arg.value).ok()?.span();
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
            let UnitValueDeliverySource::Place(place) = delivery.source() else {
                return None;
            };
            if self.expression_type(arg.value) != Some(root.ty)
                || !inputs.owned.call_argument_completed(id)
                || inputs.typed.expression_falls_through(id) != Some(true)
                || mapping.argument_index() != ordinal
                || mapping.parameter_index() != ordinal
                || mapping.mode() != ParameterMode::Value
                || mapping.category() != ExpressionCategory::Place
                || mapping.parameter_type() != root.ty
                || mapping.crosses_thread()
                || contract.call() != call
                || contract.parameter_index() != ordinal
                || contract.parameter_type() != root.ty
                || contract.category() != ExpressionCategory::Place
                || contract.kind() != UnitCallArgumentOwnershipKind::Value
                || contract.crosses_thread()
                || contract.argument_span() != span
                || contract.call_span() != node.span()
                || contract.parameter_span() != Some(formal.span())
                || delivery.call() != call
                || delivery.kind() != UnitValueDeliveryKind::Move
                || place.root() != root.symbol
                || !place.fields().is_empty()
                || !place.elements().is_empty()
                || delivery.span() != span
                || delivery.parameter_span() != Some(formal.span())
            {
                return None;
            }
        }
        Some(roots)
    }

    /// One constructed local is moved through an ordinary same-type Owned
    /// return, then the distinct result binding has its exact last-use drop.
    /// The result is new SSA custody, not a claim of a new allocation.
    fn r05_return_owner_driver(&self) -> Option<()> {
        let (scope, body) = self.ordinary_unit_driver()?;
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
            return None;
        };
        let [local, kept, branch] = elements.as_slice() else {
            return None;
        };
        let Statement::LocalVariable { declaration } = ast.statements().get(*kept).ok()?.payload()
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
        let result = self.expression_type(*initializer)?;
        let inputs_moved = self.r05_owned_call_inputs(&[*local], *initializer, result)?;
        let [input] = inputs_moved.as_slice() else {
            return None;
        };
        if input.ty != result {
            return None;
        }
        let (nominal, arguments) = self.class_signature(result)?;
        let [field] = nominal.fields() else {
            return None;
        };
        if !arguments.is_empty() || !nominal.type_parameters().is_empty() {
            return None;
        }
        let Statement::Expression { expression } = ast.statements().get(*branch).ok()?.payload()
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
        let Expression::Member {
            receiver,
            safe: false,
            ..
        } = ast.expressions().get(*left).ok()?.payload()
        else {
            return None;
        };
        let returned = self.reference(*receiver)?;
        let source = inputs
            .names
            .names()
            .source_units()
            .get(inputs.source_unit.index())?;
        let symbol = source
            .resolution()
            .symbols()
            .get(returned.symbol().index())?;
        if returned == input.symbol
            || returned.source_unit() != inputs.source_unit
            || source.source_unit() != inputs.source_unit
            || symbol.id() != returned.symbol()
            || symbol.kind() != SymbolKind::Variable
            || symbol.is_synthetic()
            || symbol.span() != *marker
            || self.symbol_type(returned) != Some(result)
            || inputs
                .owned
                .formed_owned_locals()
                .binary_search(&returned)
                .is_err()
        {
            return None;
        }
        // The same exact point/field proof as the independently verified
        // owned sink: only this root's Named drop at last field read, and
        // the literal's CallReturn temporary after its true-arm output.
        let wanted =
            self.r05_owned_field_output(*branch, returned, result, field.symbol(), *marker, scope)?;
        let (Statement::Block { elements } | Statement::ControlBody { elements }) =
            ast.statements().get(*then_branch).ok()?.payload()
        else {
            return None;
        };
        let [output] = elements.as_slice() else {
            return None;
        };
        // Do not add Member to the older generic point walker. The single
        // authenticated member of this exact branch has explicit points;
        // use the existing finite walker only for its scalar receiver/RHS,
        // literal-output subtree, and the two prefix declarations.
        let mut points = vec![UnitDropPoint::FunctionEntry(
            lang_frontend::type_checking::UnitItemId::new(
                inputs.source_unit,
                inputs.function_item?,
            ),
        )];
        for statement in [body, *branch, *then_branch] {
            let id = UnitStatementId::new(inputs.source_unit, statement);
            points.extend([
                UnitDropPoint::AfterStatement(id),
                UnitDropPoint::LoopExit(id),
            ]);
        }
        for expr in [*expression, *condition, *left] {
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
            for arm in 0..2 {
                points.extend([
                    UnitDropPoint::BranchEntry {
                        control: id,
                        branch: arm,
                    },
                    UnitDropPoint::BranchExit {
                        control: id,
                        branch: arm,
                    },
                ]);
            }
        }
        for stmt in [*local, *kept, *output] {
            self.driver_statement_points(stmt, &mut points)?;
        }
        self.driver_expression_points(*receiver, &mut points)?;
        self.driver_expression_points(*right, &mut points)?;
        let index = inputs.drop_index?;
        let drops = inputs.owned.drops();
        let conditional = inputs.owned.conditional_receiver_drops();
        if index.candidates(inputs.names, inputs.source_unit, scope, drops)? != wanted
            || !index
                .conditional_candidates(inputs.names, inputs.source_unit, scope, conditional)?
                .is_empty()
            || !wanted.iter().all(|&row| {
                drops
                    .get(row)
                    .is_some_and(|fact| points.contains(&fact.point()))
            })
        {
            return None;
        }
        for point in points {
            let expected = wanted
                .iter()
                .copied()
                .filter(|&row| drops[row].point() == point)
                .collect::<Vec<_>>();
            if !driver_point_matches(
                index.emission_rows(point, drops),
                &expected,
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
            ) {
                return None;
            }
        }
        Some(())
    }

    fn r05_constructed_local(
        &self,
        statement: StatementId,
        symbol: UnitSymbolId,
    ) -> Option<LocalOwner> {
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        let Statement::LocalVariable { declaration } =
            ast.statements().get(statement).ok()?.payload()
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
        let int = inputs.typed.types().builtin(BuiltinType::Int)?;
        let (nominal, type_arguments) = self.class_signature(ty)?;
        let [field] = nominal.fields() else {
            return None;
        };
        let UnitTypeKind::Nominal {
            declaration: class, ..
        } = inputs.typed.types().get(ty)?
        else {
            return None;
        };
        let source = inputs
            .names
            .names()
            .source_units()
            .get(inputs.source_unit.index())?;
        let declared = source.resolution().symbols().get(symbol.symbol().index())?;
        if symbol.source_unit() != inputs.source_unit
            || source.source_unit() != inputs.source_unit
            || declared.id() != symbol.symbol()
            || declared.kind() != SymbolKind::Variable
            || declared.is_synthetic()
            || declared.span() != *marker
            || self.symbol_type(symbol) != Some(ty)
            || inputs
                .owned
                .formed_owned_locals()
                .binary_search(&symbol)
                .is_err()
            || !self.closed_nonresource_class(ty)
            || inputs.typed.copyability(ty) != Copyability::MoveOnly
            || !type_arguments.is_empty()
            || !nominal.type_parameters().is_empty()
            || self.class_fields(ty).as_deref() != Some(&[int])
            || self.class_has_deinit(ty)
        {
            return None;
        }
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = ast.expressions().get(*initializer).ok()?.payload()
        else {
            return None;
        };
        let [arg] = arguments.as_slice() else {
            return None;
        };
        let callee = ast.expressions().get(*callee).ok()?;
        if !type_arguments.is_empty()
            || arg.named_prefix.is_some()
            || arg.mode_marker.is_some()
            || !matches!(callee.payload(), Expression::Name)
            || !matches!(
                ast.expressions().get(arg.value).ok()?.payload(),
                Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed))
            )
            || self.expression_type(arg.value) != Some(int)
        {
            return None;
        }
        // Typed nominal construction and the unique source Type reference must agree.
        let names = inputs.names.names();
        let record = names.index().declarations().get(class.index())?;
        let mut refs = names
            .references_at(inputs.source_unit, callee.span())
            .iter()
            .filter(|row| row.namespace() == Some(Namespace::Type));
        let reference = refs.next()?;
        if refs.next().is_some()
            || reference.source_unit() != inputs.source_unit
            || reference.span() != callee.span()
            || reference.target() != &UnitReferenceTarget::Declaration(*class)
            || record.id() != *class
            || record.source_unit() != inputs.source_unit
            || record.name_span().source_id() != inputs.parsed.source_id()
        {
            return None;
        }
        let construction = self.id(*initializer);
        let literal = self.id(arg.value);
        let index = inputs.drop_index?;
        let descriptor = index.r05_construction(inputs.typed, construction)?;
        let plan = inputs.unique_construction_plan(construction)?;
        let [checked] = descriptor.arguments() else {
            return None;
        };
        let [delivery] = plan.deliveries() else {
            return None;
        };
        let root = plan.root_obligation()?;
        if descriptor.expression() != construction
            || descriptor.target() != UnitConstructionTarget::Nominal(*class)
            || descriptor.result_type() != ty
            || !descriptor.instance().type_arguments().is_empty()
            || checked.argument() != literal
            || checked.parameter_index() != 0
            || checked.evaluation_index() != 0
            || checked.parameter_symbol() != Some(field.symbol())
            || checked.parameter_type() != int
            || checked.category() != ExpressionCategory::Temporary
            || plan.construction() != construction
            || plan.target() != descriptor.target()
            || plan.terminating_operand().is_some()
            || root.construction() != construction
            || root.result_type() != ty
            || root.kind() != ConstructionRootKind::HeapOwner
            || delivery.construction() != construction
            || delivery.argument() != literal
            || delivery.parameter_index() != 0
            || delivery.evaluation_index() != 0
            || delivery.parameter_symbol() != Some(field.symbol())
            || delivery.kind() != ConstructionDeliveryKind::DeliverTemporary
            || inputs.typed.expression_falls_through(construction) != Some(true)
            || inputs.typed.expression_falls_through(literal) != Some(true)
            || inputs.typed.call(construction).is_some()
            || inputs.typed.call(literal).is_some()
            || index.r05_typed_effect_present(inputs.typed, literal)
            || inputs.typed.result_propagation(construction).is_some()
            || inputs.typed.result_propagation(literal).is_some()
            || index.call_loan_count(construction, inputs.owned.loans()) != 0
            || index.call_loan_count(literal, inputs.owned.loans()) != 0
        {
            return None;
        }
        Some(LocalOwner {
            symbol,
            ty,
            construction,
        })
    }
}
