//! Local owner and conditional borrowed String route proofs.
use super::*;

impl Checker<'_, '_> {
    /// The normal direct Borrow gate may also consume a locally constructed
    /// owner's final-use receipt. Nothing is inferred from the nominal type
    /// about whether either the loan or the owner actually ends.
    pub(in crate::ssa::refine::subset) fn bounded_constructed_local_borrow(&self) -> Option<()> {
        use lang_frontend::{
            name_resolution::SymbolKind,
            ownership_checking::ConstructionRootKind,
            parser::{NameMarker, VariableKind},
            type_checking::UnitConstructionTarget,
        };

        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        if inputs.function_item.is_none()
            || !inputs.parameters.is_empty()
            || inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || !inputs.substitutions.is_empty()
            || !self.unit(inputs.return_type)
        {
            return None;
        }
        let RefineBody::Block(body) = inputs.body else {
            return None;
        };
        let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
            return None;
        };
        let [local, observer] = elements.as_slice() else {
            return None;
        };
        let Statement::LocalVariable { declaration } = ast.statements().get(*local).ok()?.payload()
        else {
            return None;
        };
        let Item::Variable {
            kind: VariableKind::Val,
            name: NameMarker::Present(name),
            initializer,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        let created = self.id(*initializer);
        let ty = self.expression_type(*initializer)?;
        let constructor = inputs.typed.construction(created)?;
        let UnitConstructionTarget::Nominal(class) = constructor.target() else {
            return None;
        };
        let plan = inputs.unique_construction_plan(created)?;
        let root = plan.root_obligation()?;
        if !self.closed_nonresource_class(ty)
            || !matches!(self.kind(ty), Some(UnitTypeKind::Nominal { declaration, .. }) if *declaration == class)
            || self.c(constructor.result_type()) != ty
            || plan.target() != constructor.target()
            || plan.terminating_operand().is_some()
            || root.construction() != created
            || root.kind() != ConstructionRootKind::HeapOwner
            || self.c(root.result_type()) != ty
            || inputs.typed.expression_falls_through(created) != Some(true)
        {
            return None;
        }

        let Statement::Expression { expression } = ast.statements().get(*observer).ok()?.payload()
        else {
            return None;
        };
        let Expression::Call { arguments, .. } = ast.expressions().get(*expression).ok()?.payload()
        else {
            return None;
        };
        let [arg] = arguments.as_slice() else {
            return None;
        };
        let symbol = self.reference(arg.value)?;
        let source = inputs
            .names
            .names()
            .source_units()
            .get(symbol.source_unit().index())?;
        let declared = source.resolution().symbols().get(symbol.symbol().index())?;
        if symbol.source_unit() != inputs.source_unit
            || declared.kind() != SymbolKind::Variable
            || declared.span() != *name
            || self.symbol_type(symbol) != Some(ty)
            || inputs
                .owned
                .formed_owned_locals()
                .binary_search(&symbol)
                .is_err()
        {
            return None;
        }
        let (call, argument) = self.named_borrow_statement(*observer, symbol, ty, false)?;
        let consumer = inputs.typed.call(call)?;
        let UnitCallTarget::Declaration(target) = consumer.target() else {
            return None;
        };
        let site = inputs.source_plan.call_site(inputs.source_token, call)?;
        let dispatch = site.dispatch_key()?;
        if !self.unit(self.c(consumer.return_type()))
            || !site.delegation().is_empty()
            || dispatch.target() != UnitCallableTarget::Declaration(target)
            || dispatch.is_specialized()
            || !inputs.function_ids.contains_key(dispatch)
            || !inputs.owned.call_site_was_entered(call)
            || inputs.owned.call_may_dispatch(call) != Some(true)
            || !inputs.owned.call_argument_completed(argument)
            || inputs.typed.expression_falls_through(call) != Some(true)
        {
            return None;
        }
        let index = inputs.drop_index?;
        let loans = inputs.owned.loans();
        let loan = index.exact_call_loan(call, argument, loans)?;
        let point = UnitDropPoint::CallReturn(call);
        let ends = inputs.owned.direct_call_loan_ends();
        let drops = inputs.owned.drops();
        let [end] = index.direct_call_end_rows(point, ends) else {
            return None;
        };
        let [drop] = index.emission_rows(point, drops) else {
            return None;
        };
        let (end, drop) = (ends.get(*end)?, drops.get(*drop)?);
        (index.call_loan_count(call, loans) == 1
            && index.direct_call_end_count(call, ends) == 1
            && Self::named_loan_matches(loan, symbol)
            && end.point() == point
            && end.loan() == loan
            && end.preceding_drops() == 0
            && end.preceding_call_loan_ends() == 0
            && drop.point() == point
            && drop.target() == UnitDropTarget::Named(symbol)
            && drop.value_origin() == *name
            && !drop.is_conditional_temporary())
        .then_some(())
    }

