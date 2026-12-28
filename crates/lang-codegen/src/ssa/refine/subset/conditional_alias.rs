use super::super::conditional_alias::{alias_if, conditional_alias_split};
use super::*;
use lang_frontend::type_checking::UnitStatementId;

impl Checker<'_, '_> {
    pub(super) fn retained_alias_scope(
        &mut self,
        scope: UnitStatementId,
        elements: &[StatementId],
    ) -> bool {
        let Some(proof) = self.inputs.owned.retained_alias_cleanup(scope).cloned() else {
            return false;
        };
        let Some(shape) =
            super::super::conditional_alias::retained_shape(self.inputs, scope, elements, &proof)
        else {
            return false;
        };
        for statement in proof.prelude() {
            if !self.statement(statement.statement()) {
                return false;
            }
        }
        for ((_, holder), (formation, root)) in proof.preformed().into_iter().zip(proof.arms()) {
            if self.shared_capture_bindings.get(&holder) != Some(&formation)
                || !self.known.contains(&root)
            {
                return false;
            }
        }
        let check_call =
            |checker: &mut Self, site: super::super::conditional_alias::RetainedCallShape| {
                checker.expression(site.scalar)
                    && checker.reference(site.callback) == Some(proof.bindings().1)
                    && checker.call(site.call.expression(), &[site.scalar, site.callback])
            };
        let ok = self.expression(shape.condition)
            && proof
                .between()
                .iter()
                .all(|statement| self.statement(statement.statement()))
            && shape.first.is_none_or(|(site, print)| {
                check_call(self, site) && self.statement(print.statement())
            })
            && check_call(self, shape.terminal)
            && proof
                .suffix()
                .iter()
                .all(|statement| self.statement(statement.statement()));
        self.migrated |= ok;
        ok
    }

    pub(super) fn previous_choice_scope(
        &mut self,
        scope: UnitStatementId,
        elements: &[StatementId],
        plan: &crate::ssa::unit_lower::closure::previous_choice_preflight::Caller,
    ) -> bool {
        let proof = &plan.proof;
        let ok = scope == proof.scope()
            && elements
                .iter()
                .copied()
                .eq(proof.statements().map(UnitStatementId::statement))
            && proof.controls().into_iter().all(|id| {
                self.inputs
                    .parsed
                    .ast()
                    .expressions()
                    .get(id.expression())
                    .ok()
                    .and_then(|node| alias_if(node.payload()))
                    .is_some_and(|(scalar, _)| self.expression(scalar))
            })
            && proof
                .arms()
                .into_iter()
                .all(|id| self.callable_value_expr(id.expression()))
            && self.inputs.typed.call(proof.call()).is_some_and(|d| {
                d.target() == lang_frontend::type_checking::UnitCallTarget::FunctionValue
                    && !d.aborts()
                    && d.arguments().is_empty()
            });
        self.migrated |= ok;
        ok
    }

    pub(super) fn previous_pick_scope(
        &mut self,
        scope: UnitStatementId,
        elements: &[StatementId],
    ) -> bool {
        let Some(receipt) = self.inputs.owned.previous_pick_cleanup(scope) else {
            return false;
        };
        let [root, _, _, _] = receipt.symbols();
        let (prior, wrapper) = receipt.formations();
        let (split, call) = receipt.points();
        let selector = self
            .inputs
            .parsed
            .ast()
            .expressions()
            .get(split.expression())
            .ok()
            .and_then(|node| alias_if(node.payload()))
            .map(|(condition, _)| condition);
        // The nested invocation derives its provenance from the caller-created
        // View. The ultimate g/prior dispatch is emitted per arm, not as a
        // heterogenous f value in the normal subtype.
        let ok = receipt.scope() == scope
            && elements.iter().copied().eq(receipt.statements().map(UnitStatementId::statement))
            && [prior, wrapper, split, call].iter().all(|id| id.source_unit() == self.inputs.source_unit)
            && self.known.contains(&root)
            && selector.is_some_and(|selector| self.expression(selector))
            && self.callable_value_expr(prior.expression())
            && self.inputs.callables.get(&wrapper).is_some_and(|plan|
                matches!(plan.captures.as_slice(), [capture] if capture.captured_view.is_some()))
            && self.inputs.typed.call(call).is_some_and(|d|
                d.target() == lang_frontend::type_checking::UnitCallTarget::FunctionValue
                    && !d.aborts() && d.arguments().is_empty());
        self.migrated |= ok;
        ok
    }

