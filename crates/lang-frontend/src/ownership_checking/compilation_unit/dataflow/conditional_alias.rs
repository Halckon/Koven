//! Prove one adjacent immutable if-formation, alias move, and terminal call.
mod nested_choice;
mod owned;
pub(in crate::ownership_checking::compilation_unit) use nested_choice::NestedWitness;

use super::{ActiveLoan, ActiveLoanOwner, ActiveLoanTarget, Checker, Flows, State};
use crate::{
    ast::{ExpressionId, StatementId},
    name_resolution::{SymbolKind, UnitSymbolId},
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, LoanKind, UnitClosureCaptureSource, UnitLoanFact,
        UnitLoanTarget,
    },
    parser::{Expression, Item, Statement, VariableKind, WhenCondition},
    source::Span,
    type_checking::{BuiltinType, ParameterMode, UnitCallTarget, UnitExpressionId, UnitTypeKind},
};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Identity {
    pub(in crate::ownership_checking::compilation_unit) formation: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) source: UnitSymbolId,
    pub(in crate::ownership_checking::compilation_unit) origin: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CapturePolicy {
    Shared,
    Owned,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct OwnedWitness {
    pub(in crate::ownership_checking::compilation_unit) site: Site,
    pub(super) moves: [Span; 2],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Site {
    pub(in crate::ownership_checking::compilation_unit) scope: StatementId,
    pub(in crate::ownership_checking::compilation_unit) statements: [StatementId; 3],
    pub(in crate::ownership_checking::compilation_unit) split: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) call: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) when_condition: Option<UnitExpressionId>,
    pub(super) view_operand: Option<UnitExpressionId>,
    pub(in crate::ownership_checking::compilation_unit) alias_use: Span,
    pub(in crate::ownership_checking::compilation_unit) initial: UnitSymbolId,
    pub(in crate::ownership_checking::compilation_unit) chosen: UnitSymbolId,
    pub(in crate::ownership_checking::compilation_unit) arms: [Identity; 2],
    capture: CapturePolicy,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Witness {
    pub(in crate::ownership_checking::compilation_unit) site: Site,
    pub(super) loans: [ActiveLoan; 2],
    pub(super) view: Option<UnitLoanFact>,
}

pub(super) struct Scope {
    site: Site,
    incoming: [Option<ActiveLoan>; 2],
    moves: [Option<Span>; 2],
    observed_statements: usize,
    when_split_seen: bool,
    retired: bool,
    invalid: bool,
    diagnostics: usize,
    view: Option<UnitLoanFact>,
    view_ended: bool,
}

#[derive(Default)]
pub(super) struct Observations {
    current: Option<Box<Scope>>,
    nested: nested_choice::Observations,
    pub(super) complete: BTreeMap<UnitExpressionId, Option<Witness>>,
    pub(super) owned_complete: BTreeMap<UnitExpressionId, Option<OwnedWitness>>,
}

pub(super) struct Retirement<const N: usize> {
    pub(super) loans: [ActiveLoan; N],
    pub(super) removed: [bool; N],
    pub(super) invalid: bool,
}

impl<const N: usize> Retirement<N> {
    pub(super) fn removed(&mut self, loan: &ActiveLoan) {
        if let Some(index) = self.loans.iter().position(|expected| expected == loan) {
            self.invalid |= std::mem::replace(&mut self.removed[index], true);
        }
    }
}

pub(super) enum AliasRetirement {
    Shared(Retirement<2>),
    Owned { unexpected_loan: bool },
}

impl AliasRetirement {
    pub(super) fn removed(&mut self, loan: &ActiveLoan) {
        match self {
            Self::Shared(watch) => watch.removed(loan),
            Self::Owned { unexpected_loan } => *unexpected_loan = true,
        }
    }
}

impl Scope {
    fn live_pair(&self, state: &State) -> Option<[ActiveLoan; 2]> {
        let [Some(left), Some(right)] = &self.incoming else {
            return None;
        };
        [left, right]
            .into_iter()
            .all(|expected| state.loans.iter().filter(|loan| *loan == expected).count() == 1)
            .then(|| [left.clone(), right.clone()])
    }

    fn binding_is_pair(&self, state: &State, binding: UnitSymbolId) -> bool {
        state.closures.get(&binding).is_some_and(|formations| {
            formations.len() == 2
                && self
                    .site
                    .arms
                    .iter()
                    .all(|arm| formations.contains(&arm.formation))
        })
    }
}

impl Checker<'_> {
    pub(super) fn enter_conditional_alias(
        &mut self,
        scope_id: StatementId,
        elements: &[StatementId],
    ) -> bool {
        if self.conditional_alias.current.is_some() || self.conditional_alias.nested.active() {
            return false;
        }
        let Some(site) = self.conditional_alias_site(scope_id, elements) else {
            return self.enter_nested_callable_choice(scope_id, elements);
        };
        self.conditional_alias.current = Some(Box::new(Scope {
            site,
            incoming: [None, None],
            moves: [None, None],
            observed_statements: 0,
            when_split_seen: false,
            retired: false,
            invalid: false,
            diagnostics: self.diagnostics.len(),
            view: None,
            view_ended: false,
        }));
        true
    }

    pub(super) fn finish_conditional_alias(
        &mut self,
        active: bool,
        checked: &Result<Flows, super::OwnershipCheckingError>,
    ) {
        if !active {
            return;
        }
        let Some(scope) = self.conditional_alias.current.take() else {
            self.finish_nested_callable_choice(checked);
            return;
        };
        let Scope {
            site,
            incoming,
            moves,
            observed_statements,
            when_split_seen,
            retired,
            invalid,
            diagnostics,
            view,
            view_ended,
        } = *scope;
        if site.capture == CapturePolicy::Owned {
            self.finish_owned_alias(
                site,
                moves,
                checked,
                !invalid
                    && retired
                    && diagnostics == self.diagnostics.len()
                    && observed_statements == 3,
            );
            return;
        }
        let witness = (|| {
            let flows = checked.as_ref().ok()?;
            let [Some(left), Some(right)] = incoming else {
                return None;
            };
            (!invalid
                && retired
                && site.when_condition.is_some() == when_split_seen
                && site.view_operand.is_some() == view_ended
                && diagnostics == self.diagnostics.len()
                && observed_statements == 3
                && flows.next.is_some()
                && flows.breaks.is_none()
                && flows.continues.is_none())
            .then(|| Witness {
                site: site.clone(),
                loans: [left, right],
                view,
            })
        })();
        self.conditional_alias
            .complete
            .entry(site.call)
            .and_modify(|previous| {
                if previous.as_ref() != witness.as_ref() {
                    *previous = None;
                }
            })
            .or_insert(witness);
    }

    pub(super) fn observe_alias_when_selector(
        &mut self,
        split: UnitExpressionId,
        condition: ExpressionId,
        outcomes: (bool, bool),
        continues: bool,
    ) {
        let condition = self.unit_expression(condition);
        let Some(scope) = self.conditional_alias.current.as_mut().filter(|scope| {
            scope.site.split == split && scope.site.when_condition == Some(condition)
        }) else {
            return;
        };
        scope.invalid |= scope.when_split_seen || outcomes != (true, true) || !continues;
        scope.when_split_seen = true;
    }

    pub(super) fn conditional_alias_arm(
        &mut self,
        split: UnitExpressionId,
        index: usize,
        flows: &Flows,
    ) {
        self.conditional_alias.nested.arm(split, index, flows);
        let Some(scope) = self
            .conditional_alias
            .current
            .as_mut()
            .filter(|scope| scope.site.split == split)
        else {
            return;
        };
        let Some(state) = &flows.next else { return };
        let arm = &scope.site.arms[index];
        let other = &scope.site.arms[1 - index];
        if scope.site.capture == CapturePolicy::Owned {
            scope.owned_arm(index, flows, state);
            return;
        }
        let mut loans = state
            .loans
            .iter()
            .filter(|loan| loan.owner == ActiveLoanOwner::Closure(arm.formation));
        let Some(loan) = loans.next() else { return };
        if loans.next().is_none()
            && flows.breaks.is_none()
            && flows.continues.is_none()
            && !state
                .loans
                .iter()
                .any(|loan| loan.owner == ActiveLoanOwner::Closure(other.formation))
            && loan.kind == LoanKind::Shared
            && !loan.reserved
            && loan.origin == arm.origin
            && matches!(&loan.target, ActiveLoanTarget::Place(place) if place.root() == arm.source && place.is_root())
        {
            scope.invalid |= scope.incoming[index].replace(loan.clone()).is_some();
        }
    }

    pub(super) fn conditional_alias_statement(&mut self, statement: StatementId, flows: &Flows) {
        self.conditional_alias.nested.statement(statement, flows);
        let Some(scope) = self.conditional_alias.current.as_mut() else {
            return;
        };
        let Some(index) = scope
            .site
            .statements
            .iter()
            .position(|item| *item == statement)
        else {
            return;
        };
        if scope.observed_statements != index {
            scope.invalid = true;
            return;
        }
        let Some(state) = &flows.next else {
            scope.invalid = true;
            return;
        };
        let accepted = match index {
            0 => {
                scope.retains_arms(state)
                    && !state.moved.contains_key(&scope.site.initial)
                    && scope.binding_is_pair(state, scope.site.initial)
            }
            1 => {
                scope.retains_arms(state)
                    && !state.closures.contains_key(&scope.site.initial)
                    && state.moved.get(&scope.site.initial) == Some(&scope.site.alias_use)
                    && !state.moved.contains_key(&scope.site.chosen)
                    && scope.binding_is_pair(state, scope.site.chosen)
            }
            _ => scope.retired && !state.closures.contains_key(&scope.site.chosen),
        };
        scope.invalid |= !accepted || flows.breaks.is_some() || flows.continues.is_some();
        scope.observed_statements += 1;
    }

    pub(super) fn observe_alias_view_fact(&mut self, loan: &UnitLoanFact) {
        let Some(scope) = self.conditional_alias.current.as_mut() else {
            return;
        };
        if scope.site.call == loan.call() && scope.site.view_operand == Some(loan.argument()) {
            if loan.kind() != LoanKind::Shared
                || !matches!(loan.target(), UnitLoanTarget::Place(place)
                    if place.is_root() && place.root() == scope.site.chosen)
            {
                scope.invalid = true;
            } else {
                scope.invalid |= scope.view.replace(loan.clone()).is_some();
            }
        }
    }

    pub(super) fn alias_view_at_dispatch(
        &self,
        call: UnitExpressionId,
        state: &State,
    ) -> Option<ActiveLoan> {
        let scope = self.conditional_alias.current.as_ref()?;
        let fact = scope.view.as_ref()?;
        if scope.site.call != call
            || scope.invalid
            || scope.observed_statements != 2
            || !scope.binding_is_pair(state, scope.site.chosen)
            || scope.live_pair(state).is_none()
        {
            return None;
        }
        let mut exact = state.loans.iter().filter(|loan| loan.owner == ActiveLoanOwner::Call(call)
            && !loan.reserved && loan.kind == LoanKind::Shared && loan.origin == fact.begin_span()
            && matches!((&loan.target, fact.target()), (ActiveLoanTarget::Place(place), UnitLoanTarget::Place(actual)) if place == actual));
        let active = exact.next()?;
        exact.next().is_none().then(|| active.clone())
    }

    pub(super) fn close_alias_view(
        &mut self,
        call: UnitExpressionId,
        before: Option<ActiveLoan>,
        state: &State,
    ) {
        let Some(scope) = self
            .conditional_alias
            .current
            .as_mut()
            .filter(|scope| scope.site.call == call && scope.site.view_operand.is_some())
        else {
            return;
        };
        scope.invalid |= scope.view_ended;
        scope.view_ended = before.is_some_and(|actual| !state.loans.contains(&actual));
    }

    pub(super) fn start_conditional_alias_retirement(
        &self,
        call: UnitExpressionId,
        flows: &Flows,
    ) -> Option<AliasRetirement> {
        let scope = self.conditional_alias.current.as_ref()?;
        if scope.invalid
            || scope.retired
            || scope.site.call != call
            || scope.observed_statements != 2
        {
            return None;
        }
        let state = flows.next.as_ref()?;
        let held = state.pending_closure_calls.get(&call)?;
        if held.len() != 2
            || !scope
                .site
                .arms
                .iter()
                .all(|arm| held.contains(&arm.formation))
            || state.closures.contains_key(&scope.site.chosen)
        {
            return None;
        }
        if scope.site.capture == CapturePolicy::Owned {
            let has_other = state
                .closures
                .values()
                .chain(
                    state
                        .pending_closure_calls
                        .iter()
                        .filter(|(id, _)| **id != call)
                        .map(|(_, origins)| origins),
                )
                .any(|origins| {
                    let held = state.closure_tree(origins.iter().copied());
                    scope
                        .site
                        .arms
                        .iter()
                        .any(|arm| held.contains(&arm.formation))
                });
            return (!has_other && scope.retains_arms(state)).then_some(AliasRetirement::Owned {
                unexpected_loan: false,
            });
        }
        Some(AliasRetirement::Shared(Retirement {
            loans: scope.live_pair(state)?,
            removed: [false; 2],
            invalid: false,
        }))
    }

    pub(super) fn finish_conditional_alias_retirement(
        &mut self,
        call: UnitExpressionId,
        watch: Option<AliasRetirement>,
        flows: &Flows,
    ) {
        if let Some(scope) = self
            .conditional_alias
            .current
            .as_mut()
            .filter(|scope| scope.site.call == call)
        {
            scope.retired = watch.is_some_and(|watch| {
                flows.next.as_ref().is_some_and(|state| {
                    !state.pending_closure_calls.contains_key(&call)
                        && match watch {
                            AliasRetirement::Shared(watch) => {
                                !watch.invalid
                                    && watch.removed == [true; 2]
                                    && watch.loans.iter().all(|loan| !state.loans.contains(loan))
                            }
                            AliasRetirement::Owned { unexpected_loan } => {
                                !unexpected_loan
                                    && scope.site.arms.iter().all(|arm| {
                                        !state.closure_captures.contains_key(&arm.formation)
                                    })
                            }
                        }
                })
            });
        }
    }

    pub(super) fn conditional_capture_identity(&self, lambda: ExpressionId) -> Option<Identity> {
        self.conditional_capture_for(lambda, CapturePolicy::Shared)
    }

    fn conditional_capture_for(
        &self,
        lambda: ExpressionId,
        policy: CapturePolicy,
    ) -> Option<Identity> {
        if !matches!(
            self.parsed.ast().expressions().get(lambda).ok()?.payload(),
            Expression::Lambda { .. }
        ) {
            return None;
        }
        let mut captures = self.captures_of(lambda);
        let capture = captures.next()?;
        let UnitClosureCaptureSource::Symbol(source) = capture.source() else {
            return None;
        };
        if captures.next().is_some()
            || match policy {
                CapturePolicy::Shared => capture.borrow_kind() != Some(LoanKind::Shared),
                CapturePolicy::Owned => {
                    capture.mode() != ClosureCaptureMode::Owned
                        || capture.effect() != ClosureCaptureEffect::Move
                }
            }
            || !self.is_move_only_variable(source)
        {
            return None;
        }
        Some(Identity {
            formation: self.unit_expression(lambda),
            source,
            origin: capture.reference_span(),
        })
    }

    fn conditional_alias_site(&self, scope: StatementId, elements: &[StatementId]) -> Option<Site> {
        let [first, alias, invoke] = *elements else {
            return None;
        };
        let ast = self.parsed.ast();
        let payload = |id| ast.expressions().get(id).ok().map(|node| node.payload());
        let ungroup = |mut id| {
            while let Expression::Group { expression } = payload(id)? {
                id = *expression;
            }
            Some(id)
        };
        let declaration = |statement| {
            let Statement::LocalVariable { declaration } =
                ast.statements().get(statement).ok()?.payload()
            else {
                return None;
            };
            let Item::Variable {
                kind,
                name,
                initializer,
                ..
            } = ast.items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            Some((*kind, *self.marker_symbol(*name)?, ungroup(*initializer)?))
        };
        let reference = |expression| {
            let node = ast.expressions().get(expression).ok()?;
            if !matches!(node.payload(), Expression::Name) {
                return None;
            }
            Some((self.reference_symbol(node.span())?, node.span()))
        };
        let (first_kind, initial, split) = declaration(first)?;
        let (VariableKind::Val, chosen, alias_rhs) = declaration(alias)? else {
            return None;
        };
        let (VariableKind::Val, _, call) = declaration(invoke)? else {
            return None;
        };
        let capture = match first_kind {
            VariableKind::Val => CapturePolicy::Shared,
            VariableKind::Var => CapturePolicy::Owned,
            VariableKind::BorrowVal(_) => return None,
        };
        let (alias_binding, alias_use) = reference(alias_rhs)?;
        if initial != alias_binding
            || initial == chosen
            || !self.is_move_only_variable(initial)
            || !self.is_move_only_variable(chosen)
            || self.statement_live_after[alias.index()].contains(&initial)
            || self.statement_live_after[invoke.index()].contains(&chosen)
        {
            return None;
        }
        let Expression::Call {
            callee, arguments, ..
        } = payload(call)?
        else {
            return None;
        };
        let call = self.unit_expression(call);
        let typed = self.typed.call(call)?;
        if typed.aborts()
            || typed.receiver().is_some()
            || typed.borrow_return().is_some()
            || !matches!(
                self.typed.types().get(typed.return_type()),
                Some(UnitTypeKind::Builtin(BuiltinType::Unit))
            )
        {
            return None;
        }
        let view_operand = match (typed.target(), arguments.as_slice(), typed.arguments()) {
            (UnitCallTarget::FunctionValue, [], [])
                if reference(ungroup(*callee)?)?.0 == chosen =>
            {
                None
            }
            (UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_), [one], [parameter])
                if parameter.mode() == ParameterMode::Borrow
                    && parameter.argument_index() == 0
                    && parameter.parameter_index() == 0
                    && reference(ungroup(one.value)?)?.0 == chosen
                    && matches!(self.typed.types().get(parameter.parameter_type()),
                        Some(UnitTypeKind::Function { parameters, return_type, .. })
                        if parameters.is_empty() && matches!(self.typed.types().get(*return_type),
                            Some(UnitTypeKind::Builtin(BuiltinType::Unit)))) =>
            {
                Some(self.unit_expression(one.value))
            }
            _ => return None,
        };
        if capture == CapturePolicy::Owned && view_operand.is_some() {
            return None;
        }
        let (condition, then_branch, other, when_condition) = match payload(split)? {
            Expression::If {
                condition,
                then_branch,
                else_branch: Some(other),
                ..
            } => (*condition, *then_branch, *other, None),
            Expression::When {
                subject: None,
                entries,
                ..
            } if view_operand.is_none() && capture == CapturePolicy::Shared => {
                let [first, otherwise] = entries.as_slice() else {
                    return None;
                };
                let [WhenCondition::Expression(condition)] = first.conditions.as_slice() else {
                    return None;
                };
                if first.else_span.is_some()
                    || otherwise.else_span.is_none()
                    || !otherwise.conditions.is_empty()
                {
                    return None;
                }
                (
                    *condition,
                    first.body,
                    otherwise.body,
                    Some(self.unit_expression(*condition)),
                )
            }
            _ => return None,
        };
        if self.symbol_kind(reference(condition)?.0) != Some(SymbolKind::ValueParameter) {
            return None;
        }
        let arm = |body| {
            let node = ast.statements().get(body).ok()?;
            let node = match node.payload() {
                Statement::ControlBody { elements } => {
                    let [statement] = elements.as_slice() else {
                        return None;
                    };
                    ast.statements().get(*statement).ok()?
                }
                _ => node,
            };
            let Statement::Expression { expression } = node.payload() else {
                return None;
            };
            let lambda = ungroup(*expression)?;
            self.conditional_capture_for(lambda, capture)
        };
        let arms = [arm(then_branch)?, arm(other)?];
        if arms[0].formation == arms[1].formation || arms[0].source == arms[1].source {
            return None;
        }
        Some(Site {
            scope,
            statements: [first, alias, invoke],
            split: self.unit_expression(split),
            call,
            when_condition,
            view_operand,
            alias_use,
            initial,
            chosen,
            arms,
            capture,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ownership_checking::compilation_unit::formed_tests::Fixture;

    const ORIGINAL: &str = "fun read(xs: List<Int>) {}\nfun invoke(f: () -> Unit) { val used = f() }\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean) { val f: () -> Unit = if (flag) ({ read(xs) }) else ({ read(ys) })\nval chosen = f\nval used = chosen() }";

    #[test]
    fn original_conditional_alias_retires_the_actual_moved_lineage() {
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("conditional-alias.ko", ORIGINAL, rooted);
            let shared = fixture.shared();
            assert!(shared.clone().validate().is_ok());
            let raw = fixture.dataflow(&fixture.parts(&shared));
            assert!(raw.deferred.is_empty(), "{:?}", raw.deferred);
            let [receipt] = raw.conditional_aliases.as_slice() else {
                panic!(
                    "actual formation, move, and terminal retirement expected, rooted={rooted}; raw drops={:?}",
                    raw.drops
                );
            };
            let witness = &receipt.witness;
            let id = |text| UnitExpressionId::new(fixture.source(0), fixture.expression(0, text));
            assert_eq!(
                witness.site.split,
                id("if (flag) ({ read(xs) }) else ({ read(ys) })")
            );
            assert_eq!(witness.site.call, id("chosen()"));
            let source = fixture.source(0);
            let resolution = fixture.names.names().source_units()[source.index()].resolution();
            let original_binding = resolution
                .symbols()
                .iter()
                .find(|symbol| symbol.name() == "f" && symbol.kind() == SymbolKind::Variable)
                .unwrap();
            assert_eq!(
                witness.site.initial,
                UnitSymbolId::new(source, original_binding.id())
            );
            assert_eq!(witness.site.chosen, fixture.local(0, "chosen"));
            assert_eq!(fixture.sources.slice(witness.site.alias_use), Ok("f"));
            for ((arm, loan), (expression, source)) in witness
                .site
                .arms
                .iter()
                .zip(&witness.loans)
                .zip([("{ read(xs) }", "xs"), ("{ read(ys) }", "ys")])
            {
                assert_eq!(arm.formation, id(expression));
                assert_eq!(loan.owner, ActiveLoanOwner::Closure(arm.formation));
                assert_eq!(fixture.sources.slice(loan.origin), Ok(source));
                assert!(
                    matches!(&loan.target, ActiveLoanTarget::Place(place) if place.root() == arm.source)
                );
            }
            use crate::ownership_checking::{
                UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
            };
            let returned = UnitDropPoint::CallReturn(witness.site.call);
            assert_eq!(receipt.flat_chosen.point(), returned);
            assert_eq!(
                receipt.flat_chosen.target(),
                UnitDropTarget::Named(witness.site.chosen)
            );
            assert_eq!(
                raw.drops
                    .iter()
                    .filter(|row| **row == receipt.flat_chosen)
                    .count(),
                1
            );
            for (index, ((rows, actions), (selected, capture))) in receipt
                .branch_exits
                .iter()
                .zip(&receipt.arms)
                .zip(witness.site.arms.iter().zip(&witness.loans))
                .enumerate()
            {
                let skipped = &witness.site.arms[1 - index];
                for arm in [selected, skipped] {
                    let row = rows
                        .iter()
                        .find(|row| row.target() == UnitDropTarget::Named(arm.source))
                        .unwrap();
                    assert_eq!(
                        row.point(),
                        UnitDropPoint::BranchExit {
                            control: witness.site.split,
                            branch: index
                        }
                    );
                    assert_eq!(raw.drops.iter().filter(|fact| *fact == row).count(), 1);
                }
                let [
                    Action::EndCaptureLoan { closure, source },
                    Action::Drop(environment),
                    Action::Drop(backing),
                ] = actions
                else {
                    panic!("selected capture closes before the two scoped drops");
                };
                assert_eq!(*closure, selected.formation);
                assert_eq!(*source, UnitClosureCaptureSource::Symbol(selected.source));
                assert_eq!(capture.owner, ActiveLoanOwner::Closure(*closure));
                assert_eq!(*environment, receipt.flat_chosen);
                assert_eq!(backing.point(), returned);
                assert_eq!(backing.target(), UnitDropTarget::Named(selected.source));
                assert!(!raw.drops.contains(backing));
            }
            for invalid in [
                ORIGINAL.replace("read(ys)", "read(xs)"),
                ORIGINAL.replace("val chosen = f", "var chosen = f"),
                ORIGINAL.replace(
                    "val used = chosen()",
                    "val used = chosen()\nval again = chosen()",
                ),
                ORIGINAL.replace("val chosen = f", "val spare = 0\nval chosen = f"),
            ] {
                let fixture =
                    Fixture::standard_source("conditional-alias-negative.ko", &invalid, rooted);
                let shared = fixture.shared();
                let raw = fixture.dataflow(&fixture.parts(&shared));
                assert!(raw.conditional_aliases.is_empty(), "{invalid}");
            }
        }
    }
    #[test]
    fn original_conditional_alias_borrow_view_retires_before_the_selected_capture() {
        let text = ORIGINAL.replace("val used = chosen()", "val used = invoke(chosen)");
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("conditional-alias-view.ko", &text, rooted);
            let shared = fixture.shared();
            assert!(shared.clone().validate().is_ok());
            let raw = fixture.dataflow(&fixture.parts(&shared));
            assert!(raw.deferred.is_empty());
            let [receipt] = raw.conditional_aliases.as_slice() else {
                panic!(
                    "actual chosen view and retirement, rooted={rooted}: {:?}",
                    raw.drops
                );
            };
            let witness = &receipt.witness;
            assert_eq!(receipt.view_end.as_ref(), witness.view.as_ref());
            let id = |text| UnitExpressionId::new(fixture.source(0), fixture.expression(0, text));
            assert_eq!(witness.site.call, id("invoke(chosen)"));
            assert_eq!(witness.site.view_operand, Some(id("chosen")));
            let fact = witness.view.as_ref().unwrap();
            assert_eq!(fact.kind(), LoanKind::Shared);
            assert_eq!(fact.call(), witness.site.call);
            assert_eq!(Some(fact.argument()), witness.site.view_operand);
            assert_eq!(raw.loans.iter().filter(|row| *row == fact).count(), 1);
            assert!(
                matches!(fact.target(), UnitLoanTarget::Place(place) if place.root() == witness.site.chosen && place.is_root())
            );
            assert_eq!(
                witness
                    .loans
                    .each_ref()
                    .map(|loan| fixture.sources.slice(loan.origin).unwrap()),
                ["xs", "ys"]
            );
            use crate::ownership_checking::{
                UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
            };
            let point = UnitDropPoint::CallReturn(witness.site.call);
            assert_eq!(receipt.flat_chosen.point(), point);
            assert_eq!(
                receipt.flat_chosen.target(),
                UnitDropTarget::Named(witness.site.chosen)
            );
            assert_eq!(
                raw.drops
                    .iter()
                    .filter(|row| **row == receipt.flat_chosen)
                    .count(),
                1
            );
            for (index, (arm, plan)) in witness.site.arms.iter().zip(&receipt.arms).enumerate() {
                let [
                    Action::EndCaptureLoan { closure, source },
                    Action::Drop(chosen),
                    Action::Drop(backing),
                ] = plan
                else {
                    panic!("expected exact capture teardown after the real view end");
                };
                assert_eq!(*closure, arm.formation);
                assert_eq!(*source, UnitClosureCaptureSource::Symbol(arm.source));
                assert_eq!(*chosen, receipt.flat_chosen);
                assert_eq!(backing.point(), point);
                assert_eq!(backing.target(), UnitDropTarget::Named(arm.source));
                assert!(!raw.drops.contains(backing));
                let unselected = witness.site.arms[1 - index].source;
                assert!(receipt.branch_exits[index].iter().any(|row| {
                    row.target() == UnitDropTarget::Named(unselected)
                        && row.point()
                            == UnitDropPoint::BranchExit {
                                control: witness.site.split,
                                branch: index,
                            }
                        && raw.drops.contains(row)
                }));
            }
            for invalid in [
                text.replace("read(ys)", "read(xs)"),
                text.replace(
                    "val used = invoke(chosen)",
                    "val used = invoke(chosen)\nval again = invoke(chosen)",
                ),
                text.replace("val chosen = f", "var chosen = f"),
            ] {
                let fixture = Fixture::standard_source(
                    "conditional-alias-view-negative.ko",
                    &invalid,
                    rooted,
                );
                let shared = fixture.shared();
                let raw = fixture.dataflow(&fixture.parts(&shared));
                assert!(raw.conditional_aliases.is_empty());
            }
        }
    }
    #[test]
    fn original_conditional_alias_when_observes_its_two_actual_entries() {
        const IF: &str = "if (flag) ({ read(xs) }) else ({ read(ys) })";
        const WHEN: &str = "when { flag -> ({ read(xs) })\nelse -> ({ read(ys) }) }";
        let text = ORIGINAL.replace(IF, WHEN);
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("conditional-alias-when.ko", &text, rooted);
            let shared = fixture.shared();
            assert!(shared.clone().validate().is_ok());
            let raw = fixture.dataflow(&fixture.parts(&shared));
            assert!(raw.deferred.is_empty(), "{:?}", raw.deferred);
            let [receipt] = raw.conditional_aliases.as_slice() else {
                panic!(
                    "scoped cleanup of both actual when entries, rooted={rooted}: {:?}",
                    raw.drops
                );
            };
            let witness = &receipt.witness;
            let id = |text| UnitExpressionId::new(fixture.source(0), fixture.expression(0, text));
            assert_eq!(witness.site.split, id(WHEN));
            assert_eq!(witness.site.when_condition, Some(id("flag")));
            assert_eq!(witness.site.call, id("chosen()"));
            assert!(witness.view.is_none());
            use crate::ownership_checking::{
                UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
            };
            let returned = UnitDropPoint::CallReturn(witness.site.call);
            assert_eq!(receipt.flat_chosen.point(), returned);
            assert_eq!(
                receipt.flat_chosen.target(),
                UnitDropTarget::Named(witness.site.chosen)
            );
            assert_eq!(
                raw.drops
                    .iter()
                    .filter(|row| **row == receipt.flat_chosen)
                    .count(),
                1
            );
            for (index, (formation, root)) in [("{ read(xs) }", "xs"), ("{ read(ys) }", "ys")]
                .into_iter()
                .enumerate()
            {
                let arm = &witness.site.arms[index];
                let skipped = &witness.site.arms[1 - index];
                assert_eq!(arm.formation, id(formation));
                assert_eq!(fixture.sources.slice(arm.origin), Ok(root));
                let point = UnitDropPoint::BranchExit {
                    control: witness.site.split,
                    branch: index,
                };
                for source in [arm.source, skipped.source] {
                    let rows = receipt.branch_exits[index]
                        .iter()
                        .filter(|row| row.target() == UnitDropTarget::Named(source))
                        .collect::<Vec<_>>();
                    let [row] = rows.as_slice() else {
                        panic!("one flat row per origin");
                    };
                    assert_eq!(row.point(), point);
                    assert_eq!(raw.drops.iter().filter(|flat| *flat == *row).count(), 1);
                }
                let [
                    Action::EndCaptureLoan { closure, source },
                    Action::Drop(environment),
                    Action::Drop(backing),
                ] = receipt.arms[index].as_slice()
                else {
                    panic!("selected when cleanup must own exactly three ordered actions");
                };
                assert_eq!(*closure, arm.formation);
                assert_eq!(*source, UnitClosureCaptureSource::Symbol(arm.source));
                assert_eq!(*environment, receipt.flat_chosen);
                assert_eq!(backing.point(), returned);
                assert_eq!(backing.target(), UnitDropTarget::Named(arm.source));
                assert!(!raw.drops.contains(backing));
            }
            for invalid in [
                text.replace("read(ys)", "read(xs)"),
                text.replace("val used = chosen()", "val used = invoke(chosen)"),
                text.replace("flag ->", "true ->"),
                text.replace("flag ->", "flag, true ->"),
                text.replace("when { flag ->", "when (flag) { true ->"),
                text.replace("else ->", "false -> ({ read(ys) })\nelse ->"),
            ] {
                let fixture = Fixture::standard_source(
                    "conditional-alias-when-negative.ko",
                    &invalid,
                    rooted,
                );
                let shared = fixture.shared();
                let raw = fixture.dataflow(&fixture.parts(&shared));
                assert!(raw.conditional_aliases.is_empty(), "{invalid}");
            }
        }
    }
}
