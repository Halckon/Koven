//! CF-X02 private guarded-third evidence, from the ordinary actual planner.
//! No sealed third-column Refine consumer yet: never publishes or removes any marker.
//! Reuse the existing guarded source helpers and actual move producer, not a
//! synthetic narrowed ValueState or independently traversed root observations.
use super::*;
#[cfg(test)]
use crate::source::SourceId;
use crate::{
    name_resolution::SourceUnitId,
    ownership_checking::{
        UnitDropFact, UnitDropPoint, UnitDropTarget, handoff::guarded_third::SourcePlan,
    },
    type_checking::UnitItemId,
};
#[cfg(test)]
use std::cell::RefCell;
mod sealed_handoff;
use sealed_handoff::SealedHandoff;

// Staged three-column contract, intentionally not PreparedPartialResource:
// the default product has no three-carrier consumer yet. All fields originate
// in the same checked planner traversal; a source-only candidate is never a
// completed proof. Conditional retirement lanes are not ordinary UnitDropFacts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) enum Cleanup {
    Carrier {
        root: UnitSymbolId,
        lexical_rank: usize,
    },
    Named(UnitDropFact),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) struct Proof {
    pub source: SourcePlan,
    pub moves: [NormalResourceMove; 3],
    pub sources: [SourceUnitId; 3],
    pub sentinel: UnitDropFact,
    pub cleanup: [Cleanup; 4],
}

