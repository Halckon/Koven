//! An exact replacement continuation: acquire new before destroying old.
mod common_backing;
use super::*;
use lang_frontend::{ownership_checking::UnitReplacementChoiceCleanup, parser::AssignmentOperator};

impl Builder<'_, '_> {
    pub(in crate::ssa::refine::build) fn lower_replacement_choice(
        &mut self,
        scope: UnitStatementId,
        statements: &[StatementId],
        receipt: &UnitReplacementChoiceCleanup,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let [first, middle, last] = *statements else {
            return Err(missing());
        };
        let (root, assignment, rhs, final_call) = receipt.points();
        let (old, old_source) = receipt.old_formation();
        let source_unit = self.inputs.source_unit;
        if receipt.scope() != scope
            || receipt.statements()
                != [first, middle, last].map(|id| UnitStatementId::new(source_unit, id))
            || [assignment, rhs, final_call, old]
                .iter()
                .any(|id| id.source_unit() != source_unit)
            || self.unit(self.alias_initializer_with_kind(first, VariableKind::Var, span)?) != old
            || self.unit(self.alias_initializer(last, span)?) != final_call
            || !self.loops.is_empty()
            || !self.active_views.is_empty()
            || !self.pending_views.is_empty()
            || !self.pending_call_loans.is_empty()
        {
            return Err(missing());
        }
        let middle = self
            .inputs
            .parsed
            .ast()
            .statements()
            .get(middle)
            .map_err(|_| missing())?;
        if !matches!(middle.payload(),Statement::Expression{expression} if *expression==assignment.expression())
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
        if self.reference(target_span)? != root
            || self.unit(self.ungrouped_expr(value)?) != rhs
            || desc.expression() != assignment
            || desc.target() != self.unit(target)
            || desc.value() != self.unit(value)
            || !desc.falls_through()
        {
            return Err(missing());
        }
        let final_span = self.replacement_call_span(final_call, root, span)?;
        let (rhs_node, rhs_span) = self.node(rhs.expression())?;
        let (condition, bodies) = alias_if(&rhs_node).ok_or_else(missing)?;
        let old_point = UnitDropPoint::AfterExpression(rhs);
        let final_point = UnitDropPoint::CallReturn(final_call);
        let old_rows = self.collect_drops(old_point);
        let old_expected = receipt.old();
        let final_expected = receipt.final_environment();
        let final_rows = self.collect_drops(final_point);
        if !exact_rows(self, &old_rows, old_expected)
            || old_expected[0].point() != old_point
            || old_expected[1].point() != old_point
            || old_expected[0].target() != UnitDropTarget::Named(root)
            || old_expected[1].target() != UnitDropTarget::Named(old_source)
            || final_expected.point() != final_point
            || final_expected.target() != UnitDropTarget::Named(root)
            || !exact_rows(self, &final_rows, &[final_expected])
            || !self.shared_replacement_formation(old, old_source)
        {
            return Err(missing());
        }

        // f is formed before testing the selector. Its concrete value stays live on both edges.
        let old_slot = self.form_callable(old.expression(), self.node(old.expression())?.1)?;
        let blocks = [self.body.block(), self.body.block()];
        let join = self.body.block();
        self.condition_for_control(condition, blocks[0], blocks[1], rhs_span)?;
        let arms = receipt.branches();
        if arms[0].2 == arms[1].2
            || arms[0].3 == arms[1].3
            || arms.iter().any(|arm| arm.3 == old_source || arm.2 == old)
        {
            return Err(missing());
        }
        for (index, (old_call, result, formation, source)) in arms.into_iter().enumerate() {
            let mark = self.enter(blocks[index]);
            let body = self
                .inputs
                .parsed
                .ast()
                .statements()
                .get(bodies[index])
                .map_err(|_| missing())?;
            let (Statement::ControlBody { elements } | Statement::Block { elements }) =
                body.payload()
            else {
                return Err(missing());
            };
            let [observe, form, tail] = elements.as_slice() else {
                return Err(missing());
            };
            let tail = self
                .inputs
                .parsed
                .ast()
                .statements()
                .get(*tail)
                .map_err(|_| missing())?;
            if self.unit(self.alias_initializer(*observe, span)?) != old_call
                || self.unit(self.alias_initializer(*form, span)?) != formation
                || !matches!(tail.payload(),Statement::Expression{expression}
                    if self.ungrouped_expr(*expression).is_ok_and(|tail|self.unit(tail)==result))
                || !self.shared_replacement_formation(formation, source)
                || !self
                    .collect_drops(UnitDropPoint::CallReturn(old_call))
                    .is_empty()
                || !self
                    .collect_drops(UnitDropPoint::BranchEntry {
                        control: rhs,
                        branch: index,
                    })
                    .is_empty()
            {
                return Err(missing());
            }
            let old_call_span = self.replacement_call_span(old_call, root, span)?;
            let point = UnitDropPoint::BranchExit {
                control: rhs,
                branch: index,
            };
            let exits = self.collect_drops(point);
            let expected = &receipt.exits()[index];
            let unselected = arms[1 - index].3;
            let selected_anchor = expected
                .iter()
                .find(|row| row.target() == UnitDropTarget::Named(source))
                .ok_or_else(missing)?;
            let [
                Action::EndCaptureLoan {
                    closure,
                    source: UnitClosureCaptureSource::Symbol(capture),
                },
                Action::Drop(final_row),
                Action::Drop(backing),
            ] = &receipt.actions()[index]
            else {
                return Err(missing());
            };
            if !exact_rows(self, &exits, expected)
                || !expected.iter().all(|row| row.point() == point)
                || *closure != formation
                || *capture != source
                || *final_row != final_expected
                || backing.point() != final_point
                || backing.target() != selected_anchor.target()
                || backing.value_origin() != selected_anchor.value_origin()
            {
                return Err(missing());
            }
            let unreplaced = exits
                .iter()
                .copied()
                .find(|(_, target, _)| *target == UnitDropTarget::Named(unselected))
                .ok_or_else(missing)?;
            let root_slot = *self.bindings.get(&source).ok_or_else(missing)?;

            self.push(
                ROp::CallableInvoke {
                    callable: old_slot,
                    arguments: Vec::new(),
                },
                Vec::new(),
                old_call_span,
            )?;
            let new_slot =
                self.form_callable(formation.expression(), self.node(formation.expression())?.1)?;
            self.emit_drops(&[unreplaced])?;
            self.finish_drops(&exits);
            // The acquired replacement remains live while the old environment ends its capture.
            self.push(ROp::Drop { owner: old_slot }, Vec::new(), rhs_span)?;
            self.emit_drops(&old_rows[1..])?;
            // Do not globally consume old rows yet: each mutually exclusive branch emits them.
            self.push(
                ROp::CallableInvoke {
                    callable: new_slot,
                    arguments: Vec::new(),
                },
                Vec::new(),
                final_span,
            )?;
            self.push(ROp::Drop { owner: new_slot }, Vec::new(), final_span)?;
            self.temporaries.remove(&formation);
            self.sync_dead();
            if !self.dead.insert(source) {
                return Err(missing());
            }
            self.push(ROp::Drop { owner: root_slot }, Vec::new(), final_span)?;
            self.leave(mark, span)?;
            self.goto(join, span)?;
        }
        self.temporaries.remove(&old);
        self.finish_drops(&old_rows);
        self.finish_drops(&final_rows);
        let mark = self.enter(join);
        self.leave_unclaimed(mark, span)?;
        Ok(Lowered::Unit)
    }