    /// A local String borrowed only on the taken arm can leave the scalar
    /// continuation owner-free only through both independently emitted drops.
    pub(in crate::ssa::refine::subset) fn closed_branch_named_string_borrow(&self) -> Option<()> {
        use lang_frontend::{
            name_resolution::SymbolKind,
            parser::{NameMarker, VariableKind},
        };
        let inputs = self.inputs;
        if inputs.function_item.is_none()
            || !inputs.parameters.is_empty()
            || inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || !inputs.substitutions.is_empty()
            || !self.unit(inputs.return_type)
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
        let [local, remaining @ ..] = elements.as_slice() else {
            return None;
        };
        let control_index = remaining
            .iter()
            .position(|&statement| !self.linear_scalar_statement(statement))?;
        let [branching, continuation @ ..] = remaining.get(control_index..)? else {
            return None;
        };
        if !continuation
            .iter()
            .all(|&stmt| self.linear_scalar_statement(stmt))
        {
            return None;
        }
        let Statement::LocalVariable { declaration } = ast.statements().get(*local).ok()?.payload()
        else {
            return None;
        };
        let Item::Variable {
            kind: VariableKind::Val,
            name: NameMarker::Present(name),
            initializer,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        let string = self.expression_type(*initializer)?;
        if !self.string(string)
            || !matches!(ast.expressions().get(*initializer).ok()?.payload(),
            Expression::String { parts } if parts.iter().all(|part| matches!(part, StringPart::Text(_))))
            || inputs.typed.expression_falls_through(self.id(*initializer)) != Some(true)
        {
            return None;
        }

        let Statement::Expression { expression } = ast.statements().get(*branching).ok()?.payload()
        else {
            return None;
        };
        let control = self.id(*expression);
        let Expression::If {
            condition,
            then_branch,
            else_branch,
            ..
        } = ast.expressions().get(*expression).ok()?.payload()
        else {
            return None;
        };
        if !self
            .expression_type(*expression)
            .is_some_and(|ty| self.unit(ty))
            || !self.linear_scalar_expression(*condition)
            || inputs.typed.expression_falls_through(self.id(*condition)) != Some(true)
            || self.condition_outcomes(*condition) != (true, true)
        {
            return None;
        }
        if let Some(branch) = else_branch
            && !matches!(ast.statements().get(*branch).ok()?.payload(),
                Statement::ControlBody { elements } | Statement::Block { elements } if elements.is_empty())
        {
            return None;
        }
        let observer = match ast.statements().get(*then_branch).ok()?.payload() {
            Statement::Expression { .. } => *then_branch,
            Statement::ControlBody { elements } | Statement::Block { elements } => {
                let [one] = elements.as_slice() else {
                    return None;
                };
                *one
            }
            _ => return None,
        };
        let Statement::Expression { expression } = ast.statements().get(observer).ok()?.payload()
        else {
            return None;
        };
        let Expression::Call { arguments, .. } = ast.expressions().get(*expression).ok()?.payload()
        else {
            return None;
        };
        let [arg] = arguments.as_slice() else {
            return None;
        };
        let root = self.reference(arg.value)?;
        let var = inputs
            .names
            .names()
            .source_units()
            .get(root.source_unit().index())?
            .resolution()
            .symbols()
            .get(root.symbol().index())?;
        if root.source_unit() != inputs.source_unit
            || var.kind() != SymbolKind::Variable
            || var.span() != *name
            || self.symbol_type(root) != Some(string)
            || inputs
                .owned
                .formed_owned_locals()
                .binary_search(&root)
                .is_err()
        {
            return None;
        }
        let (call, operand) = self.named_borrow_statement(observer, root, string, false)?;
        let descriptor = inputs.typed.call(call)?;
        let UnitCallTarget::Declaration(target) = descriptor.target() else {
            return None;
        };
        let site = inputs.source_plan.call_site(inputs.source_token, call)?;
        let key = site.dispatch_key()?;
        if !self.unit(self.c(descriptor.return_type()))
            || key.target() != UnitCallableTarget::Declaration(target)
            || !site.delegation().is_empty()
            || key.is_specialized()
            || !inputs.function_ids.contains_key(key)
            || !inputs.owned.call_site_was_entered(call)
            || inputs.owned.call_may_dispatch(call) != Some(true)
            || !inputs.owned.call_argument_completed(operand)
            || inputs.typed.expression_falls_through(call) != Some(true)
        {
            return None;
        }
        let index = inputs.drop_index?;
        let loans = inputs.owned.loans();
        let loan = index.exact_call_loan(call, operand, loans)?;
        let taken = UnitDropPoint::CallReturn(call);
        let skipped = UnitDropPoint::BranchExit { control, branch: 1 };
        let ends = inputs.owned.direct_call_loan_ends();
        let drops = inputs.owned.drops();
        let [row] = index.direct_call_end_rows(taken, ends) else {
            return None;
        };
        let end = ends.get(*row)?;
        if index.call_loan_count(call, loans) != 1
            || index.direct_call_end_count(call, ends) != 1
            || !Self::named_loan_matches(loan, root)
            || end.loan() != loan
            || end.point() != taken
            || end.preceding_drops() != 0
            || end.preceding_call_loan_ends() != 0
            || !index.direct_call_end_rows(skipped, ends).is_empty()
        {
            return None;
        }
        for point in [taken, skipped] {
            let [row] = index.emission_rows(point, drops) else {
                return None;
            };
            let drop = drops.get(*row)?;
            if drop.point() != point
                || drop.target() != UnitDropTarget::Named(root)
                || drop.value_origin() != *name
                || drop.is_conditional_temporary()
            {
                return None;
            }
        }
        Some(())
    }
}
