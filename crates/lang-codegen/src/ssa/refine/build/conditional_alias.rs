//! Continue the one proven immutable alias and terminal call separately in each arm.
mod owned;
mod replacement;
mod retained;

use super::super::conditional_alias::{alias_if, conditional_alias_split};
use super::*;
use crate::ssa::model::FunctionId;
use lang_frontend::{
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, UnitClosureCaptureSource,
        UnitConditionalAliasCleanup, UnitDropFact, UnitIterationCleanupAction as Action,
        UnitLoanTarget, UnitNestedCallableCleanup,
    },
    parser::{Item, VariableKind},
    type_checking::UnitCallTarget,
};

type PriorCallLoop = (StatementId, ExpressionId, StatementId);

struct Leaf<'a> {
    holder: Option<UnitSymbolId>,
    formation: UnitExpressionId,
    source: UnitSymbolId,
    exit: UnitDropPoint,
    expected: &'a [UnitDropFact],
    sources: &'a [UnitSymbolId],
    actions: &'a [Action; 3],
    prior_call: Option<(Span, Option<PriorCallLoop>)>,
}

type Borrowed = (FunctionId, SsaTypeId, Span);

impl Builder<'_, '_> {
    pub(super) fn lower_conditional_alias(
        &mut self,
        scope: UnitStatementId,
        statements: &[StatementId],
        receipt: &UnitConditionalAliasCleanup,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let [first, invoke] = receipt.statements().map(UnitStatementId::statement);
        let (split, call) = receipt.points();
        let (initial, chosen) = receipt.bindings();
        if receipt.scope() != scope
            || !receipt.ordered_statements().eq(statements
                .iter()
                .copied()
                .map(|id| UnitStatementId::new(self.inputs.source_unit, id)))
            || (initial != chosen) != receipt.alias_statement().is_some()
            || !self.loops.is_empty()
            || !self.active_views.is_empty()
            || !self.pending_views.is_empty()
            || !self.pending_call_loans.is_empty()
        {
            return Err(missing());
        }
        let first_leaf = if let Some(alias) = receipt.alias_statement() {
            let alias_leaf = self.alias_initializer(alias.statement(), span)?;
            let (Expression::Name, alias_span) = self.node(alias_leaf)? else {
                return Err(missing());
            };
            if self.reference(alias_span)? != initial {
                return Err(missing());
            }
            self.alias_initializer(first, span)?
        } else if receipt.view_end().is_some() {
            // Direct Borrow: the receipt ties the actual view to this val,
            // and each branch keeps its own concrete closure up to view end.
            if receipt.prefix().is_some() || receipt.when_condition().is_some() {
                return Err(missing());
            }
            self.alias_initializer(first, span)?
        } else {
            if receipt.prefix().is_none() || receipt.when_condition().is_some() {
                return Err(missing());
            }
            self.alias_initializer_with_kind(first, VariableKind::Var, span)?
        };
        let call_leaf = self.alias_initializer(invoke, span)?;
        let (
            Expression::Call {
                arguments, callee, ..
            },
            call_span,
        ) = self.node(call_leaf)?
        else {
            return Err(missing());
        };
        let descriptor = self.inputs.typed.call(call).ok_or_else(missing)?;
        if self.unit(first_leaf) != split
            || self.unit(call_leaf) != call
            || descriptor.receiver().is_some()
            || descriptor.aborts()
            || !self.is_unit(self.expression_type(call_leaf)?)
        {
            return Err(missing());
        }
        let borrowed = if let Some(loan) = receipt.view_end() {
            let [operand] = arguments.as_slice() else {
                return Err(missing());
            };
            let [parameter] = descriptor.arguments() else {
                return Err(missing());
            };
            let (Expression::Name, chosen_span) = self.node(self.ungrouped_expr(operand.value)?)?
            else {
                return Err(missing());
            };
            if !matches!(
                descriptor.target(),
                UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
            ) || self.reference(chosen_span)? != chosen
                || loan.call() != call
                || loan.argument() != self.unit(operand.value)
                || loan.kind() != lang_frontend::ownership_checking::LoanKind::Shared
                || !matches!(loan.target(), UnitLoanTarget::Place(place) if place.root() == chosen && place.is_root())
                || parameter.mode() != ParameterMode::Borrow
                || parameter.parameter_index() != 0
                || parameter.argument_index() != 0
            {
                return Err(missing());
            }
            let view = *self
                .inputs
                .views
                .get(&self.c(parameter.parameter_type()))
                .ok_or_else(missing)?;
            let callee = *self
                .inputs
                .source_plan
                .call_site(self.inputs.source_token, call)
                .and_then(|site| site.dispatch_key())
                .and_then(|key| self.inputs.function_ids.get(key))
                .ok_or_else(missing)?;
            Some((callee, view, chosen_span))
        } else {
            let (Expression::Name, callee_span) = self.node(self.ungrouped_expr(callee)?)? else {
                return Err(missing());
            };
            if self.reference(callee_span)? != chosen
                || !arguments.is_empty()
                || descriptor.target() != UnitCallTarget::FunctionValue
            {
                return Err(missing());
            }
            None
        };

        let prior_call = if let Some((statement, earlier)) = receipt.prefix() {
            let is_loop = matches!(
                self.inputs
                    .parsed
                    .ast()
                    .statements()
                    .get(statement.statement())
                    .ok()
                    .map(|node| node.payload()),
                Some(lang_frontend::parser::Statement::For { .. })
            );
            if receipt.alias_statement().is_none() && !is_loop {
                return Err(missing());
            }
            let (call_statement, loop_inputs) = if is_loop {
                let (source, body, call_statement) =
                    super::super::conditional_alias::alias_loop_prefix(self.inputs, statement)
                        .ok_or_else(missing)?;
                if !self
                    .collect_drops(UnitDropPoint::AfterStatement(UnitStatementId::new(
                        self.inputs.source_unit,
                        body,
                    )))
                    .is_empty()
                    || !self
                        .collect_drops(UnitDropPoint::LoopExit(statement))
                        .is_empty()
                {
                    return Err(missing());
                }
                (call_statement, Some((statement.statement(), source, body)))
            } else {
                (statement.statement(), None)
            };
            let expression = self.alias_initializer(call_statement, span)?;
            let (
                Expression::Call {
                    callee, arguments, ..
                },
                span,
            ) = self.node(expression)?
            else {
                return Err(missing());
            };
            let (Expression::Name, callee_span) = self.node(self.ungrouped_expr(callee)?)? else {
                return Err(missing());
            };
            let earlier_descriptor = self.inputs.typed.call(earlier).ok_or_else(missing)?;
            if self.unit(expression) != earlier
                || earlier == call
                || borrowed.is_some()
                || self.reference(callee_span)? != chosen
                || !arguments.is_empty()
                || earlier_descriptor.target() != UnitCallTarget::FunctionValue
                || earlier_descriptor.aborts()
                || earlier_descriptor.receiver().is_some()
                || !earlier_descriptor.arguments().is_empty()
                || !self.is_unit(self.expression_type(expression)?)
                || !self
                    .collect_drops(UnitDropPoint::CallReturn(earlier))
                    .is_empty()
                || !self
                    .collect_drops(UnitDropPoint::AfterStatement(statement))
                    .is_empty()
            {
                return Err(missing());
            }
            Some((span, loop_inputs))
        } else {
            None
        };

        let (split_expression, split_span) = self.node(split.expression())?;
        let (condition, bodies) =
            conditional_alias_split(receipt, &split_expression).ok_or_else(missing)?;
        let (flat, actions) = receipt.terminal();
        let point = UnitDropPoint::CallReturn(call);
        let terminal_rows = self.collect_drops(point);
        let terminal = self.inputs.exact_drop_ordinal(&flat).ok_or_else(missing)?;
        if flat.point() != point
            || flat.target() != UnitDropTarget::Named(chosen)
            || !matches!(terminal_rows.as_slice(), [(ordinal, _, _)] if *ordinal == terminal)
        {
            return Err(missing());
        }
        let arms = receipt.arms();
        if arms[0].0 == arms[1].0 || arms[0].1 == arms[1].1 {
            return Err(missing());
        }
        if let Some(holders) = receipt.preformed() {
            if borrowed.is_none()
                || self.inputs.drop_index.is_none()
                || receipt.alias_statement().is_some()
                || prior_call.is_some()
                || holders[0].1 == holders[1].1
            {
                return Err(missing());
            }
            // Execute both declarations before evaluating the selector. Re-forming
            // a lambda in an arm would discard the original loan and owner.
            for ((statement, binding), (formation, _)) in holders.into_iter().zip(arms) {
                if self.unit(self.alias_initializer(statement.statement(), span)?) != formation
                    || self.statement(statement.statement())? != Lowered::Unit
                    || !self.bindings.contains_key(&binding)
                {
                    return Err(missing());
                }
            }
        }
        let sources = arms.map(|(_, source)| source);
        let branches = [self.body.block(), self.body.block()];
        let join = self.body.block();
        if receipt.when_condition().is_some() {
            self.condition_for_selector(condition, branches[0], branches[1])?;
        } else {
            self.condition_for_control(condition, branches[0], branches[1], split_span)?;
        }
        for (index, ((formation, source), branch)) in arms.into_iter().zip(branches).enumerate() {
            let mark = self.enter(branch);
            let enter = UnitDropPoint::BranchEntry {
                control: split,
                branch: index,
            };
            let exit = UnitDropPoint::BranchExit {
                control: split,
                branch: index,
            };
            let leaf = self.single_control_tail(bodies[index], span)?;
            let rows = &receipt.backing_drops()[index];
            let holder = if let Some(holders) = receipt.preformed() {
                let (Expression::Name, name) = self.node(leaf)? else {
                    return Err(missing());
                };
                let binding = holders[index].1;
                let skipped = holders[1 - index].1;
                let entry = self.collect_drops(enter);
                let skipped_row = &receipt.skipped_holders().ok_or_else(missing)?[index];
                if self.reference(name)? != binding
                    || skipped_row.point() != enter
                    || skipped_row.target() != UnitDropTarget::Named(skipped)
                    || rows[0].point() != enter
                    || rows[0].target() != UnitDropTarget::Named(sources[1 - index])
                    || rows[1].point() != exit
                    || !matches!(entry.as_slice(), [(first, _, _), (ordinal, _, _)]
                        if self.inputs.exact_drop_ordinal(skipped_row) == Some(*first)
                            && self.inputs.exact_drop_ordinal(&rows[0]) == Some(*ordinal))
                {
                    return Err(missing());
                }
                self.drops(enter)?;
                Some(binding)
            } else {
                if self.unit(leaf) != formation || !self.collect_drops(enter).is_empty() {
                    return Err(missing());
                }
                None
            };
            self.lower_conditional_callable_leaf(
                Leaf {
                    holder,
                    formation,
                    source,
                    exit,
                    expected: &rows[usize::from(holder.is_some())..],
                    sources: if holder.is_some() {
                        std::slice::from_ref(&source)
                    } else {
                        &sources
                    },
                    actions: &actions[index],
                    prior_call,
                },
                flat,
                borrowed,
                call_span,
            )?;
            self.leave(mark, span)?;
            self.goto(join, span)?;
        }
        let mark = self.enter(join);
        self.leave_unclaimed(mark, span)?;
        self.finish_drops(&terminal_rows);
        Ok(Lowered::Unit)
    }

