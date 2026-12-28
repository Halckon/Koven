//! Observe the original ordinary planner's actual break and loop exit states.
//! The test observes separate edges and never manufactures or publishes an exit phi.
use super::*;

#[derive(Debug)]
pub(super) struct Evidence {
    condition: ExpressionId,
    explicit: Option<bool>,
    natural: Option<bool>,
    before_exit: Option<bool>,
    after_exit: Option<bool>,
}

impl Probe {
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn checked_break_diagnostic(
        checker: &Checker<'_>,
        outer: UnitSymbolId,
        carrier: UnitSymbolId,
    ) -> Option<Self> {
        let ast = checker.parsed.ast();
        // Locate the exact two authenticated declarations and authored guard in
        // the ordinary fixture. No production checked() admission is reused.
        let mut candidates = checker.parsed.roots().iter().filter_map(|item| {
            let Item::Function {
                form:
                    FunctionForm::Explicit {
                        body: FunctionBody::Block(scope),
                        ..
                    },
                extension_receiver: None,
                type_parameters,
                ..
            } = ast.items().get(*item).ok()?.payload()
            else {
                return None;
            };
            if !type_parameters.is_empty() {
                return None;
            }
            let Statement::Block { elements } = ast.statements().get(*scope).ok()?.payload() else {
                return None;
            };
            let mut births = elements.iter().filter_map(|stmt| {
                typed_resource_birth(checker, *stmt).filter(|birth| birth.0 == outer)
            });
            let original = births.next()?;
            if births.next().is_some() {
                return None;
            }
            let mut loops = elements.iter().filter_map(|stmt| {
                match ast.statements().get(*stmt).ok()?.payload() {
                    Statement::While {
                        condition, body, ..
                    } => Some((*stmt, *condition, *body)),
                    _ => None,
                }
            });
            let (statement, condition, body) = loops.next()?;
            if loops.next().is_some()
                || checker.ordinary_condition_outcomes(condition) != (true, true)
            {
                return None;
            }
            let row = ast.statements().get(statement).ok()?;
            if original.3.source_id() != row.span().source_id()
                || original.3.end() >= row.span().start()
                || checker
                    .references_by_span
                    .range((row.span().start(), 0)..=(row.span().end(), usize::MAX))
                    .any(|(&(_, end), symbol)| end <= row.span().end() && *symbol == outer)
            {
                return None;
            }
            let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
                return None;
            };
            let [first, second, rest @ ..] = elements.as_slice() else {
                return None;
            };
            let fresh = typed_resource_birth(checker, *first)?;
            if fresh.0 != carrier || carrier == outer || !ordered_resource_births([original, fresh])
            {
                return None;
            }
            let expression = |stmt| match ast.statements().get(stmt).ok()?.payload() {
                Statement::Expression { expression } => Some(*expression),
                _ => None,
            };
            let control = checker.unit_expression(expression(*second)?);
            let tail = rest
                .iter()
                .copied()
                .map(expression)
                .collect::<Option<Vec<_>>>()?;
            let guard = guard::expected(checker, &tail, carrier)?;
            if guard.role != TransferExit::Break {
                return None;
            }
            Some(Self {
                outer: original,
                second_outer: None,
                carrier: fresh,
                function_body: *scope,
                statement,
                body,
                condition: checker.unit_expression(condition),
                control,
                guard,
                entry: None,
                second_entry: None,
                split: None,
                transfer_seen: false,
                natural: false,
                refused: false,
                common: None,
                nested: None,
                common_seen: false,
                common_receipt: None,
                return_before: false,
                return_rows: None,
                break_diagnostic: Some(Evidence {
                    condition,
                    explicit: None,
                    natural: None,
                    before_exit: None,
                    after_exit: None,
                }),
            })
        });
        let probe = candidates.next()?;
        candidates.next().is_none().then_some(probe)
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn diagnostic_transfer(
        &mut self,
        checker: &Checker<'_>,
        scope: Option<UnitStatementId>,
        (role, jump): (TransferExit, ExpressionId),
        boundaries: &[usize],
        state: &ValueState,
        raw: &[PlannerDropFact],
    ) {
        if self.break_diagnostic.is_none() {
            self.transfer(checker, scope, (role, jump), boundaries, state, raw);
            return;
        }
        if scope != Some(UnitStatementId::new(checker.source_unit, self.statement)) {
            return;
        }
        let good = self.split.is_some()
            && role == TransferExit::Break
            && self.guard.jump == checker.unit_expression(jump)
            && self
                .entry
                .as_ref()
                .is_some_and(|outer| boundaries == [outer.scope_depth])
            && self.outer_only(state)
            && raw.is_empty();
        eprintln!(
            "actual break callback scope={scope:?} role={role:?} boundaries={boundaries:?} values={:?} raw={raw:?} same settled outer={good}",
            state.values
        );
        let evidence = self.break_diagnostic.as_mut().unwrap();
        assert!(
            evidence.explicit.replace(good).is_none(),
            "one actual break callback"
        );
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn diagnostic_natural(
        &mut self,
        statement: StatementId,
        reached: bool,
        state: &ValueState,
        raw: &[PlannerDropFact],
    ) {
        if self.break_diagnostic.is_none() {
            self.natural(statement, reached, state, raw);
            return;
        }
        if statement != self.statement {
            return;
        }
        let good = self.split.is_some()
            && reached
            && self.outer_only(state)
            && !raw.iter().any(|row| {
                row.target() == PlannerDropTarget::Named(self.outer.0)
                    || row.target() == PlannerDropTarget::Named(self.carrier.0)
                    || matches!(row.point(), PlannerDropPoint::ControlTransfer(_))
                    || row.point() == PlannerDropPoint::AfterStatement(self.body)
            });
        eprintln!(
            "actual natural after body reached={reached} values={:?} raw={raw:?} same settled outer={good}",
            state.values
        );
        assert!(
            self.break_diagnostic
                .as_mut()
                .unwrap()
                .natural
                .replace(good)
                .is_none()
        );
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn diagnostic_exit(
        &mut self,
        (statement, condition): (StatementId, ExpressionId),
        (depth, boundaries): (usize, &[usize]),
        state: &ValueState,
        raw: &[PlannerDropFact],
        after: bool,
    ) {
        let Some(evidence) = self.break_diagnostic.as_ref() else {
            return;
        };
        if statement != self.statement {
            return;
        }
        let good = condition == evidence.condition
            && self
                .entry
                .as_ref()
                .is_some_and(|outer| outer.scope_depth == depth)
            && boundaries.is_empty()
            && self.outer_only(state)
            && raw.is_empty();
        eprintln!(
            "actual drop_root_loop_exit after={after} depth={depth} boundaries={boundaries:?} values={:?} raw={raw:?} same settled outer={good}",
            state.values
        );
        let evidence = self.break_diagnostic.as_mut().unwrap();
        let flag = if after {
            &mut evidence.after_exit
        } else {
            &mut evidence.before_exit
        };
        assert!(flag.replace(good).is_none());
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn observed_break_post(
        &self,
        raw: &[PlannerDropFact],
        deferred: &[UnitOwnershipDeferredFact],
    ) -> Option<PlannerDropFact> {
        let evidence = self.break_diagnostic.as_ref()?;
        eprintln!(
            "actual break evidence={evidence:?}, entry={:?}, split present={}, refused={}, deferred={deferred:?}",
            self.entry,
            self.split.is_some(),
            self.refused
        );
        if self.refused
            || self.transfer_seen
            || self.natural
            || self.entry.is_none()
            || self.split.is_none()
            || [
                evidence.explicit,
                evidence.natural,
                evidence.before_exit,
                evidence.after_exit,
            ] != [Some(true); 4]
            || deferred
                != [UnitOwnershipDeferredFact::new(
                    self.control,
                    OwnershipDeferredReason::ResourceLifetime,
                )]
        {
            return None;
        }
        let mut rows = raw
            .iter()
            .copied()
            .filter(|row| row.target() == PlannerDropTarget::Named(self.outer.0));
        let post = rows.next()?;
        let expected = PlannerDropFact::new(
            PlannerDropPoint::AfterStatement(self.function_body),
            PlannerDropTarget::Named(self.outer.0),
            self.outer.3,
        );
        (post == expected && rows.next().is_none()).then_some(post)
    }
}