    fn shared_replacement_formation(
        &self,
        formation: UnitExpressionId,
        source: UnitSymbolId,
    ) -> bool {
        self.inputs.callables.get(&formation).is_some_and(|plan|matches!(plan.captures.as_slice(),[capture]
            if capture.symbol==source && capture.mode==ClosureCaptureMode::Shared && capture.effect==ClosureCaptureEffect::Borrow))
    }
    fn replacement_call_span(
        &self,
        id: UnitExpressionId,
        root: UnitSymbolId,
        span: Span,
    ) -> Result<Span, LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let (
            Expression::Call {
                callee, arguments, ..
            },
            call_span,
        ) = self.node(id.expression())?
        else {
            return Err(missing());
        };
        let (Expression::Name, name) = self.node(self.ungrouped_expr(callee)?)? else {
            return Err(missing());
        };
        let desc = self.inputs.typed.call(id).ok_or_else(missing)?;
        if id.source_unit() != self.inputs.source_unit
            || self.reference(name)? != root
            || !arguments.is_empty()
            || !desc.arguments().is_empty()
            || desc.target() != UnitCallTarget::FunctionValue
            || desc.receiver().is_some()
            || desc.borrow_return().is_some()
            || desc.aborts()
            || !self.is_unit(self.expression_type(id.expression())?)
        {
            return Err(missing());
        }
        Ok(call_span)
    }
}

fn exact_rows(
    builder: &Builder<'_, '_>,
    rows: &[(usize, UnitDropTarget, Span)],
    facts: &[UnitDropFact],
) -> bool {
    rows.len() == facts.len()
        && rows.iter().zip(facts).all(|((ordinal, _, _), fact)| {
            builder.inputs.exact_drop_ordinal(fact) == Some(*ordinal)
        })
}
