//! R05 exact named owned caller receipts; no new ownership analysis or ABI.
use super::*;
use lang_frontend::{
    ast::StatementId,
    name_resolution::UnitSymbolId,
    ownership_checking::{UnitCallArgumentOwnershipKind, UnitDropPoint},
    type_checking::{UnitItemId, UnitStatementId, UnitTypeId},
};

// The exact two calls are a closed shape. These checks are shared with
// source-derived adjacent refusal controls, not a general sequence rule.
pub(super) fn exact_repeated_r05_statements(
    statements: &[StatementId],
) -> Option<[StatementId; 3]> {
    let [first, second, transfer] = statements else {
        return None;
    };
    Some([*first, *second, *transfer])
}

fn exact_repeated_r05_calls(
    first: (
        UnitExpressionId,
        lang_frontend::name_resolution::DeclarationId,
    ),
    second: (
        UnitExpressionId,
        lang_frontend::name_resolution::DeclarationId,
    ),
) -> bool {
    first.0 != second.0 && first.1 == second.1
}

#[cfg(test)]
mod tests;

impl Checker<'_, '_> {
    // Keep the new admissions restricted to ordinary declaration bodies,
    // not nominal members, synthesized or specialized callables.
    pub(in crate::ssa::refine::subset) fn ordinary_r05_caller(&self) -> bool {
        let inputs = self.inputs;
        inputs.function_owner.is_none()
            && inputs
                .source_plan
                .source(inputs.source_token)
                .is_some_and(|key| {
                    matches!(key.target(), UnitCallableTarget::Declaration(_))
                        && !key.is_specialized()
                        && key.deinit_owner().is_none()
                })
    }

    pub(in crate::ssa::refine::subset) fn actual_r05_target(
        &self,
        call: UnitExpressionId,
    ) -> Option<lang_frontend::name_resolution::DeclarationId> {
        let inputs = self.inputs;
        let UnitCallTarget::Declaration(target) = inputs.typed.call(call)?.target() else {
            return None;
        };
        let record = inputs
            .names
            .names()
            .index()
            .declarations()
            .get(target.index())?;
        let site = inputs.source_plan.call_site(inputs.source_token, call)?;
        let key = site.dispatch_key()?;
        (record.id() == target
            && record.kind() == lang_frontend::name_resolution::SymbolKind::Function
            && record.source_unit() == inputs.source_unit
            && record.name_span().source_id() == inputs.parsed.source_id()
            && key.target() == UnitCallableTarget::Declaration(target)
            && !key.is_specialized()
            && key.deinit_owner().is_none()
            && site.delegation().is_empty()
            && inputs.function_ids.contains_key(key)
            && inputs.owned.call_may_dispatch(call) == Some(true)
            && inputs.typed.expression_falls_through(call) == Some(true))
        .then_some(target)
    }

    pub(in crate::ssa::refine::subset) fn quiet_r05_points(
        &self,
        expressions: &[UnitExpressionId],
        statements: &[StatementId],
        allowed_end: Option<UnitDropPoint>,
    ) -> bool {
        let inputs = self.inputs;
        let Some(index) = inputs.drop_index else {
            return false;
        };
        let drops = inputs.owned.drops();
        let ends = inputs.owned.direct_call_loan_ends();
        let bindings = inputs.owned.borrow_results().ends();
        let conditional = inputs.owned.conditional_receiver_drops();
        expressions
            .iter()
            .copied()
            .flat_map(|id| {
                [
                    UnitDropPoint::AfterExpression(id),
                    UnitDropPoint::AfterBinaryOperands(id),
                    UnitDropPoint::CallReturn(id),
                    UnitDropPoint::ControlTransfer(id),
                    UnitDropPoint::LambdaEntry(id),
                    UnitDropPoint::BeforeReplacement(id),
                    UnitDropPoint::AfterReplacement(id),
                ]
            })
            .chain(statements.iter().map(|&id| {
                UnitDropPoint::AfterStatement(UnitStatementId::new(inputs.source_unit, id))
            }))
            .all(|point| {
                index.emission_rows(point, drops).is_empty()
                    && index
                        .first_conditional_emission(point, conditional)
                        .is_none()
                    && index.binding_end_rows(point, bindings).is_empty()
                    && (Some(point) == allowed_end
                        || index.direct_call_end_rows(point, ends).is_empty())
            })
    }

