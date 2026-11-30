//! The exact sealed terminal same-root replacement; no callable value crosses the join.
use super::*;

impl Builder<'_, '_> {
    pub(in crate::ssa::refine::build) fn lower_common_backing(
        &mut self,
        scope: UnitStatementId,
        statements: &[StatementId],
        plan: crate::ssa::refine::common_backing_preflight::CommonBackingPreflight,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let receipt = self
            .inputs
            .owned
            .common_backing_cleanup(scope)
            .ok_or_else(missing)?;
        let [first, middle, last] = *statements else {
            return Err(missing());
        };
        let unit = self.inputs.source_unit;
        let (binder, source) = receipt.owners();
        let [assignment, rhs, _] = receipt.points();
        let last_call = plan.final_call;
        let [old, left, right] = plan.formations.map(|(id, _, _)| id);
        let arms = receipt.branches();
        let ordinals = plan.drops;
        let ast = self.inputs.parsed.ast();
        let stmt = |id| ast.statements().get(id).map_err(|_| missing());
        if [arms[0][0], arms[1][0]] != [left, right]
            || !self.bindings.contains_key(&source)
            || receipt.statements()
                != [first, middle, last].map(|id| UnitStatementId::new(unit, id))
            || self.unit(self.alias_initializer_with_kind(first, VariableKind::Var, span)?) != old
            || self.unit(self.alias_initializer(last, span)?) != last_call
            || !matches!(stmt(middle)?.payload(), Statement::Expression { expression } if *expression == assignment.expression())
            || !self.loops.is_empty()
            || !self.active_views.is_empty()
            || !self.pending_views.is_empty()
            || !self.pending_call_loans.is_empty()
        {
            return Err(missing());
        }
        let (
            Expression::Assignment {
                target,
                value,
                operator: AssignmentOperator::Assign,
                ..
            },
            _,
        ) = self.node(assignment.expression())?
        else {
            return Err(missing());
        };
        let (Expression::Name, target_span) = self.node(target)? else {
            return Err(missing());
        };
        let desc = self
            .inputs
            .typed
            .assignment(assignment)
            .ok_or_else(missing)?;
        if self.reference(target_span)? != binder
            || self.unit(self.ungrouped_expr(value)?) != rhs
            || desc.target() != self.unit(target)
            || desc.value() != self.unit(value)
            || !desc.falls_through()
        {
            return Err(missing());
        }

        let (rhs_node, rhs_span) = self.node(rhs.expression())?;
        let (condition, bodies) = alias_if(&rhs_node).ok_or_else(missing)?;
        let last_span = self.replacement_call_span(last_call, binder, span)?;
        let old_rows = self.collect_drops(UnitDropPoint::AfterExpression(rhs));
        let suffix_rows = self.collect_drops(UnitDropPoint::CallReturn(last_call));
        if !matches!(old_rows.as_slice(), [(ordinal, ..)] if *ordinal == ordinals[0])
            || !matches!(suffix_rows.as_slice(), [(f, ..), (xs, ..)] if [*f, *xs] == [ordinals[1], ordinals[2]])
        {
            return Err(missing());
        }
        let old_slot = self.form_callable(old.expression(), self.node(old.expression())?.1)?;
        let branches = [self.body.block(), self.body.block()];
        let join = self.body.block();
        self.condition_for_control(condition, branches[0], branches[1], rhs_span)?;
        for (index, [fresh, old_call, result]) in arms.into_iter().enumerate() {
            let mark = self.enter(branches[index]);
            let (Statement::ControlBody { elements } | Statement::Block { elements }) =
                stmt(bodies[index])?.payload()
            else {
                return Err(missing());
            };
            let [form, observe, tail] = elements.as_slice() else {
                return Err(missing());
            };
            if self.unit(self.alias_initializer(*form, span)?) != fresh
                || self.unit(self.alias_initializer(*observe, span)?) != old_call
                || !matches!(stmt(*tail)?.payload(), Statement::Expression { expression }
                    if self.ungrouped_expr(*expression).is_ok_and(|tail| self.unit(tail) == result))
                || [
                    UnitDropPoint::BranchEntry {
                        control: rhs,
                        branch: index,
                    },
                    UnitDropPoint::BranchExit {
                        control: rhs,
                        branch: index,
                    },
                    UnitDropPoint::CallReturn(old_call),
                ]
                .iter()
                .any(|point| !self.collect_drops(*point).is_empty())
            {
                return Err(missing());
            }
            let prior_span = self.replacement_call_span(old_call, binder, span)?;
            let current =
                self.form_callable(fresh.expression(), self.node(fresh.expression())?.1)?;
            self.push(
                ROp::CallableInvoke {
                    callable: old_slot,
                    arguments: vec![],
                },
                vec![],
                prior_span,
            )?;
            self.push(ROp::Drop { owner: old_slot }, vec![], rhs_span)?;
            self.push(
                ROp::CallableInvoke {
                    callable: current,
                    arguments: vec![],
                },
                vec![],
                last_span,
            )?;
            self.push(ROp::Drop { owner: current }, vec![], last_span)?;
            self.temporaries.remove(&fresh);
            // Both concrete closures release their own actual captures through normal Drop.
            // Only then can the common owner be destroyed, using its authentic named row.
            self.emit_drops(&suffix_rows[1..])?;
            self.leave(mark, span)?;
            self.goto(join, span)?;
        }
        self.temporaries.remove(&old);
        self.finish_drops(&old_rows);
        self.finish_drops(&suffix_rows);
        let mark = self.enter(join);
        self.leave_unclaimed(mark, span)?;
        Ok(Lowered::Unit)
    }
}
