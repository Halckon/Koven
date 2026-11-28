//! Actual first replacement, custody and disjoint exit cuts.
use super::*;

impl DropPlanner<'_, '_> {
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn observe_marker_child_move(
        &self,
        formation: ExpressionId,
        slot: usize,
        symbol: UnitSymbolId,
        previous_child: Option<ExpressionId>,
        moved: Option<&OwnedValue>,
        state: &ValueState,
    ) {
        let Some(watch) = &self.checker.nested_shared else {
            return;
        };
        let mut watch = watch.borrow_mut();
        if watch.wrapper != self.checker.unit_expression(formation) || watch.g != symbol {
            return;
        }
        let captures = self.checker.captures_of(formation).collect::<Vec<_>>();
        let child = self
            .checker
            .captures_of(watch.child.expression())
            .collect::<Vec<_>>();
        let observed = if watch.moved.is_some() {
            Err("duplicate actual slot move")
        } else if slot != 1 || previous_child != Some(watch.child.expression()) {
            Err("actual moved child/position")
        } else if !matches!(captures.as_slice(), [marker, moved]
            if marker.source() == UnitClosureCaptureSource::Symbol(watch.marker)
                && marker.mode() == ClosureCaptureMode::Owned && marker.effect() == ClosureCaptureEffect::Copy
                && moved.source() == UnitClosureCaptureSource::Symbol(watch.g)
                && moved.mode() == ClosureCaptureMode::Owned && moved.effect() == ClosureCaptureEffect::Move)
            || !matches!(child.as_slice(), [borrow]
                if borrow.source() == UnitClosureCaptureSource::Symbol(watch.root)
                && borrow.mode() == ClosureCaptureMode::Shared && borrow.borrow_kind() == Some(LoanKind::Shared))
        {
            Err("actual descriptor order and inherited source")
        } else if !moved.is_some_and(|value| value.symbol == watch.g)
            || state.position(watch.g).is_some()
            || state.closures.contains_key(&watch.g)
            || state.position(watch.root).is_none()
        {
            Err("actual move removal and live lexical root")
        } else {
            Ok(())
        };
        if observed.is_ok() {
            let ([marker, moved], [shared]) = (captures.as_slice(), child.as_slice()) else {
                unreachable!("checked exact captured positions")
            };
            watch.observed_fields = Some([*marker, *moved, *shared]);
        }
        watch.moved = Some(observed);
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn observe_marker_commit(
        &self,
        assignment: UnitExpressionId,
        symbol: UnitSymbolId,
        old: Option<ExpressionId>,
        before: usize,
        state: &ValueState,
    ) {
        let Some(watch) = &self.checker.nested_shared else {
            return;
        };
        let mut watch = watch.borrow_mut();
        if watch.assignment != assignment || watch.f != symbol {
            return;
        }
        let actual = self.checker.typed.assignment(assignment);
        let result = if watch.committed.is_some() {
            Err("duplicate actual assignment commit")
        } else if watch.moved != Some(Ok(())) {
            Err("field 1 not actually moved before commit")
        } else if old != Some(watch.initial.expression())
            || state.closures.get(&watch.f) != Some(&watch.wrapper.expression())
            || state.position(watch.root).is_none()
            || state.position(watch.g).is_some()
        {
            Err("old thin and new installed wrapper custody")
        } else if !matches!(state.iterations.as_slice(), [frame]
            if frame.matches_completed_continue_frame(watch.provider, watch.flags, true))
        {
            Err("actual first provider delivery")
        } else if !actual.is_some_and(|row| {
            row.falls_through()
                && row.value() == watch.wrapper
                && self.facts[before..]
                    .iter()
                    .filter(|fact| {
                        let fact = fact.into_unit(assignment.source_unit());
                        fact.point() == UnitDropPoint::AfterExpression(row.value())
                            && fact.target() == UnitDropTarget::Named(watch.f)
                    })
                    .count()
                    == 1
        }) {
            Err("old f retires only on normal RHS end")
        } else {
            Ok(())
        };

        if result.is_ok()
            && let Some(physical) = &mut watch.physical
        {
            let [row] = &self.facts[before..] else {
                watch.committed = Some(Err("expected unique first retirement row"));
                return;
            };
            physical.first = Some(row.into_unit(assignment.source_unit()));
        }
        watch.committed = Some(result);
    }
}

impl DropPlanner<'_, '_> {
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn marker_predecessor_start(
        &self,
        statement: UnitStatementId,
    ) -> Option<super::super::action_source::ActionHandle> {
        let watch = self.checker.nested_shared.as_ref()?;
        (watch.borrow().provider == statement)
            .then(|| self.iteration_actions.finite_cleanup_checkpoint())
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn observe_marker_predecessors(
        &self,
        statement: UnitStatementId,
        body: StatementId,
        start: super::super::action_source::ActionHandle,
        zero: &ValueState,
        selected: &ValueState,
    ) {
        let Some(watch) = &self.checker.nested_shared else {
            return;
        };
        let mut watch = watch.borrow_mut();
        let ended = self.iteration_actions.finite_cleanup_checkpoint();
        let rows = self
            .iteration_actions
            .exact_cleanup_cut::<1>([&start, &ended], statement.source_unit());
        let matches_inactive_provider = |state: &ValueState| {
            matches!(state.iterations.as_slice(), [frame]
                if frame.matches_completed_continue_frame(statement, watch.flags, false))
        };
        let root_env = |state: &ValueState| {
            (
                state.closures.get(&watch.f).copied(),
                state.position(watch.f).is_some(),
                state.position(watch.root).is_some(),
                state.position(watch.g).is_none(),
            )
        };
        let result = if watch.predecessor.is_some() {
            Err("duplicate provider cut")
        } else if watch.committed != Some(Ok(())) || watch.moved != Some(Ok(())) {
            Err("qualified field-1 move and normal commit did not precede the edge")
        } else if rows
            != Some([(
                UnitDropPoint::AfterStatement(UnitStatementId::new(statement.source_unit(), body)),
                crate::ownership_checking::UnitIterationCleanupAction::EndElement(statement),
            )])
        {
            Err("real element end at actual natural predecessor")
        } else if !matches_inactive_provider(zero) || !matches_inactive_provider(selected) {
            Err("zero and first predecessors must own their live idle provider")
        } else if root_env(zero) != (Some(watch.initial.expression()), true, true, true) {
            Err("actual zero inherits the thin owner and lexical root")
        } else if root_env(selected) != (Some(watch.wrapper.expression()), true, true, true) {
            Err("actual first predecessor carries the installed wrapper and lexical root")
        } else {
            Ok(Predecessor {
                zero: watch.initial,
                selected: watch.wrapper,
                planner_recognizes_transitive_retention: self
                    .has_live_shared_capture(selected, watch.root),
            })
        };

        if result.is_ok()
            && let Some(physical) = &mut watch.physical
        {
            physical.element = rows.map(|[row]| row);
        }
        watch.predecessor = Some(result);
    }
}

impl DropPlanner<'_, '_> {
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn observe_marker_zero_exhaustion(
        &self,
        statement: UnitStatementId,
        start: super::super::action_source::ActionHandle,
        zero: &ValueState,
    ) {
        use crate::ownership_checking::UnitIterationCleanupAction as Row;
        let Some(watch) = &self.checker.nested_shared else {
            return;
        };
        let mut watch = watch.borrow_mut();
        let ended = self.iteration_actions.finite_cleanup_checkpoint();
        let point = UnitDropPoint::LoopExit(statement);
        let rows = self
            .iteration_actions
            .exact_cleanup_cut::<3>([&start, &ended], statement.source_unit());
        let observed = if watch.zero_exhaustion.is_some() {
            Err("duplicate zero exhaustion")
        } else if !matches!(rows.as_ref(), Some([
            (finish_point, Row::FinishProvider(provider)),
            (end_point, Row::EndSource(source)),
            (drop_point, Row::Drop(drop)),
        ]) if *finish_point == point && *end_point == point && *drop_point == point
            && *provider == statement && *source == statement
            && drop.point() == point && drop.target() == UnitDropTarget::Named(watch.root)
            && self.checker.symbol_span(watch.root).ok() == Some(drop.value_origin())
            && !drop.is_conditional_temporary())
        {
            Err("actual zero must finish provider, end source, then release only original xs")
        } else if !zero.iterations.is_empty()
            || zero.closures.get(&watch.f) != Some(&watch.initial.expression())
            || zero.position(watch.f).is_none()
            || zero.position(watch.root).is_some()
        {
            Err("zero suffix after cleanup must still hold the actual thin f")
        } else {
            Ok(())
        };

        if observed.is_ok()
            && let Some(physical) = &mut watch.physical
        {
            physical.zero = rows;
        }
        watch.zero_exhaustion = Some(observed);
    }
}

/// Private declaration precursor borrowed from the original Checker only.
/// Not a callable layout, a complete plan, or a reusable ownership product.
struct FirstWrapperFields<'a> {
    typed: &'a crate::type_checking::CompilationUnitTypes,
    wrapper: UnitExpressionId,
    child: UnitExpressionId,
    fields: [UnitClosureCaptureDescriptor; 3],
}

impl FirstWrapperFields<'_> {
    fn matches(
        &self,
        typed: &crate::type_checking::CompilationUnitTypes,
        wrapper: UnitExpressionId,
        child: UnitExpressionId,
        fields: [UnitClosureCaptureDescriptor; 3],
    ) -> bool {
        std::ptr::eq(self.typed, typed)
            && (self.wrapper, self.child) == (wrapper, child)
            && self.fields == fields
    }
}