    fn lower_conditional_callable_leaf(
        &mut self,
        leaf: Leaf<'_>,
        flat: UnitDropFact,
        borrowed: Option<Borrowed>,
        call_span: Span,
    ) -> Result<(), LoweringError> {
        let Leaf {
            holder,
            formation,
            source,
            exit,
            expected,
            sources,
            actions,
            prior_call,
        } = leaf;
        let missing = || error(LoweringErrorKind::MissingFact, call_span);
        let point = flat.point();
        let instance = self.inputs.callables.get(&formation).ok_or_else(missing)?;
        if !matches!(instance.captures.as_slice(), [capture]
                if capture.mode == ClosureCaptureMode::Shared && capture.effect == ClosureCaptureEffect::Borrow && capture.symbol == source)
        {
            return Err(missing());
        }
        let physical = instance.callable;
        let rows = self.collect_drops(exit);
        if rows.len() != expected.len()
            || !rows
                .iter()
                .zip(expected)
                .all(|((ordinal, _, _), row)| self.inputs.exact_drop_ordinal(row) == Some(*ordinal))
        {
            return Err(missing());
        }
        let backing = *self.bindings.get(&source).ok_or_else(missing)?;
        let source_row = expected
            .iter()
            .find(|row| row.target() == UnitDropTarget::Named(source))
            .ok_or_else(missing)?;
        let unselected = rows
            .iter()
            .copied()
            .filter(|(_, target, _)| *target != UnitDropTarget::Named(source))
            .collect::<Vec<_>>();
        if sources.len() != rows.len()
            || unselected.len() + 1 != rows.len()
            || sources.iter().any(|source| {
                rows.iter()
                    .filter(|(_, target, _)| *target == UnitDropTarget::Named(*source))
                    .count()
                    != 1
            })
        {
            return Err(missing());
        }
        let [
            Action::EndCaptureLoan {
                closure,
                source: UnitClosureCaptureSource::Symbol(root),
            },
            Action::Drop(environment),
            Action::Drop(backing_drop),
        ] = actions
        else {
            return Err(missing());
        };
        if *closure != formation
            || *root != source
            || *environment != flat
            || backing_drop.point() != point
            || backing_drop.target() != source_row.target()
            || backing_drop.value_origin() != source_row.value_origin()
        {
            return Err(missing());
        }

        // Formation stays on its original path; no concrete closure reaches the join.
        let chosen_owner = if let Some(binding) = holder {
            let owner = *self.bindings.get(&binding).ok_or_else(missing)?;
            if owner == backing
                || self.body.slots[owner.0] != EntityType::Value(physical)
                || borrowed.is_none()
                || prior_call.is_some()
            {
                return Err(missing());
            }
            owner
        } else {
            self.form_callable(formation.expression(), self.node(formation.expression())?.1)?
        };
        self.emit_drops(&unselected)?;
        self.finish_drops(&rows);
        if let Some((span, loop_inputs)) = prior_call {
            if let Some((statement, source, body)) = loop_inputs {
                let loop_span = self.statement_span(statement)?;
                if self.sequential_for(
                    statement,
                    source,
                    body,
                    loop_span,
                    Some((chosen_owner, span)),
                )? != Lowered::Unit
                {
                    return Err(missing());
                }
            } else {
                self.push(
                    ROp::CallableInvoke {
                        callable: chosen_owner,
                        arguments: Vec::new(),
                    },
                    Vec::new(),
                    span,
                )?;
            }
        }
        if let Some((callee, view, chosen_span)) = borrowed {
            let (lent, loan) =
                self.lend_callable_owner(chosen_owner, physical, view, chosen_span, call_span)?;
            self.push(
                ROp::DirectCall {
                    callee,
                    receiver: None,
                    arguments: vec![lent],
                },
                Vec::new(),
                call_span,
            )?;
            self.end_short_call_loan(lent, call_span)?;
            self.end_short_call_loan(loan, call_span)?;
        } else {
            self.push(
                ROp::CallableInvoke {
                    callable: chosen_owner,
                    arguments: Vec::new(),
                },
                Vec::new(),
                call_span,
            )?;
        }
        if let Some(binding) = holder {
            return self.retire_named_callable(binding, chosen_owner, source, backing, call_span);
        }
        self.push(
            ROp::Drop {
                owner: chosen_owner,
            },
            Vec::new(),
            call_span,
        )?;
        self.temporaries.remove(&formation);
        self.sync_dead();
        if !self.dead.insert(source) {
            return Err(missing());
        }
        self.push(ROp::Drop { owner: backing }, Vec::new(), call_span)?;
        Ok(())
    }

