//! Prove an adjacent conditional formation, optional alias move, and terminal call.
mod nested_choice;
mod owned;
pub(super) mod previous_pick;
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
    pub(in crate::ownership_checking::compilation_unit) statements: [StatementId; 2],
    pub(in crate::ownership_checking::compilation_unit) split: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) call: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) prefix:
        Option<(StatementId, UnitExpressionId)>,
    pub(in crate::ownership_checking::compilation_unit) preformed:
        Option<[(StatementId, UnitSymbolId); 2]>,
    pub(in crate::ownership_checking::compilation_unit) idle_provider: Option<StatementId>,
    pub(in crate::ownership_checking::compilation_unit) when_condition: Option<UnitExpressionId>,
    pub(super) view_operand: Option<UnitExpressionId>,
    pub(in crate::ownership_checking::compilation_unit) alias: Option<(StatementId, Span)>,
    pub(in crate::ownership_checking::compilation_unit) initial: UnitSymbolId,
    pub(in crate::ownership_checking::compilation_unit) chosen: UnitSymbolId,
    pub(in crate::ownership_checking::compilation_unit) arms: [Identity; 2],
    capture: CapturePolicy,
}

impl Site {
    pub(in crate::ownership_checking::compilation_unit) fn same_owned_source(&self) -> bool {
        self.capture == CapturePolicy::Owned && self.arms[0].source == self.arms[1].source
    }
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
    prefix_completed: bool,
    invalid: bool,
    diagnostics: usize,
    view: Option<UnitLoanFact>,
    view_ended: bool,
}