impl DropPlanner<'_, '_> {
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn observe_marker_selected_suffix(
        &mut self,
        statement: UnitStatementId,
        mut selected: ValueState,
    ) {
        use crate::ownership_checking::UnitIterationCleanupAction as Row;
        let Some(watch) = self.checker.nested_shared.as_ref().cloned() else {
            return;
        };
        let mut watch = watch.borrow_mut();
        let result = (|| -> Result<(), &'static str> {
            let Some(Ok(predecessor)) = watch.predecessor else {
                return Err("actual first predecessor is not authenticated");
            };
            if watch.selected_suffix.is_some()
                || watch.moved != Some(Ok(()))
                || watch.committed != Some(Ok(()))
                || watch.provider != statement
                || predecessor.selected != watch.wrapper
                || predecessor.planner_recognizes_transitive_retention
            {
                return Err("not the exact real committed slot-1 selected predecessor");
            }
            let terminal_node = self
                .checker
                .parsed
                .ast()
                .expressions()
                .get(watch.terminal.expression())
                .map_err(|_| "terminal syntax")?;
            let crate::parser::Expression::Call { callee, .. } = terminal_node.payload() else {
                return Err("terminal is not an actual call");
            };
            let callee = self
                .checker
                .parsed
                .ast()
                .expressions()
                .get(*callee)
                .map_err(|_| "terminal callee syntax")?;
            if !matches!(callee.payload(), crate::parser::Expression::Name)
                || self.checker.reference_symbol(callee.span()) != Some(watch.f)
                || !self.checker.typed.call(watch.terminal).is_some_and(|call| {
                    call.target() == crate::type_checking::UnitCallTarget::FunctionValue
                        && !call.aborts()
                        && call.arguments().is_empty()
                        && call.receiver().is_none()
                        && call.borrow_return().is_none()
                })
            {
                return Err("terminal is not the checked direct call through installed f");
            }
            // The real move hook already matched the checked ordered wrapper
            // schema (Copy marker first, Own g second) and exact Shared xs
            // leaf, before the actual checked assignment installed that wrapper.
            let root_decl = self
                .checker
                .symbol_span(watch.root)
                .map_err(|_| "root declaration")?;
            inherited_shared_site::hold_observed_first_wrapper(
                &mut selected,
                watch.f,
                watch.wrapper.expression(),
                (watch.g, watch.child.expression()),
                watch.root,
                root_decl,
            )
            .ok_or("cannot attach custody to actual installed holder")?;
            let actions = self
                .plan_terminal_suffix(
                    Some(statement),
                    watch.tail,
                    selected,
                    [watch.f, watch.root, watch.g],
                )
                .ok_or("ordinary suffix rejected the actual selected predecessor")?;
            let rows = actions.exact_worker_cleanups::<5>(statement.source_unit());

            let exit = UnitDropPoint::LoopExit(statement);
            let call = UnitDropPoint::CallReturn(watch.terminal);
            if !matches!(rows.as_ref(), Some([
                (finish, Row::FinishProvider(provider)),
                (end, Row::EndSource(source)),
                (child_at, Row::Drop(child)),
                (holder_at, Row::Drop(holder)),
                (root_at, Row::Drop(root)),
            ]) if *finish == exit && *end == exit && *provider == statement && *source == statement
                && [*child_at, *holder_at, *root_at] == [call; 3]
                && matches!(child.target(), UnitDropTarget::Captured { closure, source }
                    if closure == watch.wrapper && source == UnitClosureCaptureSource::Symbol(watch.g))
                && child.point() == call && holder.point() == call && root.point() == call
                && holder.target() == UnitDropTarget::Named(watch.f)
                && root.target() == UnitDropTarget::Named(watch.root) && root.value_origin() == root_decl
                && !child.is_conditional_temporary() && !holder.is_conditional_temporary()
                && !root.is_conditional_temporary())
            {
                return Err(
                    "selected suffix must finish provider, then retire field-1 child, holder, root",
                );
            }
            // The worker has actually consumed the selected state. Seal only
            // descriptors copied at its real field-1 move (no global lookup).

            if let Some(physical) = &mut watch.physical {
                physical.selected = rows;
            }
            let [marker, moved, shared] = watch
                .observed_fields
                .take()
                .ok_or("actual declaration field rows not retained")?;
            let typed = self.checker.typed;
            use crate::type_checking::{BuiltinType, UnitTypeKind};
            if ![watch.wrapper, watch.child, watch.assignment]
                .iter()
                .all(|id| id.source_unit() == statement.source_unit())
                || marker.lambda() != watch.wrapper
                || moved.lambda() != watch.wrapper
                || shared.lambda() != watch.child
                || typed.symbol_type(watch.marker) != Some(marker.ty())
                || typed.types().get(marker.ty()) != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
                || typed.symbol_type(watch.g) != Some(moved.ty())
                || typed.expression_type(watch.child) != Some(moved.ty())
                || !matches!(
                    typed.types().get(moved.ty()),
                    Some(UnitTypeKind::Function { .. })
                )
                || typed.symbol_type(watch.root) != Some(shared.ty())
                || typed
                    .assignment(watch.assignment)
                    .is_none_or(|row| row.value() != watch.wrapper)
            {
                return Err("checked declaration/source/type do not match actual field rows");
            }
            let fields = [marker, moved, shared];
            let packet = FirstWrapperFields {
                typed,
                wrapper: watch.wrapper,
                child: watch.child,
                fields,
            };
            if !packet.matches(typed, watch.wrapper, watch.child, fields)
                || packet.matches(typed, watch.wrapper, watch.child, [moved, marker, shared])
                || packet.matches(typed, watch.initial, watch.child, fields)
                || packet.matches(typed, watch.wrapper, watch.initial, fields)
            {
                return Err(
                    "packet did not distinguish exact role, foreign formation or swapped fields",
                );
            }
            watch.checked_marker = Some(marker);
            watch.checked_move = Some(moved);
            watch.checked_child = Some(shared);

            Ok(())
        })();
        watch.selected_suffix = Some(result);
    }
}