    pub(super) fn strict_r05_short_borrow(
        &self,
        statement: StatementId,
        root: UnitSymbolId,
        ty: UnitTypeId,
    ) -> Option<(
        UnitExpressionId,
        lang_frontend::name_resolution::DeclarationId,
    )> {
        let inputs = self.inputs;
        let index = inputs.drop_index?;
        let (call, argument) = self.named_borrow_statement(statement, root, ty, false)?;
        let target = self.actual_r05_target(call)?;
        let descriptor = inputs.typed.call(call)?;
        let [formal] = descriptor.arguments() else {
            return None;
        };
        let ast = inputs.parsed.ast();
        let Expression::Call {
            arguments,
            type_arguments,
            ..
        } = ast.expressions().get(call.expression()).ok()?.payload()
        else {
            return None;
        };
        let [actual] = arguments.as_slice() else {
            return None;
        };
        if !type_arguments.is_empty()
            || actual.mode_marker.is_some()
            || actual.named_prefix.is_some()
            || self.id(actual.value) != argument
            || !self.unit(self.c(descriptor.return_type()))
            || formal.mode() != ParameterMode::Borrow
            || !inputs.owned.call_argument_completed(argument)
            || inputs.typed.expression_falls_through(argument) != Some(true)
        {
            return None;
        }
        let contracts = inputs.owned.call_argument_contracts();
        let [contract] = index.argument_contract_rows(call, contracts) else {
            return None;
        };
        let contract = contracts.get(*contract)?;
        if contract.call() != call
            || contract.argument() != argument
            || contract.kind() != UnitCallArgumentOwnershipKind::SharedLoan
            || contract.category() != ExpressionCategory::Place
            || contract.parameter_index() != 0
            || self.c(contract.parameter_type()) != ty
            || contract.crosses_thread()
            || !index
                .value_delivery_rows(call, inputs.owned.value_deliveries())
                .is_empty()
        {
            return None;
        }
        let loan = index.exact_call_loan(call, argument, inputs.owned.loans())?;
        let point = UnitDropPoint::CallReturn(call);
        let ends = inputs.owned.direct_call_loan_ends();
        let [row] = index.direct_call_end_rows(point, ends) else {
            return None;
        };
        let end = ends.get(*row)?;
        if !Self::named_loan_matches(loan, root)
            || index.call_loan_count(call, inputs.owned.loans()) != 1
            || index.direct_call_end_count(call, ends) != 1
            || end.loan() != loan
            || end.point() != point
            || end.preceding_drops() != 0
            || end.preceding_call_loan_ends() != 0
            || !self.quiet_r05_points(&[argument, call], &[statement], Some(point))
        {
            return None;
        }
        Some((call, target))
    }

    // Two successive actual Shared loans, each closed before the next
    // call, then the same owner moved to a synchronous Unit sink.
    pub(super) fn repeated_r05_short_borrow(
        &self,
        first: StatementId,
        second: StatementId,
        transfer: StatementId,
        root: UnitSymbolId,
        ty: UnitTypeId,
    ) -> Option<UnitExpressionId> {
        let inputs = self.inputs;
        if !self.ordinary_r05_caller()
            || !self.unit(inputs.return_type)
            || !self.closed_nonresource_class(ty)
        {
            return None;
        }
        // Refuse a non-transfer tail before touching the shared loan index.
        // An ordinary two/three-borrow sequence is not this move family.
        let Statement::Expression { expression } = inputs
            .parsed
            .ast()
            .statements()
            .get(transfer)
            .ok()?
            .payload()
        else {
            return None;
        };
        let transfer_call = self.id(*expression);
        self.strict_r05_move_tail(transfer, transfer_call, root, ty)?;
        let (first_call, first_target) = self.strict_r05_short_borrow(first, root, ty)?;
        let (second_call, second_target) = self.strict_r05_short_borrow(second, root, ty)?;
        if !exact_repeated_r05_calls((first_call, first_target), (second_call, second_target)) {
            return None;
        }
        let call = self.named_class_borrow_then_move(second, transfer, root, ty)?;
        if call != transfer_call {
            return None;
        }
        let index = inputs.drop_index?;
        let scope = inputs
            .parsed
            .ast()
            .items()
            .get(inputs.function_item?)
            .ok()?
            .span();
        (index
            .candidates(
                inputs.names,
                inputs.source_unit,
                scope,
                inputs.owned.drops(),
            )?
            .is_empty()
            && index
                .conditional_candidates(
                    inputs.names,
                    inputs.source_unit,
                    scope,
                    inputs.owned.conditional_receiver_drops(),
                )?
                .is_empty())
        .then_some(call)
    }

    pub(super) fn strict_r05_move_tail(
        &self,
        statement: StatementId,
        call: UnitExpressionId,
        root: UnitSymbolId,
        ty: UnitTypeId,
    ) -> Option<()> {
        let inputs = self.inputs;
        let index = inputs.drop_index?;
        self.actual_r05_target(call)?;
        let ast = inputs.parsed.ast();
        let Statement::Expression { expression } = ast.statements().get(statement).ok()?.payload()
        else {
            return None;
        };
        let transfer = self.id(*expression);
        let Expression::Call { arguments, .. } =
            ast.expressions().get(call.expression()).ok()?.payload()
        else {
            return None;
        };
        let [operand] = arguments.as_slice() else {
            return None;
        };
        let arg = self.id(operand.value);
        if self.reference(operand.value) != Some(root) {
            return None;
        }
        let contracts = inputs.owned.call_argument_contracts();
        let [row] = index.argument_contract_rows(call, contracts) else {
            return None;
        };
        let contract = contracts.get(*row)?;
        if contract.call() != call
            || contract.argument() != arg
            || contract.parameter_index() != 0
            || contract.kind() != UnitCallArgumentOwnershipKind::Value
            || contract.category() != ExpressionCategory::Place
            || self.c(contract.parameter_type()) != ty
            || contract.crosses_thread()
            || !self.quiet_r05_points(&[arg, call, transfer], &[statement], None)
        {
            return None;
        }
        let RefineBody::Block(body) = inputs.body else {
            return None;
        };
        let entry = UnitDropPoint::FunctionEntry(UnitItemId::new(
            inputs.source_unit,
            inputs.function_item?,
        ));
        let drops = inputs.owned.drops();
        (self.quiet_r05_points(&[], &[body], None)
            && index.emission_rows(entry, drops).is_empty()
            && index
                .first_conditional_emission(entry, inputs.owned.conditional_receiver_drops())
                .is_none()
            && index
                .direct_call_end_rows(entry, inputs.owned.direct_call_loan_ends())
                .is_empty()
            && index
                .binding_end_rows(entry, inputs.owned.borrow_results().ends())
                .is_empty())
        .then_some(())
    }
}