    pub(super) fn conditional_alias_scope(
        &mut self,
        scope: UnitStatementId,
        elements: &[StatementId],
    ) -> bool {
        let Some(receipt) = self.inputs.owned.conditional_alias_cleanup(scope) else {
            return false;
        };
        if receipt.scope() != scope
            || !elements
                .iter()
                .copied()
                .eq(receipt.ordered_statements().map(UnitStatementId::statement))
        {
            return false;
        }
        let (split, call) = receipt.points();
        let arms = receipt.arms();
        if let Some(holders) = receipt.preformed() {
            if receipt.view_end().is_none()
                || self.inputs.drop_index.is_none()
                || receipt.skipped_holders().is_none()
                || receipt.alias_statement().is_some()
                || receipt.prefix().is_some()
            {
                return false;
            }
            for ((statement, binding), (formation, _)) in holders.into_iter().zip(arms) {
                if !self.statement(statement.statement())
                    || self.shared_capture_bindings.get(&binding) != Some(&formation)
                {
                    return false;
                }
            }
        }
        let argument = receipt.view_end().map(|view| view.argument().expression());
        let values = argument.as_slice();
        if split.source_unit() != self.inputs.source_unit
            || call.source_unit() != self.inputs.source_unit
            || !self.call(call.expression(), values)
        {
            return false;
        }
        if let Some((_, earlier)) = receipt.prefix()
            && (earlier.source_unit() != self.inputs.source_unit
                || receipt.view_end().is_some()
                || !self.call(earlier.expression(), &[]))
        {
            return false;
        }
        if let Some((statement, _)) = receipt.prefix()
            && matches!(
                self.inputs
                    .parsed
                    .ast()
                    .statements()
                    .get(statement.statement())
                    .ok()
                    .map(|node| node.payload()),
                Some(lang_frontend::parser::Statement::For { .. })
            )
            && super::super::conditional_alias::alias_loop_prefix(self.inputs, statement).is_none()
        {
            return false;
        }
        let Ok(node) = self
            .inputs
            .parsed
            .ast()
            .expressions()
            .get(split.expression())
        else {
            return false;
        };
        let Some((condition, _)) = conditional_alias_split(receipt, node.payload()) else {
            return false;
        };
        let ok = self.expression(condition)
            && arms.into_iter().all(|(formation, source)| {
                formation.source_unit() == self.inputs.source_unit
                    && self.known.contains(&source)
                    && self.callable_value_expr(formation.expression())
            });
        self.migrated |= ok;
        ok
    }
    pub(super) fn nested_callable_scope(
        &mut self,
        scope: UnitStatementId,
        elements: &[StatementId],
    ) -> bool {
        let Some(receipt) = self.inputs.owned.nested_callable_cleanup(scope) else {
            return false;
        };
        if receipt.scope() != scope
            || !elements
                .iter()
                .copied()
                .eq(receipt.statements().map(UnitStatementId::statement))
        {
            return false;
        }
        let (_, call, _) = receipt.terminal();
        if call.source_unit() != self.inputs.source_unit || !self.call(call.expression(), &[]) {
            return false;
        }
        let ok = receipt.controls().into_iter().all(|control| {
            control.source_unit() == self.inputs.source_unit
                && self
                    .inputs
                    .parsed
                    .ast()
                    .expressions()
                    .get(control.expression())
                    .ok()
                    .and_then(|node| alias_if(node.payload()))
                    .is_some_and(|(condition, _)| self.expression(condition))
        }) && receipt.formations().into_iter().all(|(formation, source)| {
            formation.source_unit() == self.inputs.source_unit
                && self.known.contains(&source)
                && self.callable_value_expr(formation.expression())
        });
        self.migrated |= ok;
        ok
    }
    pub(super) fn owned_conditional_alias_scope(
        &mut self,
        scope: UnitStatementId,
        elements: &[StatementId],
    ) -> bool {
        let Some(receipt) = self.inputs.owned.owned_conditional_alias_cleanup(scope) else {
            return false;
        };
        if receipt.scope() != scope
            || !elements
                .iter()
                .copied()
                .eq(receipt.statements().map(UnitStatementId::statement))
        {
            return false;
        }
        let (split, call) = receipt.points();
        let selector = self
            .inputs
            .parsed
            .ast()
            .expressions()
            .get(split.expression())
            .ok()
            .and_then(|node| alias_if(node.payload()))
            .map(|(condition, _)| condition);
        let ok = split.source_unit() == self.inputs.source_unit
            && call.source_unit() == self.inputs.source_unit
            && selector.is_some_and(|selector| self.expression(selector))
            && receipt.idle_provider().is_none_or(|provider| {
                super::super::conditional_alias::owned_idle_provider(self.inputs, provider)
                    .is_some()
            })
            && self.call(call.expression(), &[])
            && receipt
                .captures()
                .into_iter()
                .all(|(formation, field, source, _)| {
                    field == 0
                        && formation.source_unit() == self.inputs.source_unit
                        && self.known.contains(&source)
                        && self.callable_value_expr(formation.expression())
                });
        self.migrated |= ok;
        ok
    }
    pub(super) fn replacement_choice_scope(
        &mut self,
        scope: UnitStatementId,
        elements: &[StatementId],
    ) -> bool {
        let Some(receipt) = self.inputs.owned.replacement_choice_cleanup(scope) else {
            return false;
        };
        if receipt.scope() != scope
            || !elements
                .iter()
                .copied()
                .eq(receipt.statements().map(UnitStatementId::statement))
        {
            return false;
        }
        let (_, _, rhs, final_call) = receipt.points();
        let (old, root) = receipt.old_formation();
        let selector = self
            .inputs
            .parsed
            .ast()
            .expressions()
            .get(rhs.expression())
            .ok()
            .and_then(|node| alias_if(node.payload()))
            .map(|(condition, _)| condition);
        let ok = [old, rhs, final_call]
            .iter()
            .all(|id| id.source_unit() == self.inputs.source_unit)
            && self.known.contains(&root)
            && self.callable_value_expr(old.expression())
            && selector.is_some_and(|selector| self.expression(selector))
            && self.call(final_call.expression(), &[])
            && receipt
                .branches()
                .into_iter()
                .all(|(call, _, formation, source)| {
                    call.source_unit() == self.inputs.source_unit
                        && formation.source_unit() == self.inputs.source_unit
                        && self.known.contains(&source)
                        && self.call(call.expression(), &[])
                        && self.callable_value_expr(formation.expression())
                });
        self.migrated |= ok;
        ok
    }
    pub(super) fn common_backing_replacement_scope(
        &mut self,
        scope: UnitStatementId,
        elements: &[StatementId],
    ) -> bool {
        let Some(receipt) = self.inputs.owned.common_backing_cleanup(scope) else {
            return false;
        };
        let Some(plan) = super::super::common_backing_preflight::inspect(self.inputs) else {
            return false;
        };
        let (_, backing) = receipt.owners();
        let [_, rhs, _] = receipt.points();
        let selector = self
            .inputs
            .parsed
            .ast()
            .expressions()
            .get(rhs.expression())
            .ok()
            .and_then(|node| alias_if(node.payload()))
            .map(|(selector, _)| selector);
        let ok = elements
            .iter()
            .copied()
            .eq(receipt.statements().map(UnitStatementId::statement))
            && self.known.contains(&backing)
            && selector.is_some_and(|selector| self.expression(selector))
            && self.call(plan.final_call.expression(), &[])
            && receipt
                .branches()
                .iter()
                .all(|[_, call, _]| self.call(call.expression(), &[]))
            && plan
                .formations
                .into_iter()
                .all(|(id, _, _)| self.callable_value_expr(id.expression()));
        self.migrated |= ok;
        ok
    }
}