impl SourcePlan {
    fn recognize(checker: &Checker<'_>, item: ItemId) -> Option<Self> {
        if checker.constant_control || !checker.diagnostics.is_empty() {
            return None;
        }
        let ast = checker.parsed.ast();
        let Item::Function {
            parameters,
            type_parameters,
            extension_receiver: None,
            form:
                FunctionForm::Explicit {
                    body: FunctionBody::Block(body),
                    ..
                },
            ..
        } = ast.items().get(item).ok()?.payload()
        else {
            return None;
        };
        let [enabled, take] = parameters.as_slice() else {
            return None;
        };
        if !type_parameters.is_empty()
            || enabled.mode_marker.is_some()
            || take.mode_marker.is_some()
        {
            return None;
        }
        let selectors = [
            *checker.marker_symbol(enabled.name)?,
            *checker.marker_symbol(take.name)?,
        ];
        if selectors[0] == selectors[1] {
            return None;
        }
        let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
            return None;
        };
        let [a, b, c, d, outer, output, returned] = elements.as_slice() else {
            return None;
        };
        let locals = [
            local(checker, *a)?,
            local(checker, *b)?,
            local(checker, *c)?,
            local(checker, *d)?,
        ];
        let roots = locals.map(|row| row.0);
        let origins = locals.map(|row| row.2);
        let formations = locals.map(|row| row.1);
        let resource = checker.typed.symbol_type(roots[0])?;
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = checker.typed.types().get(resource)?
        else {
            return None;
        };
        let nominal = checker
            .typed
            .signatures()
            .declaration(*declaration)?
            .nominal()?;
        if !arguments.is_empty()
            || nominal.kind() != NominalKind::Class
            || checker.typed.is_resource_type(resource) != Some(true)
            || checker
                .names
                .index()
                .declarations()
                .get(declaration.index())?
                .source_unit()
                != checker.source_unit
        {
            return None;
        }
        for (i, (root, formation, _)) in locals.into_iter().enumerate() {
            if roots[..i].contains(&root)
                || selectors.contains(&root)
                || checker.typed.symbol_type(root) != Some(resource)
            {
                return None;
            }
            let ctor = checker.construction_descriptors.get(&formation)?;
            let [arg] = ctor.arguments() else {
                return None;
            };
            let node = ast.expressions().get(arg.argument().expression()).ok()?;
            if ctor.expression() != formation
                || ctor.target()
                    != crate::type_checking::UnitConstructionTarget::Nominal(*declaration)
                || !ctor.instance().type_arguments().is_empty()
                || ctor.result_type() != resource
                || arg.argument().source_unit() != checker.source_unit
                || arg.parameter_index() != 0
                || arg.evaluation_index() != 0
                || Some(arg.parameter_type()) != checker.typed.types().builtin(BuiltinType::String)
                || !matches!(node.payload(),Expression::String{parts,..} if parts.iter().all(|part| matches!(part,crate::parser::StringPart::Text(_))))
            {
                return None;
            }
        }
        let outer = statement_expr(checker, *outer)?;
        let Expression::If {
            condition: outer_cond,
            then_branch,
            else_branch: Some(other),
            ..
        } = ast.expressions().get(outer).ok()?.payload()
        else {
            return None;
        };
        let outer_false = *other;
        let third = arm_expression(checker, outer_false)?;
        let inner = arm_expression(checker, *then_branch)?;
        let Expression::If {
            condition: inner_cond,
            then_branch,
            else_branch: Some(other),
            ..
        } = ast.expressions().get(inner.expression()).ok()?.payload()
        else {
            return None;
        };
        let arms = [*then_branch, *other, outer_false]
            .map(|id| UnitStatementId::new(checker.source_unit, id));
        let calls = [
            arm_expression(checker, *then_branch)?,
            arm_expression(checker, *other)?,
            third,
        ];
        for (i, call) in calls.into_iter().enumerate() {
            if calls[..i].contains(&call) {
                return None;
            }
        }
        // Bind the source Name operand independently of the checked call
        // delivery; a same-type root or another expression ID is not enough.
        let argument = |call: UnitExpressionId, expected| {
            let Expression::Call { arguments, .. } =
                ast.expressions().get(call.expression()).ok()?.payload()
            else {
                return None;
            };
            let [actual] = arguments.as_slice() else {
                return None;
            };
            let node = ast.expressions().get(actual.value).ok()?;
            let id = checker.unit_expression(actual.value);
            (actual.mode_marker.is_none()
                && actual.named_prefix.is_none()
                && matches!(node.payload(), Expression::Name)
                && checker.reference_symbol(node.span()) == Some(expected)
                && checker.typed.expression_type(id) == Some(resource))
            .then_some(id)
        };
        let arguments = [
            argument(calls[0], roots[0])?,
            argument(calls[1], roots[2])?,
            argument(calls[2], roots[3])?,
        ];
        for (condition, symbol) in [*outer_cond, *inner_cond].into_iter().zip(selectors) {
            let node = ast.expressions().get(condition).ok()?;
            if !matches!(node.payload(), Expression::Name)
                || checker.reference_symbol(node.span()) != Some(symbol)
                || checker
                    .typed
                    .expression_type(checker.unit_expression(condition))
                    != checker.typed.types().builtin(BuiltinType::Boolean)
            {
                return None;
            }
        }
        let returned = checker.unit_expression(statement_expr(checker, *returned)?);
        if !matches!(
            ast.expressions().get(returned.expression()).ok()?.payload(),
            Expression::Return { value: None, .. }
        ) {
            return None;
        }
        let output = checker.unit_expression(statement_expr(checker, *output)?);
        let output_arg = checker.unit_expression(static_output(checker, output.expression())?);
        let typed = checker.typed.call(output)?;
        let [arg] = typed.arguments() else {
            return None;
        };
        if !matches!(typed.target(), UnitCallTarget::External(_))
            || arg.argument_index() != 0
            || arg.parameter_index() != 0
            || arg.mode() != ParameterMode::Borrow
            || arg.crosses_thread()
            || !checker.entered_calls.contains(&output)
        {
            return None;
        }
        Some(Self {
            callable: UnitItemId::new(checker.source_unit, item),
            resource,
            controls: [inner, checker.unit_expression(outer)],
            conditions: [*outer_cond, *inner_cond].map(|id| checker.unit_expression(id)),
            selectors,
            returned,
            roots,
            origins,
            formations,
            calls,
            arguments,
            arms,
            output,
            output_arg,
        })
    }
    // A unique top-level structural candidate is nominated first. The indexed
    // caller signature below checks receiver identity without scanning all
    // Unit nominal signatures per candidate. Full source-local
    // fact scans happen at most once at nomination (and once at seal).
    fn validate_scope(&self, checker: &Checker<'_>) -> Option<()> {
        let unit = checker.source_unit;
        let index = checker.names.index();
        let source = index.source_units().get(unit.index())?;
        if source.id() != unit || source.source_id() != checker.parsed.source_id() {
            return None;
        }
        let declarations = index.declarations();
        let start = declarations.partition_point(|row| row.source_unit() < unit);
        let end = declarations.partition_point(|row| row.source_unit() <= unit);
        let mut rows = declarations.get(start..end)?.iter().filter(|row| {
            row.root() == self.callable.item()
                && row.kind() == crate::name_resolution::SymbolKind::Function
        });
        let declaration = rows.next()?;
        if rows.next().is_some() || declaration.name_span().source_id() != source.source_id() {
            return None;
        }
        let sig = checker
            .typed
            .signatures()
            .declaration(declaration.id())?
            .callable()?;
        let [a, b] = sig.parameters() else {
            return None;
        };
        if !sig.has_body()
            || sig.receiver().is_some()
            || !sig.type_parameters().is_empty()
            || Some(sig.return_type()) != checker.typed.types().builtin(BuiltinType::Unit)
            || [a, b]
                .into_iter()
                .zip(self.selectors)
                .any(|(param, symbol)| {
                    param.symbol() != Some(symbol)
                        || param.mode() != ParameterMode::Borrow
                        || Some(param.ty()) != checker.typed.types().builtin(BuiltinType::Boolean)
                })
            || self
                .roots
                .iter()
                .any(|root| !checker.formed_owned_locals.contains(root))
        {
            return None;
        }
        let mut output_loans = checker
            .loans
            .get(checker.source_loan_base..)?
            .iter()
            .filter(|loan| loan.call() == self.output);
        if let Some(loan) = output_loans.next()
            && (loan.argument() != self.output_arg
                || loan.kind() != LoanKind::Shared
                || loan.target() != &UnitLoanTarget::Temporary(self.output_arg)
                || output_loans.next().is_some())
        {
            return None;
        }
        if checker.loans.get(checker.source_loan_base..)?.iter().any(|loan|
            matches!(loan.target(),UnitLoanTarget::Place(place) if self.roots.contains(&place.root())))
        { return None; }
        Some(())
    }
}

