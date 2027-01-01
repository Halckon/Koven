//! TM07-N/P3: only the independently authenticated same-source numeric caller
//! and closed Borrow String callee. All physical emission remains ordinary.
use super::*;
use lang_frontend::{
    ownership_checking::{
        NamedNumericLoanCallee, UnitCallArgumentOwnershipKind, named_numeric_loan_callee,
        named_numeric_loan_caller, named_numeric_loan_result,
    },
    type_checking::UnitItemId,
};

impl Checker<'_, '_> {
    fn numeric_named_ordinary(&self) -> Option<()> {
        let i = self.inputs;
        if i.receiver.is_some()
            || i.function_owner.is_some()
            || i.static_self.is_some()
            || i.borrow_return.is_some()
            || i.carrier_return.is_some()
            || i.constant_owned.is_some()
            || !i.substitutions.is_empty()
            || !i.callables.is_empty()
            || i.direct_capture_worker.is_some()
        {
            return None;
        }
        Some(())
    }

    pub(in crate::ssa::refine::subset) fn closed_named_numeric_callee(&self) -> Option<()> {
        self.numeric_named_ordinary()?;
        let i = self.inputs;
        let key = i.source_plan.source(i.source_token)?;
        let UnitCallableTarget::Declaration(declaration) = key.target() else {
            return None;
        };
        if key.is_specialized() || key.deinit_owner().is_some() || !i.function_ids.contains_key(key)
        {
            return None;
        }
        let proof = named_numeric_loan_callee(
            i.names.names(),
            i.parsed,
            i.typed,
            i.source_unit,
            declaration,
            i.return_type,
        )?;
        if i.function_item != Some(proof.item)
            || !matches!(i.body, RefineBody::Expression(e) if e == proof.expressions[0])
            || i.parameters.as_slice() != [proof.formal]
            || i.modes.as_slice() != [ParameterMode::Borrow]
        {
            return None;
        }
        self.numeric_named_callee_points(proof)
    }

    fn numeric_named_callee_points(&self, proof: NamedNumericLoanCallee) -> Option<()> {
        let i = self.inputs;
        let index = i.drop_index?;
        if i.owned.binding_kind(proof.formal) != Some(OwnershipBindingKind::Shared)
            || !index
                .candidates(i.names, i.source_unit, proof.scope, i.owned.drops())?
                .is_empty()
            || !index
                .conditional_candidates(
                    i.names,
                    i.source_unit,
                    proof.scope,
                    i.owned.conditional_receiver_drops(),
                )?
                .is_empty()
        {
            return None;
        }
        let mut points = vec![UnitDropPoint::FunctionEntry(UnitItemId::new(
            i.source_unit,
            proof.item,
        ))];
        for stmt in proof.branches {
            if i.statement_falls_through(stmt) != Some(true) {
                return None;
            }
            let id = lang_frontend::type_checking::UnitStatementId::new(i.source_unit, stmt);
            points.extend([
                UnitDropPoint::AfterStatement(id),
                UnitDropPoint::LoopExit(id),
            ]);
        }
        for expr in proof.expressions {
            let id = self.id(expr);
            if !index.closed_unused_shared_typed_absent(i.typed, id)
                || index.call_loan_count(id, i.owned.loans()) != 0
                || index.direct_call_end_count(id, i.owned.direct_call_loan_ends()) != 0
            {
                return None;
            }
            points.extend(expression_points(id));
        }
        points
            .into_iter()
            .all(|point| self.numeric_named_empty_point(point))
            .then_some(())
    }

    fn numeric_named_empty_point(&self, point: UnitDropPoint) -> bool {
        let i = self.inputs;
        i.drop_index.is_some_and(|index| {
            index.emission_rows(point, i.owned.drops()).is_empty()
                && index
                    .first_conditional_emission(point, i.owned.conditional_receiver_drops())
                    .is_none()
                && index
                    .direct_call_end_rows(point, i.owned.direct_call_loan_ends())
                    .is_empty()
                && index
                    .binding_end_rows(point, i.owned.borrow_results().ends())
                    .is_empty()
        })
    }