impl Checker<'_, '_> {
    pub(super) fn retained_map_scope(
        &mut self,
        scope: UnitStatementId,
        elements: &[StatementId],
    ) -> bool {
        let Some(plan) = self
            .inputs
            .source_plan
            .retained_map_choice(self.inputs.source_token, scope)
        else {
            return false;
        };
        let receipt = plan.receipt();
        let Some((condition, _)) = super::super::conditional_alias::retained_map_shape(
            self.inputs,
            scope,
            elements,
            receipt,
            plan.tokens(),
        ) else {
            return false;
        };
        for statement in receipt.ordered_statements().take(2) {
            if !self.statement(statement.statement()) {
                return false;
            }
        }
        for holder in receipt.holders() {
            let (_, symbol, formation, root, _, _) = holder.identities();
            if self.shared_capture_bindings.get(&symbol) != Some(&formation)
                || !self.known.contains(&root)
            {
                return false;
            }
        }
        if !self.expression(condition) || !self.known.contains(&receipt.receiver()) {
            return false;
        }
        for site in receipt.sites() {
            let (_, call) = site.call();
            let [receiver, key, _] = site.operands();
            let (result, (guard, _, _), _) = site.continuation();
            let Some(descriptor) = self.inputs.typed.map_with_value(call) else {
                return false;
            };
            let Some(map_ty) = self.expression_type_of(receiver) else {
                return false;
            };
            if self.map_kv(map_ty) != Some((descriptor.key_type(), descriptor.value_type()))
                || self.named_map_owner(receiver.expression(), map_ty, true)
                    != Some(receipt.receiver())
                || !self.map_query_key(key.expression(), descriptor.key_type())
                || !self.known.insert(result)
                || !self.statement(guard.statement())
            {
                return false;
            }
        }
        let ok = receipt
            .roots()
            .iter()
            .all(|root| self.statement(root.identities().1.statement()));
        self.migrated |= ok;
        ok
    }
}