fn target_source(checker: &Checker<'_>, movement: NormalResourceMove) -> Option<SourceUnitId> {
    let target = movement.free_declaration()?;
    let row = checker.names.index().declarations().get(target.index())?;
    let sig = checker.typed.signatures().declaration(target)?.callable()?;
    let source = checker
        .names
        .index()
        .source_units()
        .get(row.source_unit().index())?;
    let [formal] = sig.parameters() else {
        return None;
    };
    (row.id() == target
        && source.id() == row.source_unit()
        && source.source_id() == row.name_span().source_id()
        && checker.sources.source_text(source.source_id()).is_ok()
        && formal.mode() == ParameterMode::Value
        && Some(formal.ty()) == checker.typed.symbol_type(movement.root)
        && Some(sig.return_type()) == checker.typed.types().builtin(BuiltinType::Unit)
        && row.kind() == crate::name_resolution::SymbolKind::Function
        && sig.has_body()
        && sig.receiver().is_none()
        && sig.type_parameters().is_empty())
    .then_some(row.source_unit())
}

fn observe_move(
    checker: &Checker<'_>,
    call: UnitExpressionId,
    root: UnitSymbolId,
) -> Option<NormalResourceMove> {
    observe_normal_resource_move_with_rows(
        checker,
        call,
        root,
        checker
            .value_deliveries
            .get(checker.source_delivery_base..)?,
    )
}

impl Proof {
    /// Independently check source and all three real deliveries
    /// against the very same checked unit. No interpretation of the erased
    /// post-join state or grant of public lowering authority.
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn validates(
        &self,
        checker: &Checker<'_>,
        markers: [UnitOwnershipDeferredFact; 2],
    ) -> bool {
        let plan = &self.source;
        if plan.callable.source_unit() != checker.source_unit
            || SourcePlan::recognize(checker, plan.callable.item()).as_ref() != Some(plan)
            || plan.validate_scope(checker).is_none()
        {
            return false;
        }
        let Some(parsed_sources) = checker.parsed_sources else {
            return false;
        };
        if crate::ownership_checking::handoff::guarded_third::check(
            checker.names,
            checker.typed,
            checker.construction_descriptors,
            plan,
            (self.moves.map(|row| row.target), self.sources, markers),
            |id| parsed_sources.get(&id).copied(),
        )
        .is_none()
        {
            return false;
        }
        let [first, peer, second, third] = plan.roots;
        self.moves
            .iter()
            .zip(plan.calls)
            .zip(plan.arguments)
            .zip([first, second, third])
            .zip(self.sources)
            .all(|((((movement, call), argument), root), source)| {
                movement.root == root
                    && movement.call == call
                    && movement.argument == argument
                    && observe_move(checker, call, root) == Some(*movement)
                    && target_source(checker, *movement) == Some(source)
            })
            && self.sources.iter().enumerate().all(|(i, source)| {
                *source != checker.source_unit && !self.sources[..i].contains(source)
            })
            && self.sentinel.target() == UnitDropTarget::Named(peer)
            && self.sentinel.point() == UnitDropPoint::ControlTransfer(plan.returned)
            && self.sentinel.value_origin() == plan.origins[1]
            && !self.sentinel.is_conditional_temporary()
            && self.cleanup
                == [
                    Cleanup::Carrier {
                        root: third,
                        lexical_rank: 3,
                    },
                    Cleanup::Carrier {
                        root: second,
                        lexical_rank: 2,
                    },
                    Cleanup::Named(self.sentinel),
                    Cleanup::Carrier {
                        root: first,
                        lexical_rank: 0,
                    },
                ]
    }
}

