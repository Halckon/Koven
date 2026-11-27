//! Actual exclusive lexical continuations for the known List/factory wrapper.
use super::*;
use lang_frontend::{parser::Item, type_checking::UnitCallTarget};

impl Builder<'_, '_> {
    pub(super) fn lower_mixed_owned_wrapper(
        &mut self,
        pair: &crate::ssa::unit_lower::closure::mixed_owned_wrapper::Pair,
        scope: UnitStatementId,
        elements: &[StatementId],
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let proof = &pair.proof;
        let (selection, selector) = proof.selection();
        let [literal, factory] = proof.producers();
        let [list_source, child, holder] = proof.bindings();
        let (wrapper_expr, invoke) = proof.terminal();
        let (_, statements) = proof.statements();
        let missing = || error(LoweringErrorKind::MissingFact, span);
        if !pair.matches(self.inputs)
            || statements.map(UnitStatementId::statement).as_slice() != elements
        {
            return Err(missing());
        }
        let [initial, _, wrapper_binding, terminal] = elements else {
            return Err(missing());
        };
        if self.statement(*initial)? != Lowered::Unit {
            return Err(missing());
        }
        let root = *self.bindings.get(&list_source).ok_or_else(missing)?;
        let (Expression::If { condition, .. }, split_span) = self.node(selection.expression())?
        else {
            return Err(missing());
        };
        let ast = self.inputs.parsed.ast();
        let local = |stmt| {
            use lang_frontend::parser::NameMarker;
            let Statement::LocalVariable { declaration } =
                ast.statements().get(stmt).ok()?.payload()
            else {
                return None;
            };
            let Item::Variable {
                name: NameMarker::Present(name),
                initializer,
                ..
            } = ast.items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            Some((*name, *initializer))
        };
        let (name, wrapper_init) = local(*wrapper_binding).ok_or_else(missing)?;
        let (_, call) = local(*terminal).ok_or_else(missing)?;
        let next = self.declared_symbol(name)?;
        let (
            Expression::Call {
                callee, arguments, ..
            },
            _,
        ) = self.node(call)?
        else {
            return Err(missing());
        };
        if self.unit(wrapper_init) != wrapper_expr
            || next != holder
            || self.unit(call) != invoke
            || self.unit(condition) != selector
            || !arguments.is_empty()
            || self.reference(self.node(callee)?.1)? != next
            || self
                .inputs
                .typed
                .call(self.unit(call))
                .is_none_or(|actual| {
                    actual.aborts() || actual.target() != UnitCallTarget::FunctionValue
                })
        {
            return Err(missing());
        }
        use lang_frontend::ownership_checking::UnitClosureCaptureSource;
        if !matches!(self.inputs.body, crate::ssa::refine::RefineBody::Block(root)
            if scope == UnitStatementId::new(self.inputs.source_unit, root))
            || scope == UnitStatementId::new(self.inputs.source_unit, *terminal)
            || !self
                .collect_drops(UnitDropPoint::AfterStatement(UnitStatementId::new(
                    self.inputs.source_unit,
                    *terminal,
                )))
                .is_empty()
        {
            return Err(error(LoweringErrorKind::MissingFact, self.node(call)?.1));
        }
        let terminal_point = UnitDropPoint::AfterStatement(scope);
        let anchored = self.collect_drops(terminal_point);
        let [unselected, captured, wrapper_drop] = proof.drops();
        let sealed = [captured, wrapper_drop].map(|drop| self.inputs.exact_drop_ordinal(&drop));
        let unselected_ordinal = self
            .inputs
            .exact_drop_ordinal(&unselected)
            .ok_or_else(missing)?;

        let [
            (
                capture_row,
                UnitDropTarget::Captured {
                    closure,
                    source: UnitClosureCaptureSource::Symbol(captured_child),
                },
                _,
            ),
            (wrapper_row, UnitDropTarget::Named(retired), _),
        ] = anchored.as_slice()
        else {
            return Err(error(LoweringErrorKind::MissingFact, self.node(call)?.1));
        };
        if (*closure, *captured_child, *retired) != (wrapper_expr, child, next)
            || !self
                .collect_drops(UnitDropPoint::CallReturn(self.unit(call)))
                .is_empty()
        {
            return Err(error(LoweringErrorKind::MissingFact, self.node(call)?.1));
        }
        let ordinals = [*capture_row, *wrapper_row];
        if sealed != ordinals.map(Some) {
            return Err(missing());
        }
        let join = self.body.block();
        let [left, right] = [self.body.block(), self.body.block()];
        self.condition_for_control(condition, left, right, split_span)?;
        let initial_temporaries = self.temporaries.clone();
        for (side, (block, selected)) in [(left, literal), (right, factory)].into_iter().enumerate()
        {
            self.temporaries = initial_temporaries.clone();
            let mark = self.enter(block);
            self.sync_dead();
            if self.dead.contains(&list_source)
                || self.bindings.get(&list_source) != Some(&root)
                || self.bindings.contains_key(&child)
            {
                return Err(missing());
            }
            let branch_exit = UnitDropPoint::BranchExit {
                control: selection,
                branch: side,
            };
            let exit_facts = self.collect_drops(branch_exit);
            if side == 0 && !exit_facts.is_empty()
                || side == 1
                    && !matches!(exit_facts.as_slice(), [(ordinal, UnitDropTarget::Named(actual), _)]
                    if *ordinal == unselected_ordinal && *actual == list_source)
                || !self
                    .collect_drops(UnitDropPoint::BranchEntry {
                        control: selection,
                        branch: side,
                    })
                    .is_empty()
            {
                return Err(missing());
            }
            self.drops(UnitDropPoint::BranchEntry {
                control: selection,
                branch: side,
            })?;
            let Lowered::Value(value) = self.expression(selected.expression())? else {
                return Err(missing());
            };
            self.drops(UnitDropPoint::BranchExit {
                control: selection,
                branch: side,
            })?;
            if !self.dead.contains(&list_source) {
                return Err(missing());
            }
            let plan = &pair.plans[side];
            let ty = pair.field_type(side, child).ok_or_else(missing)?;
            if self.body.slots[value.0] != EntityType::Value(ty) {
                return Err(missing());
            }
            let wrapper = self.value(
                ROp::ClosureConstruct {
                    closure: plan.callable,
                    thunk: plan.thunk,
                    captures: vec![value],
                },
                EntityType::Value(plan.callable),
                self.node(wrapper_expr.expression())?.1,
            )?;
            self.deliver(selected.expression());
            if self.bindings.insert(next, wrapper).is_some() || self.dead.contains(&next) {
                return Err(missing());
            }
            // The same ordered lexical rows apply exactly once on either runtime arm.
            // Captured is discharged by the wrapper destructor, never as an independent Drop.
            if side == 1 {
                for ordinal in ordinals {
                    if !self.consumed_drops.remove(&ordinal) {
                        return Err(missing());
                    }
                }
            }
            if self.collect_drops(terminal_point) != anchored {
                return Err(missing());
            }
            let here = self.block.ok_or_else(missing)?;
            let start = self.body.blocks[here.0].statements.len();
            if self.statement(*terminal)? != Lowered::Unit
                || self.block != Some(here)
                || self.dead.contains(&next)
                || self.collect_drops(terminal_point) != anchored
            {
                return Err(missing());
            }
            self.drops(terminal_point)?;
            if ordinals
                .iter()
                .any(|ordinal| !self.consumed_drops.contains(ordinal))
                || !self.dead.contains(&next)
                || self.bindings.remove(&next) != Some(wrapper)
                || !self.pending_call_loans.is_empty()
                || !self.active_views.is_empty()
                || !self.pending_views.is_empty()
            {
                return Err(missing());
            }
            if self.block != Some(here) {
                return Err(missing());
            }
            let ops = &self.body.blocks[here.0].statements[start..];
            let mut lifetime = ops.iter().filter_map(|statement| match &statement.op {
                ROp::CallableInvoke {
                    callable,
                    arguments,
                } if arguments.is_empty() => Some((false, *callable)),
                ROp::Drop { owner } => Some((true, *owner)),
                _ => None,
            });
            if lifetime.next() != Some((false, wrapper))
                || lifetime.next() != Some((true, wrapper))
                || lifetime.next().is_some()
            {
                return Err(error(LoweringErrorKind::MissingFact, self.node(call)?.1));
            }
            self.leave(mark, span)?;
            self.goto(join, span)?;
        }
        let mark = self.enter(join);
        self.leave_unclaimed(mark, span)?;
        Ok(Lowered::Unit)
    }
}