    pub(super) fn lower_nested_callable(
        &mut self,
        scope: UnitStatementId,
        statements: &[StatementId],
        receipt: &UnitNestedCallableCleanup,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let [first, terminal] = *statements else {
            return Err(missing());
        };
        let [outer, inner] = receipt.controls();
        let (binding, call, flat) = receipt.terminal();
        if receipt.scope() != scope
            || receipt.statements()
                != [first, terminal].map(|id| UnitStatementId::new(self.inputs.source_unit, id))
            || [outer, inner, call]
                .iter()
                .any(|id| id.source_unit() != self.inputs.source_unit)
            || self.unit(self.alias_initializer(first, span)?) != outer
            || self.unit(self.alias_initializer(terminal, span)?) != call
            || !self.loops.is_empty()
            || !self.active_views.is_empty()
            || !self.pending_views.is_empty()
            || !self.pending_call_loans.is_empty()
        {
            return Err(missing());
        }
        let (
            Expression::Call {
                callee, arguments, ..
            },
            call_span,
        ) = self.node(call.expression())?
        else {
            return Err(missing());
        };
        let (Expression::Name, binding_span) = self.node(self.ungrouped_expr(callee)?)? else {
            return Err(missing());
        };
        let desc = self.inputs.typed.call(call).ok_or_else(missing)?;
        if !arguments.is_empty()
            || !desc.arguments().is_empty()
            || self.reference(binding_span)? != binding
            || desc.target() != UnitCallTarget::FunctionValue
            || desc.aborts()
            || desc.borrow_return().is_some()
            || desc.receiver().is_some()
            || !self.is_unit(self.expression_type(call.expression())?)
        {
            return Err(missing());
        }
        let (outer_expression, outer_span) = self.node(outer.expression())?;
        let (inner_expression, inner_span) = self.node(inner.expression())?;
        let (outer_condition, [outer_true, outer_false]) =
            alias_if(&outer_expression).ok_or_else(missing)?;
        let (inner_condition, [inner_true, inner_false]) =
            alias_if(&inner_expression).ok_or_else(missing)?;
        if self.unit(self.single_control_tail(outer_true, outer_span)?) != inner
            || !self
                .collect_drops(UnitDropPoint::BranchEntry {
                    control: outer,
                    branch: 0,
                })
                .is_empty()
            || !self
                .collect_drops(UnitDropPoint::BranchExit {
                    control: outer,
                    branch: 0,
                })
                .is_empty()
        {
            return Err(missing());
        }
        let point = UnitDropPoint::CallReturn(call);
        let terminal_rows = self.collect_drops(point);
        let ordinal = self.inputs.exact_drop_ordinal(&flat).ok_or_else(missing)?;
        if flat.point() != point
            || flat.target() != UnitDropTarget::Named(binding)
            || !matches!(terminal_rows.as_slice(), [(index, _, _)] if *index == ordinal)
        {
            return Err(missing());
        }

        let inner_block = self.body.block();
        let leaves = [self.body.block(), self.body.block(), self.body.block()];
        let join = self.body.block();
        self.condition_for_control(outer_condition, inner_block, leaves[2], outer_span)?;
        let mark = self.enter(inner_block);
        self.condition_for_control(inner_condition, leaves[0], leaves[1], inner_span)?;
        self.leave(mark, inner_span)?;
        let formations = receipt.formations();
        let sources = formations.map(|(_, source)| source);
        for (index, (formation, source)) in formations.into_iter().enumerate() {
            let (control, branch) = if index < 2 {
                (inner, index)
            } else {
                (outer, 1)
            };
            let body = [inner_true, inner_false, outer_false][index];
            if self.unit(self.single_control_tail(body, span)?) != formation
                || !self
                    .collect_drops(UnitDropPoint::BranchEntry { control, branch })
                    .is_empty()
            {
                return Err(missing());
            }
            let mark = self.enter(leaves[index]);
            self.lower_conditional_callable_leaf(
                Leaf {
                    holder: None,
                    formation,
                    source,
                    exit: UnitDropPoint::BranchExit { control, branch },
                    expected: &receipt.branch_exits()[index],
                    sources: &sources,
                    actions: &receipt.actions()[index],
                    prior_call: None,
                },
                flat,
                None,
                call_span,
            )?;
            self.leave(mark, span)?;
            self.goto(join, span)?;
        }
        let mark = self.enter(join);
        self.leave_unclaimed(mark, span)?;
        self.finish_drops(&terminal_rows);
        Ok(Lowered::Unit)
    }

    fn alias_initializer(
        &self,
        statement: StatementId,
        span: Span,
    ) -> Result<ExpressionId, LoweringError> {
        self.alias_initializer_with_kind(statement, VariableKind::Val, span)
    }

    fn alias_initializer_with_kind(
        &self,
        statement: StatementId,
        expected_kind: VariableKind,
        span: Span,
    ) -> Result<ExpressionId, LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let ast = self.inputs.parsed.ast();
        let Statement::LocalVariable { declaration } = ast
            .statements()
            .get(statement)
            .map_err(|_| missing())?
            .payload()
        else {
            return Err(missing());
        };
        let Item::Variable {
            kind, initializer, ..
        } = ast
            .items()
            .get(*declaration)
            .map_err(|_| missing())?
            .payload()
        else {
            return Err(missing());
        };
        if *kind != expected_kind {
            return Err(missing());
        }
        self.ungrouped_expr(*initializer)
    }
}