// Private source-only receipt held until an actual CG consumer exists.
pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) struct Watch {
    candidate: SourcePlan,
    originals: Option<[OwnedValue; 4]>,
    moves: Option<[NormalResourceMove; 3]>,
    sources: Option<[SourceUnitId; 3]>,
    phase: u8,
    frontier: usize,
    markers: Option<[UnitOwnershipDeferredFact; 2]>,
}

impl Watch {
    pub(super) fn nominate(checker: &Checker<'_>) -> Option<Self> {
        let mut candidates = checker
            .parsed
            .roots()
            .iter()
            .filter_map(|&item| SourcePlan::recognize(checker, item));
        let candidate = candidates.next()?;
        if candidates.next().is_some() {
            return None;
        }
        candidate.validate_scope(checker)?;
        Some(Self {
            candidate,
            originals: None,
            moves: None,
            sources: None,
            phase: 0,
            frontier: 0,
            markers: None,
        })
    }
    pub(super) fn callable(&self) -> ItemId {
        self.candidate.callable.item()
    }
    pub(super) fn observe_before(
        &mut self,
        checker: &Checker<'_>,
        id: ExpressionId,
        reaches: (bool, bool),
        states: (&ValueState, &[ValueState]),
        facts: (&[PlannerDropFact], &[UnitOwnershipDeferredFact]),
    ) -> bool {
        if self
            .before(checker, checker.unit_expression(id), reaches, states, facts)
            .is_none()
        {
            return false;
        }
        self.phase += 1;
        true
    }
    pub(super) fn observe_after(
        &mut self,
        checker: &Checker<'_>,
        id: ExpressionId,
        state: &ValueState,
        deferred: &[UnitOwnershipDeferredFact],
    ) -> bool {
        if self
            .after(checker.unit_expression(id), state, deferred)
            .is_none()
        {
            return false;
        }
        self.phase += 1;
        true
    }
    fn before(
        &mut self,
        checker: &Checker<'_>,
        id: UnitExpressionId,
        reaches: (bool, bool),
        (incoming, states): (&ValueState, &[ValueState]),
        (facts, deferred): (&[PlannerDropFact], &[UnitOwnershipDeferredFact]),
    ) -> Option<()> {
        let [yes, no] = states else {
            return None;
        };
        if reaches != (true, true) || !facts.is_empty() {
            return None;
        }
        if self.phase == 0 && id == self.candidate.controls[0] && deferred.is_empty() {
            let candidate = &self.candidate;
            let [a, p, b, c] = incoming.values.as_slice() else {
                return None;
            };
            let originals = [a.clone(), p.clone(), b.clone(), c.clone()];
            let [a, p, b, c] = &originals;
            if !exact(incoming, &[a, p, b, c])
                || originals.iter().enumerate().any(|(i, o)| {
                    o.symbol != candidate.roots[i]
                        || o.origin != candidate.origins[i]
                        || o.declaration != candidate.origins[i]
                        || o.scope_depth != a.scope_depth
                        || o.indexed_generation.is_some()
                })
                || !exact(yes, &[p, b, c])
                || !exact(no, &[a, p, c])
            {
                return None;
            }
            self.originals = Some(originals);
        } else if self.phase == 2
            && id == self.candidate.controls[1]
            && deferred == [marker(self.candidate.controls[0])]
        {
            let candidate = &self.candidate;
            let [a, p, b, c] = self.originals.as_ref()?;
            if !exact(incoming, &[a, p, b, c]) || !exact(yes, &[p, c]) || !exact(no, &[a, p, b]) {
                return None;
            }
            // These three checked delivery/dispatch rows are from this very
            // traversal, not proofs assembled from separate root observations.
            let moves = [
                observe_move(checker, candidate.calls[0], a.symbol)?,
                observe_move(checker, candidate.calls[1], b.symbol)?,
                observe_move(checker, candidate.calls[2], c.symbol)?,
            ];
            let sources = [
                target_source(checker, moves[0])?,
                target_source(checker, moves[1])?,
                target_source(checker, moves[2])?,
            ];
            if sources
                .iter()
                .enumerate()
                .any(|(i, source)| *source == checker.source_unit || sources[..i].contains(source))
                || moves.iter().enumerate().any(|(i, m)| {
                    moves[..i]
                        .iter()
                        .any(|old| old.call == m.call || old.argument == m.argument)
                })
            {
                return None;
            }
            self.moves = Some(moves);
            self.sources = Some(sources);
        } else {
            return None;
        }
        Some(())
    }
    fn after(
        &self,
        id: UnitExpressionId,
        state: &ValueState,
        deferred: &[UnitOwnershipDeferredFact],
    ) -> Option<()> {
        let [_, p, _, c] = self.originals.as_ref()?;
        match self.phase {
            1 if id == self.candidate.controls[0]
                && deferred == [marker(id)]
                && exact(state, &[p, c]) =>
            {
                Some(())
            }
            3 if id == self.candidate.controls[1]
                && deferred == [marker(self.candidate.controls[0]), marker(id)]
                && exact(state, &[p]) =>
            {
                Some(())
            }
            _ => None,
        }
    }
    fn before_return(
        &mut self,
        id: UnitExpressionId,
        bare: bool,
        state: &ValueState,
        facts: &[PlannerDropFact],
        deferred: &[UnitOwnershipDeferredFact],
    ) -> Option<()> {
        let candidate = &self.candidate;
        let [_, p, _, _] = self.originals.as_ref()?;
        if self.phase!=4 || id!=candidate.returned || !bare || !exact(state,&[p])
            || deferred!=[marker(self.candidate.controls[0]),marker(self.candidate.controls[1])]
            || facts.iter().any(|fact|matches!(fact.target(),PlannerDropTarget::Named(root) if candidate.roots.contains(&root))) {return None;}
        self.frontier = facts.len();
        self.markers = Some(deferred.try_into().ok()?);
        Some(())
    }
    fn after_return(
        &self,
        checker: &Checker<'_>,
        id: UnitExpressionId,
        state: &ValueState,
        facts: &[PlannerDropFact],
    ) -> Option<(SealedHandoff, Vec<UnitDropFact>)> {
        let candidate = &self.candidate;
        let [a, p, b, c] = self.originals.as_ref()?;
        if self.phase != 5 || id != candidate.returned || !exact(state, &[]) {
            return None;
        }
        let actual = facts.get(self.frontier..)?;
        let [sentinel] = actual else {
            return None;
        };
        let ranked = [(0, a), (2, b), (3, c)];
        let peers = [p.clone()];
        let mut order = exit_order::checked_exit_order(id.expression(), &peers, &ranked, actual)?;
        let lanes = [order.next()?, order.next()?, order.next()?, order.next()?];
        if lanes
            != [
                exit_order::ExitLane::Conditional(c.symbol),
                exit_order::ExitLane::Conditional(b.symbol),
                exit_order::ExitLane::Ordinary(*sentinel),
                exit_order::ExitLane::Conditional(a.symbol),
            ]
            || order.next().is_some()
        {
            return None;
        }
        // Preserve the actual exit-order proof. The sentinel is the real
        // ordinary planner row; other lanes carry actual lexical ranks and
        // owner identities, not fabricated named drops.
        let [Some(first), Some(second), Some(third), Some(fourth)] = lanes.map(|lane| match lane {
            exit_order::ExitLane::Conditional(root) => {
                let (rank, _) = ranked.iter().find(|(_, value)| value.symbol == root)?;
                Some(Cleanup::Carrier {
                    root,
                    lexical_rank: *rank,
                })
            }
            exit_order::ExitLane::Ordinary(row) => {
                Some(Cleanup::Named(row.into_unit(checker.source_unit)))
            }
        }) else {
            return None;
        };
        let proof = Proof {
            source: candidate.clone(),
            moves: self.moves?,
            sources: self.sources?,
            sentinel: sentinel.into_unit(checker.source_unit),
            cleanup: [first, second, third, fourth],
        };
        let checked = facts
            .iter()
            .map(|row| row.into_unit(checker.source_unit))
            .collect::<Vec<_>>();
        let sealed = SealedHandoff::from_actual(checker, proof, self.markers?, &checked)?;
        Some((sealed, checked))
    }
}
impl Preparation {
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn before_guarded_third_return(
        &mut self,
        checker: &Checker<'_>,
        id: ExpressionId,
        bare: bool,
        state: &ValueState,
        facts: &[PlannerDropFact],
        deferred: &[UnitOwnershipDeferredFact],
    ) {
        if let Some(watch) = self.guarded_third_watch.as_mut() {
            if watch
                .before_return(checker.unit_expression(id), bare, state, facts, deferred)
                .is_some()
            {
                watch.phase += 1;
            } else {
                self.guarded_third_watch = None;
            }
        }
    }
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn seal_guarded_third_return(
        &mut self,
        checker: &Checker<'_>,
        id: ExpressionId,
        state: &ValueState,
        facts: &[PlannerDropFact],
    ) {
        let Some(watch) = self.guarded_third_watch.take() else {
            return;
        };
        if let Some((sealed, checked)) =
            watch.after_return(checker, checker.unit_expression(id), state, facts)
        {
            if self.completed.is_empty()
                && self.loop_receipts.is_empty()
                && let Some(receipt) = sealed.prepared(checker)
            {
                self.completed.insert(watch.candidate.controls[0], receipt);
            }
            // Markers remain actual planner rows, consumed only by the
            // checked resource view and its dedicated host/Refine route.
            #[cfg(test)]
            record(
                checker.parsed.source_id(),
                watch.candidate.controls,
                sealed,
                checked,
            );
            #[cfg(not(test))]
            drop((sealed, checked));
        }
    }
}

