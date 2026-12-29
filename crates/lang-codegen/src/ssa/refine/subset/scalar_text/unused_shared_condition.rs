//! Exact effectful condition for the unused Shared Unit family. This selects
//! the ordinary no-argument call; it does not inline or elide its effects.
use super::*;
use lang_frontend::{
    name_resolution::{ScopeKind, SymbolKind},
    ownership_checking::UnitDropPoint,
    parser::{FunctionBody, FunctionForm, NameMarker},
    type_checking::{Copyability, UnitItemId},
};

impl Checker<'_, '_> {
    pub(super) fn closed_unused_unit_static_output_condition(
        &self,
        condition: ExpressionId,
    ) -> Option<()> {
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        let index = inputs.drop_index?;
        let call = self.id(condition);
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = ast.expressions().get(condition).ok()?.payload()
        else {
            return None;
        };
        let descriptor = inputs.typed.call(call)?;
        let boolean = inputs.typed.types().builtin(BuiltinType::Boolean)?;
        if !arguments.is_empty()
            || !type_arguments.is_empty()
            || !descriptor.arguments().is_empty()
            || descriptor.prints_line()
            || descriptor.is_display_requirement()
            || descriptor.range_construction().is_some()
            || descriptor.text_primitive().is_some()
            || descriptor.channel_primitive().is_some()
            || inputs.typed.copyability(boolean) != Copyability::Copyable
            || index.call_loan_count(call, inputs.owned.loans()) != 0
            || !index
                .argument_contract_rows(call, inputs.owned.call_argument_contracts())
                .is_empty()
            || !index
                .value_delivery_rows(call, inputs.owned.value_deliveries())
                .is_empty()
        {
            return None;
        }
        let target = self.driver_direct_target(call, *callee, &[], &[], boolean)?;
        let names = inputs.names.names();
        let decl = names.index().declarations().get(target.index())?;
        let symbol = names.declaration_symbol(target)?;
        let resolution = names
            .source_units()
            .get(inputs.source_unit.index())?
            .resolution();
        let symbol_row = resolution.symbols().get(symbol.symbol().index())?;
        let scope = resolution.scopes().get(symbol_row.scope().index())?;
        if symbol.source_unit() != inputs.source_unit
            || symbol_row.id() != symbol.symbol()
            || symbol_row.kind() != SymbolKind::Function
            || symbol_row.is_synthetic()
            || symbol_row.span() != decl.name_span()
            || scope.kind() != ScopeKind::File
            || scope.parent().is_some()
            || Some(decl.root()) == inputs.function_item
        {
            return None;
        }
        let target_item = ast.items().get(decl.root()).ok()?;
        let Item::Function {
            name: NameMarker::Present(marker),
            extension_receiver: None,
            type_parameters,
            parameters,
            form:
                FunctionForm::Explicit {
                    result_source: None,
                    body: FunctionBody::Block(body),
                    ..
                },
            ..
        } = target_item.payload()
        else {
            return None;
        };
        if *marker != decl.name_span() || !type_parameters.is_empty() || !parameters.is_empty() {
            return None;
        }
        let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
            return None;
        };
        // Preserve the exact ordered literal-output proof. Admit at most
        // three independent literal statements before the Boolean return.
        let (returned, outputs) = elements.split_last()?;
        if !matches!(outputs, [_] | [_, _] | [_, _, _]) {
            return None;
        }
        let mut prefix_points = Vec::with_capacity(outputs.len());
        let mut roster = vec![condition, *callee];
        for &output in outputs {
            let Statement::Expression {
                expression: output_call,
            } = ast.statements().get(output).ok()?.payload()
            else {
                return None;
            };
            let Expression::Call {
                callee: output_callee,
                arguments,
                ..
            } = ast.expressions().get(*output_call).ok()?.payload()
            else {
                return None;
            };
            let [literal] = arguments.as_slice() else {
                return None;
            };
            // The existing primitive proves the exact authored literal,
            // Shared temporary and nonconditional CallReturn cleanup.
            let drop = self.driver_literal_output(output)?;
            let point = UnitDropPoint::CallReturn(self.id(*output_call));
            if prefix_points
                .iter()
                .any(|(previous, row)| *previous == point || *row == drop)
            {
                return None;
            }
            prefix_points.push((point, drop));
            roster.extend([*output_call, *output_callee, literal.value]);
        }
        let Statement::Expression {
            expression: returned_expr,
        } = ast.statements().get(*returned).ok()?.payload()
        else {
            return None;
        };
        let Expression::Return {
            value: Some(value), ..
        } = ast.expressions().get(*returned_expr).ok()?.payload()
        else {
            return None;
        };
        let value_node = ast.expressions().get(*value).ok()?;
        let value_id = self.id(*value);
        if !matches!(
            value_node.payload(),
            Expression::Literal(LiteralKind::Boolean(_))
        ) || inputs.typed.expression_type(value_id) != Some(boolean)
            || inputs.typed.expression_falls_through(value_id) != Some(true)
            || inputs
                .typed
                .expression_falls_through(self.id(*returned_expr))
                != Some(false)
            || inputs.typed.call(value_id).is_some()
            || index.r05_typed_effect_present(inputs.typed, value_id)
            || index.r06_projection_present(inputs.typed, value_id)
            || inputs.typed.result_propagation(value_id).is_some()
            || index.call_loan_count(value_id, inputs.owned.loans()) != 0
        {
            return None;
        }
        // Reuse the established exact literal-output Temporary loan/CallReturn
        // drop validation. Authenticate the target scope and each actual
        // relevant source point separately; no origin-only cleanup inference.
        let facts = inputs.owned.drops();
        let conditional = inputs.owned.conditional_receiver_drops();
        let ends = inputs.owned.direct_call_loan_ends();
        let bindings = inputs.owned.borrow_results().ends();
        let mut expected_rows = prefix_points
            .iter()
            .map(|(_, row)| *row)
            .collect::<Vec<_>>();
        let mut actual_rows =
            index.candidates(inputs.names, inputs.source_unit, target_item.span(), facts)?;
        expected_rows.sort_unstable();
        actual_rows.sort_unstable();
        if actual_rows != expected_rows
            || !index
                .conditional_candidates(
                    inputs.names,
                    inputs.source_unit,
                    target_item.span(),
                    conditional,
                )?
                .is_empty()
        {
            return None;
        }
        let point_matches = |point| {
            let expected: &[usize] = prefix_points
                .iter()
                .find_map(|(site, row)| (*site == point).then_some(std::slice::from_ref(row)))
                .unwrap_or(&[]);
            index.emission_rows(point, facts) == expected
                && index
                    .first_conditional_emission(point, conditional)
                    .is_none()
                && index.direct_call_end_rows(point, ends).is_empty()
                && index.binding_end_rows(point, bindings).is_empty()
        };
        if !point_matches(UnitDropPoint::FunctionEntry(UnitItemId::new(
            inputs.source_unit,
            decl.root(),
        ))) || !std::iter::once(*body)
            .chain(outputs.iter().copied())
            .chain(std::iter::once(*returned))
            .all(|stmt| {
                let stmt = UnitStatementId::new(inputs.source_unit, stmt);
                point_matches(UnitDropPoint::AfterStatement(stmt))
                    && point_matches(UnitDropPoint::LoopExit(stmt))
            })
        {
            return None;
        }
        // Include the actual caller's call return and the fully closed target
        // expression roster. The local caller has already no scoped rows.
        roster.extend([*returned_expr, *value]);
        for expression in roster {
            let id = self.id(expression);
            for branch in 0..2 {
                if !point_matches(UnitDropPoint::BranchEntry {
                    control: id,
                    branch,
                }) || !point_matches(UnitDropPoint::BranchExit {
                    control: id,
                    branch,
                }) {
                    return None;
                }
            }
            for point in [
                UnitDropPoint::AfterExpression(id),
                UnitDropPoint::AfterBinaryOperands(id),
                UnitDropPoint::CallReturn(id),
                UnitDropPoint::ControlTransfer(id),
                UnitDropPoint::LambdaEntry(id),
                UnitDropPoint::BeforeReplacement(id),
                UnitDropPoint::AfterReplacement(id),
            ] {
                if !point_matches(point) {
                    return None;
                }
            }
        }
        Some(())
    }
}