    pub(super) fn bounded_named_numeric_call(&self) -> Option<UnitExpressionId> {
        self.numeric_named_ordinary()?;
        let i = self.inputs;
        let index = i.drop_index?;
        let (Some(item), RefineBody::Block(body)) = (i.function_item, &i.body) else {
            return None;
        };
        let [root] = i.parameters.as_slice() else {
            return None;
        };
        if i.modes.as_slice() != [ParameterMode::Value]
            || !self.unit(i.return_type)
            || !self.string(self.symbol_type(*root)?)
            || i.owned.binding_kind(*root) != Some(OwnershipBindingKind::Owned)
        {
            return None;
        }
        let caller_key = i.source_plan.source(i.source_token)?;
        let UnitCallableTarget::Declaration(caller_decl) = caller_key.target() else {
            return None;
        };
        if caller_key.is_specialized() || caller_key.deinit_owner().is_some() {
            return None;
        }
        let caller_id = i.function_ids.get(caller_key)?;
        let names = i.names.names();
        let caller = names.index().declarations().get(caller_decl.index())?;
        if caller.id() != caller_decl
            || caller.source_unit() != i.source_unit
            || caller.kind() != lang_frontend::name_resolution::SymbolKind::Function
            || super::super::source_function_identity::source_function_item(
                i.parsed,
                caller.root(),
                caller.name_span(),
                item,
                &i.body,
            )?
        {
            return None;
        }
        let ast = i.parsed.ast();
        let scope = i.scope_span()?;
        let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
            return None;
        };
        let [stmt] = elements.as_slice() else {
            return None;
        };
        let Statement::Expression { expression } = ast.statements().get(*stmt).ok()?.payload()
        else {
            return None;
        };
        let call = self.id(*expression);
        let descriptor = i.typed.call(call)?;
        let UnitCallTarget::Declaration(target) = descriptor.target() else {
            return None;
        };
        named_numeric_loan_result(i.typed, descriptor.return_type())?;
        let arg = named_numeric_loan_caller(
            names,
            i.parsed,
            i.typed,
            i.source_unit,
            item,
            *expression,
            target,
        )?;
        let proof = named_numeric_loan_callee(
            names,
            i.parsed,
            i.typed,
            i.source_unit,
            target,
            descriptor.return_type(),
        )?;
        self.numeric_named_callee_points(proof)?;
        let argument = self.id(arg);
        let ty = self.symbol_type(*root)?;
        let [mapped] = descriptor.arguments() else {
            return None;
        };
        if descriptor.expression() != call
            || descriptor.receiver().is_some()
            || descriptor.aborts()
            || descriptor.result_source() != CallableResultSource::Owned
            || !descriptor.instance().type_arguments().is_empty()
            || self.expression_type(*expression) != Some(descriptor.return_type())
            || i.typed.expression_category(call) != Some(ExpressionCategory::Temporary)
            || i.typed.expression_falls_through(call) != Some(true)
            || self.reference(arg) != Some(*root)
            || i.typed.expression_type(argument) != Some(ty)
            || i.typed.expression_category(argument) != Some(ExpressionCategory::Place)
            || !i.owned.call_site_was_entered(call)
            || i.owned.call_may_dispatch(call) != Some(true)
            || !i.owned.call_argument_completed(argument)
            || mapped.argument_index() != 0
            || mapped.parameter_index() != 0
            || mapped.mode() != ParameterMode::Borrow
            || mapped.category() != ExpressionCategory::Place
            || mapped.parameter_type() != ty
            || mapped.crosses_thread()
        {
            return None;
        }
        let sig = i.typed.signatures().declaration(caller_decl)?.callable()?;
        let [formal] = sig.parameters() else {
            return None;
        };
        if sig.target() != caller_key.target()
            || sig.receiver().is_some()
            || sig.extension_receiver_symbol().is_some()
            || !sig.type_parameters().is_empty()
            || sig.result_source() != CallableResultSource::Owned
            || sig.return_type() != i.return_type
            || formal.symbol() != Some(*root)
            || formal.mode() != ParameterMode::Value
            || formal.ty() != ty
        {
            return None;
        }
        let site = i.source_plan.call_site(i.source_token, call)?;
        let key = site.dispatch_key()?;
        if key.target() != UnitCallableTarget::Declaration(target)
            || key.is_specialized()
            || key.deinit_owner().is_some()
            || !site.delegation().is_empty()
            || i.function_ids.get(key)? == caller_id
        {
            return None;
        }
        let span = ast.expressions().get(*expression).ok()?.span();
        let origin = ast.expressions().get(arg).ok()?.span();
        let contracts = i.owned.call_argument_contracts();
        let [contract] = index.argument_contract_rows(call, contracts) else {
            return None;
        };
        let contract = contracts.get(*contract)?;
        let loans = i.owned.loans();
        let loan = index.exact_call_loan(call, argument, loans)?;
        let point = UnitDropPoint::CallReturn(call);
        let ends = i.owned.direct_call_loan_ends();
        let [end] = index.direct_call_end_rows(point, ends) else {
            return None;
        };
        let end = ends.get(*end)?;
        let callee_signature = i.typed.signatures().declaration(target)?.callable()?;
        let [parameter] = callee_signature.parameters() else {
            return None;
        };
        if contract.call() != call
            || contract.argument() != argument
            || contract.kind() != UnitCallArgumentOwnershipKind::SharedLoan
            || contract.category() != ExpressionCategory::Place
            || contract.parameter_index() != 0
            || contract.parameter_type() != ty
            || contract.crosses_thread()
            || contract.argument_span() != origin
            || contract.loan_begin_span() != origin
            || contract.call_span() != span
            || contract.parameter_span() != Some(parameter.span())
            || index.call_loan_count(call, loans) != 1
            || !Self::named_loan_matches(loan, *root)
            || loan.begin_span() != origin
            || loan.end_span() != span
            || loan.parameter_span() != Some(parameter.span())
            || index.direct_call_end_count(call, ends) != 1
            || end.loan() != loan
            || end.point() != point
            || end.preceding_drops() != 0
            || end.preceding_call_loan_ends() != 0
            || !index
                .value_delivery_rows(call, i.owned.value_deliveries())
                .is_empty()
        {
            return None;
        }
        let drops = i.owned.drops();
        let [drop] = index.emission_rows(point, drops) else {
            return None;
        };
        let scoped_rows = index.candidates(i.names, i.source_unit, scope, drops)?;
        let [scoped] = scoped_rows.as_slice() else {
            return None;
        };
        if *drop != *scoped {
            return None;
        }
        let drop = drops.get(*drop)?;
        let source = names.source_units().get(i.source_unit.index())?;
        let root_symbol = source.resolution().symbols().get(root.symbol().index())?;
        let Item::Function { parameters, .. } = ast.items().get(item).ok()?.payload() else {
            return None;
        };
        let [owner_parameter] = parameters.as_slice() else {
            return None;
        };
        let lang_frontend::parser::NameMarker::Present(owner_marker) = owner_parameter.name else {
            return None;
        };
        if root_symbol.span() != owner_marker
            || formal.span() != owner_parameter.span
            || root.source_unit() != i.source_unit
            || root_symbol.id() != root.symbol()
            || root_symbol.kind() != lang_frontend::name_resolution::SymbolKind::ValueParameter
            || root_symbol.is_synthetic()
            || drop.target() != UnitDropTarget::Named(*root)
            || drop.value_origin() != root_symbol.span()
            || drop.point() != point
            || drop.is_conditional_temporary()
            || !index
                .conditional_candidates(
                    i.names,
                    i.source_unit,
                    scope,
                    i.owned.conditional_receiver_drops(),
                )?
                .is_empty()
            || index
                .first_conditional_emission(point, i.owned.conditional_receiver_drops())
                .is_some()
            || !index
                .binding_end_rows(point, i.owned.borrow_results().ends())
                .is_empty()
        {
            return None;
        }
        let Expression::Call { callee, .. } = ast.expressions().get(*expression).ok()?.payload()
        else {
            return None;
        };
        let mut points = vec![UnitDropPoint::FunctionEntry(UnitItemId::new(
            i.source_unit,
            item,
        ))];
        for statement in [*body, *stmt] {
            let id = lang_frontend::type_checking::UnitStatementId::new(i.source_unit, statement);
            points.extend([
                UnitDropPoint::AfterStatement(id),
                UnitDropPoint::LoopExit(id),
            ]);
        }
        for expr in [*expression, *callee, arg] {
            points.extend(expression_points(self.id(expr)));
        }
        points
            .into_iter()
            .all(|p| p == point || self.numeric_named_empty_point(p))
            .then_some(call)
    }
}

fn expression_points(id: UnitExpressionId) -> [UnitDropPoint; 11] {
    [
        UnitDropPoint::AfterExpression(id),
        UnitDropPoint::AfterBinaryOperands(id),
        UnitDropPoint::CallReturn(id),
        UnitDropPoint::ControlTransfer(id),
        UnitDropPoint::LambdaEntry(id),
        UnitDropPoint::BeforeReplacement(id),
        UnitDropPoint::AfterReplacement(id),
        UnitDropPoint::BranchEntry {
            control: id,
            branch: 0,
        },
        UnitDropPoint::BranchExit {
            control: id,
            branch: 0,
        },
        UnitDropPoint::BranchEntry {
            control: id,
            branch: 1,
        },
        UnitDropPoint::BranchExit {
            control: id,
            branch: 1,
        },
    ]
}