// A test observer receives exactly the production Watch's private seal.
// It does not take part in nomination, traversal, or proof construction.
#[cfg(test)]
#[derive(Debug)]
pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) struct ObservedHandoff {
    pub sealed: SealedHandoff,
    pub checked: Vec<UnitDropFact>,
}
#[cfg(test)]
struct Observer {
    source: SourceId,
    controls: [UnitExpressionId; 2],
    result: Option<ObservedHandoff>,
    ambiguous: bool,
}
#[cfg(test)]
thread_local! {
    static ACTIVE: RefCell<Option<Observer>> = const { RefCell::new(None) };
}
#[cfg(test)]
struct Scope;
#[cfg(test)]
impl Drop for Scope {
    fn drop(&mut self) {
        ACTIVE.with(|slot| {
            let _ = slot.take();
        });
    }
}
#[cfg(test)]
fn record(
    source: SourceId,
    controls: [UnitExpressionId; 2],
    sealed: SealedHandoff,
    checked: Vec<UnitDropFact>,
) {
    ACTIVE.with(|slot| {
        if let Some(observer) = slot.borrow_mut().as_mut()
            && observer.source == source
            && observer.controls == controls
            && observer
                .result
                .replace(ObservedHandoff { sealed, checked })
                .is_some()
        {
            observer.ambiguous = true;
        }
    });
}
#[cfg(test)]
pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn observe<T>(
    source: SourceId,
    controls: [UnitExpressionId; 2],
    run: impl FnOnce() -> T,
) -> (T, Option<ObservedHandoff>) {
    ACTIVE.with(|slot| {
        assert!(
            slot.replace(Some(Observer {
                source,
                controls,
                result: None,
                ambiguous: false
            }))
            .is_none()
        )
    });
    let _scope = Scope;
    let result = run();
    let observer = ACTIVE.with(|slot| slot.take().unwrap());
    println!(
        "CF-X02 production-private Watch observed {:?}, ambiguous={}",
        observer.result, observer.ambiguous
    );
    (
        result,
        if observer.ambiguous {
            None
        } else {
            observer.result
        },
    )
}