#[derive(Default)]
pub(super) struct Observations {
    current: Option<Box<Scope>>,
    nested: nested_choice::Observations,
    previous_pick: previous_pick::Observations,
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
    Shared(Box<Retirement<2>>),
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
            prefix_completed: false,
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
            prefix_completed,
            invalid,
            diagnostics,
            view,
            view_ended,
        } = *scope;
        if site.capture == CapturePolicy::Owned {
            let idle_verified = site.idle_provider.is_some() == prefix_completed;
            self.finish_owned_alias(
                site,
                moves,
                checked,
                !invalid
                    && retired
                    && diagnostics == self.diagnostics.len()
                    && observed_statements == 3
                    && idle_verified,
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
                && observed_statements
                    == 2 + usize::from(site.alias.is_some()) + usize::from(site.prefix.is_some())
                && site.prefix.is_some() == prefix_completed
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
        if let Some(prelude) = scope.site.preformed
            && statement == prelude[1].0
        {
            scope.invalid |= !flows.next.as_ref().is_some_and(|state| {
                // Each bare-name arm is checked after its selected holder is
                // taken: exact surviving Shared loan and no skipped loan.
                // The prelude only authenticates the two immutable bindings.
                prelude
                    .iter()
                    .zip(&scope.site.arms)
                    .all(|((_, symbol), arm)| {
                        state.closures.get(symbol).is_some_and(|origins| {
                            origins.len() == 1 && origins.contains(&arm.formation)
                        })
                    })
            });
            return;
        }
        let has_alias = usize::from(scope.site.alias.is_some());
        let has_prefix =
            usize::from(scope.site.prefix.is_some() || scope.site.idle_provider.is_some());
        let [first, terminal] = scope.site.statements;
        let index = if statement == first {
            0
        } else if scope.site.alias.is_some_and(|(id, _)| id == statement) {
            1
        } else if scope.site.prefix.is_some_and(|(id, _)| id == statement)
            || scope.site.idle_provider == Some(statement)
        {
            1 + has_alias
        } else if statement == terminal {
            1 + has_alias + has_prefix
        } else {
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
            1 if has_alias != 0 => {
                scope.retains_arms(state)
                    && !state.closures.contains_key(&scope.site.initial)
                    && state.moved.get(&scope.site.initial).copied()
                        == scope.site.alias.map(|(_, span)| span)
                    && !state.moved.contains_key(&scope.site.chosen)
                    && scope.binding_is_pair(state, scope.site.chosen)
            }
            index if has_prefix != 0 && index == 1 + has_alias => {
                scope.prefix_completed
                    && scope.retains_arms(state)
                    && scope.binding_is_pair(state, scope.site.chosen)
            }
            _ => scope.retired && !state.closures.contains_key(&scope.site.chosen),
        };
        scope.invalid |= !accepted || flows.breaks.is_some() || flows.continues.is_some();
        scope.observed_statements += 1;
    }

    pub(super) fn observe_idle_owned_provider(&mut self, statement: StatementId, body: &Flows) {
        let Some(scope) = self
            .conditional_alias
            .current
            .as_mut()
            .filter(|scope| scope.site.idle_provider == Some(statement))
        else {
            return;
        };
        let preserved = scope.observed_statements == 1
            && body.breaks.is_none()
            && body.continues.is_none()
            && body.next.as_ref().is_some_and(|state| {
                scope.binding_is_pair(state, scope.site.chosen) && scope.retains_arms(state)
            });
        scope.invalid |= !preserved || scope.prefix_completed;
        scope.prefix_completed = !scope.invalid;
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
            || scope.observed_statements != 1 + usize::from(scope.site.alias.is_some())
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
            || scope.observed_statements
                != 1 + usize::from(scope.site.alias.is_some())
                    + usize::from(scope.site.prefix.is_some() || scope.site.idle_provider.is_some())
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
        Some(AliasRetirement::Shared(Box::new(Retirement {
            loans: scope.live_pair(state)?,
            removed: [false; 2],
            invalid: false,
        })))
    }

    pub(super) fn finish_conditional_alias_retirement(
        &mut self,
        call: UnitExpressionId,
        watch: Option<AliasRetirement>,
        flows: &Flows,
    ) {
        if let Some(scope) = self.conditional_alias.current.as_mut()
            && scope.site.prefix.is_some_and(|(_, prefix)| prefix == call)
        {
            scope.invalid |= scope.prefix_completed
                || scope.observed_statements != 1 + usize::from(scope.site.alias.is_some())
                || !flows.next.as_ref().is_some_and(|state| {
                    !state.pending_closure_calls.contains_key(&call)
                        && scope.binding_is_pair(state, scope.site.chosen)
                        && scope.live_pair(state).is_some()
                });
            scope.prefix_completed = !scope.invalid;
        }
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
        // Only an exact pair of immutable formations preceding the split.
        // Keep the declaration order; the arm names must resolve to these holders.
        let prelude = match *elements {
            [left, right, _, _] => {
                let literal = |id| {
                    let (VariableKind::Val, symbol, init) = declaration(id)? else {
                        return None;
                    };
                    matches!(payload(init)?, Expression::Lambda { .. }).then_some((id, symbol))
                };
                literal(left).zip(literal(right)).map(|(a, b)| [a, b])
            }
            _ => None,
        };
        let tail = if prelude.is_some() {
            &elements[2..]
        } else {
            elements
        };
        let (first, alias, prefix_statement, invoke) = match *tail {
            [first, invoke] => (first, None, None, invoke),
            [first, prefix, invoke]
                if matches!(
                    self.parsed.ast().statements().get(prefix).ok()?.payload(),
                    Statement::For { .. }
                ) =>
            {
                (first, None, Some(prefix), invoke)
            }
            [first, alias, invoke] => (first, Some(alias), None, invoke),
            [first, alias, prefix, invoke] => (first, Some(alias), Some(prefix), invoke),
            _ => return None,
        };
        let reference = |expression| {
            let node = ast.expressions().get(expression).ok()?;
            if !matches!(node.payload(), Expression::Name) {
                return None;
            }
            Some((self.reference_symbol(node.span())?, node.span()))
        };
        let (first_kind, initial, split) = declaration(first)?;
        let (VariableKind::Val, _, call) = declaration(invoke)? else {
            return None;
        };
        let idle_provider = if alias.is_none() {
            prefix_statement.filter(|statement| {
                let is_marker = || {
                    let (_, _, body) = self.retained_alias_for(*statement)?;
                    let (VariableKind::Val, _, literal) = declaration(body)? else {
                        return None;
                    };
                    matches!(
                        payload(literal)?,
                        Expression::Literal(crate::parser::LiteralKind::Integer(_))
                    )
                    .then_some(())
                };
                is_marker().is_some()
            })
        } else {
            None
        };
        let (capture, chosen, alias) = if let Some(alias) = alias {
            let (VariableKind::Val, chosen, alias_rhs) = declaration(alias)? else {
                return None;
            };
            let (alias_binding, alias_use) = reference(alias_rhs)?;
            if initial != alias_binding
                || initial == chosen
                || self.statement_live_after[alias.index()].contains(&initial)
            {
                return None;
            }
            let capture = match first_kind {
                VariableKind::Val => CapturePolicy::Shared,
                VariableKind::Var => CapturePolicy::Owned,
                VariableKind::BorrowVal(_) => return None,
            };
            (capture, chosen, Some((alias, alias_use)))
        } else if prefix_statement.is_none() {
            // A direct immutable holder can lend its selected environment to
            // one terminal view call. No alias move or loop is implied.
            if first_kind != VariableKind::Val {
                return None;
            }
            (CapturePolicy::Shared, initial, None)
        } else {
            if first_kind != VariableKind::Var {
                return None;
            }
            (
                if idle_provider.is_some() {
                    CapturePolicy::Owned
                } else {
                    CapturePolicy::Shared
                },
                initial,
                None,
            )
        };
        if !self.is_move_only_variable(initial)
            || !self.is_move_only_variable(chosen)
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
        if (capture == CapturePolicy::Owned && view_operand.is_some())
            || (alias.is_none() && prefix_statement.is_none() && view_operand.is_none())
        {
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
        let prefix = if let Some(statement) = prefix_statement.filter(|_| idle_provider.is_none()) {
            if capture != CapturePolicy::Shared
                || view_operand.is_some()
                || when_condition.is_some()
                || !self.statement_live_after[statement.index()].contains(&chosen)
            {
                return None;
            }
            let call_statement = if matches!(
                ast.statements().get(statement).ok()?.payload(),
                Statement::For { .. }
            ) {
                self.retained_alias_for(statement)?.2
            } else {
                statement
            };
            let (VariableKind::Val, _, expression) = declaration(call_statement)? else {
                return None;
            };
            let Expression::Call {
                callee, arguments, ..
            } = payload(expression)?
            else {
                return None;
            };
            let id = self.unit_expression(expression);
            let descriptor = self.typed.call(id)?;
            if !arguments.is_empty()
                || reference(ungroup(*callee)?)?.0 != chosen
                || id == call
                || descriptor.target() != UnitCallTarget::FunctionValue
                || descriptor.aborts()
                || descriptor.receiver().is_some()
                || descriptor.borrow_return().is_some()
                || !descriptor.arguments().is_empty()
                || descriptor.return_type() != typed.return_type()
            {
                return None;
            }
            if alias.is_none() {
                let Expression::Call {
                    callee: terminal, ..
                } = payload(call.expression())?
                else {
                    return None;
                };
                let (_, first_use) = reference(ungroup(*callee)?)?;
                let (_, last_use) = reference(ungroup(*terminal)?)?;
                let span = ast.statements().get(scope).ok()?.span();
                let mut uses = self
                    .references_by_span
                    .range((span.start(), 0)..(span.end(), 0))
                    .filter_map(|(key, symbol)| (*symbol == chosen).then_some(*key));
                if !uses
                    .by_ref()
                    .eq([super::span_key(first_use), super::span_key(last_use)])
                {
                    return None;
                }
            }
            Some((statement, id))
        } else {
            None
        };
        if let Some(provider) = idle_provider {
            if view_operand.is_some()
                || when_condition.is_some()
                || !self.statement_live_after[provider.index()].contains(&chosen)
            {
                return None;
            }
            let (_, terminal_use) = reference(ungroup(*callee)?)?;
            let span = ast.statements().get(scope).ok()?.span();
            if !self
                .references_by_span
                .range((span.start(), 0)..(span.end(), 0))
                .filter_map(|(key, symbol)| (*symbol == chosen).then_some(*key))
                .eq([super::span_key(terminal_use)])
            {
                return None;
            }
        }
        if self.symbol_kind(reference(condition)?.0) != Some(SymbolKind::ValueParameter) {
            return None;
        }
        let arm = |body, index: usize| {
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
            let lambda = if let Some(bindings) = prelude {
                let (statement, binding) = bindings[index];
                // Refine consumes the authored bare name, not a normalized leaf.
                if reference(*expression)?.0 != binding
                    || !self.is_move_only_variable(binding)
                    || self.statement_live_after[first.index()].contains(&binding)
                {
                    return None;
                }
                declaration(statement)?.2
            } else {
                ungroup(*expression)?
            };
            self.conditional_capture_for(lambda, capture)
        };
        let arms = [arm(then_branch, 0)?, arm(other, 1)?];
        if arms[0].formation == arms[1].formation
            || (capture == CapturePolicy::Shared && arms[0].source == arms[1].source)
            || (idle_provider.is_some() && arms[0].source != arms[1].source)
        {
            return None;
        }
        Some(Site {
            scope,
            statements: [first, invoke],
            preformed: prelude,
            prefix,
            idle_provider,
            split: self.unit_expression(split),
            call,
            when_condition,
            view_operand,
            alias,
            initial,
            chosen,
            arms,
            capture,
        })
    }

    fn retained_alias_for(
        &self,
        statement: StatementId,
    ) -> Option<(ExpressionId, StatementId, StatementId)> {
        use crate::type_checking::{
            IterationProvider, SequentialContainerKind, UnitSequentialIterationBinding,
            UnitStatementId,
        };
        let ast = self.parsed.ast();
        let Statement::For { source, body, .. } = ast.statements().get(statement).ok()?.payload()
        else {
            return None;
        };
        let provider = self
            .typed
            .sequential_iteration(UnitStatementId::new(self.source_unit, statement))?;
        if provider.source() != self.unit_expression(*source)
            || provider.provider() != IterationProvider::Sequential(SequentialContainerKind::List)
            || provider.binding() != &UnitSequentialIterationBinding::Discard
            || self.typed.types().get(provider.element_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
        {
            return None;
        }
        let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
            return None;
        };
        let [only] = elements.as_slice() else {
            return None;
        };
        Some((*source, *body, *only))
    }
}

#[cfg(test)]
mod tests;
