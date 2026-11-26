//! Exact single concrete previous environment with asymmetric borrow/move arms.
use super::*;
use crate::parser::NameMarker;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Site {
    pub(in crate::ownership_checking::compilation_unit) scope: StatementId,
    pub(in crate::ownership_checking::compilation_unit) initial: StatementId,
    pub(in crate::ownership_checking::compilation_unit) joined: StatementId,
    pub(in crate::ownership_checking::compilation_unit) terminal: StatementId,
    pub(in crate::ownership_checking::compilation_unit) previous: UnitSymbolId,
    pub(in crate::ownership_checking::compilation_unit) wrapper: UnitSymbolId,
    pub(in crate::ownership_checking::compilation_unit) destination: UnitSymbolId,
    pub(in crate::ownership_checking::compilation_unit) prior: Identity,
    pub(in crate::ownership_checking::compilation_unit) next: Identity,
    pub(in crate::ownership_checking::compilation_unit) split: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) call: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) tails: [UnitExpressionId; 2],
    move_spans: [Span; 2],
    pub(in crate::ownership_checking::compilation_unit) first: Option<First>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct First {
    pub(in crate::ownership_checking::compilation_unit) split: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) arms: [Identity; 2],
    tails: [UnitExpressionId; 2],
}

#[derive(Default)]
pub(super) struct Observations {
    current: Option<Box<Observation>>,
    pub(in crate::ownership_checking::compilation_unit) complete:
        BTreeMap<UnitExpressionId, Option<Site>>,
}

struct Observation {
    site: Site,
    armed: [bool; 2],
    first_armed: [bool; 2],
    invalid: bool,
    diagnostics: usize,
}

impl Checker<'_> {
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn begin_previous_pick(
        &mut self,
        scope: StatementId,
        elements: &[StatementId],
    ) -> bool {
        if self.conditional_alias.previous_pick.current.is_some() {
            return false;
        }
        let Some(site) = self.previous_pick_site(scope, elements) else {
            return false;
        };
        self.conditional_alias.previous_pick.current = Some(Box::new(Observation {
            site,
            armed: [false; 2],
            first_armed: [false; 2],
            invalid: false,
            diagnostics: self.diagnostics.len(),
        }));
        true
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn previous_pick_arm(
        &mut self,
        split: UnitExpressionId,
        arm: usize,
        flows: &Flows,
    ) {
        let Some(capture) = self.conditional_alias.previous_pick.current.as_mut() else {
            return;
        };
        let site = &capture.site;
        let proved = |identity: &Identity, state: &State| {
            let mut matches = state.loans.iter().filter(|loan| {
                loan.owner == ActiveLoanOwner::Closure(identity.formation)
                    && loan.kind == LoanKind::Shared
                    && loan.origin == identity.origin
                    && matches!(&loan.target, ActiveLoanTarget::Place(place)
                        if place.is_root() && place.root() == identity.source)
            });
            matches.next().is_some() && matches.next().is_none()
        };
        if let Some(first) = &site.first
            && first.split == split
        {
            let selected = &first.arms[arm];
            let other = &first.arms[1 - arm];
            let proved = flows.next.as_ref().is_some_and(|state| {
                let actual = state.closure_results.get(&first.tails[arm]);
                proved(selected, state)
                    && !proved(other, state)
                    && actual.is_some_and(|origins| {
                        origins.len() == 1 && origins.contains(&selected.formation)
                    })
                    && flows.breaks.is_none()
                    && flows.continues.is_none()
            });
            capture.invalid |= !proved || std::mem::replace(&mut capture.first_armed[arm], true);
            return;
        }
        if site.split != split {
            return;
        }
        let result = flows.next.as_ref().is_some_and(|state| {
            if !proved(&site.prior, state) || flows.breaks.is_some() || flows.continues.is_some() {
                return false;
            }
            if let Some(first) = &site.first
                && !first.arms.iter().all(|prior| proved(prior, state))
            {
                return false;
            }
            if arm == 0 {
                state.moved.get(&site.wrapper) == Some(&site.move_spans[0])
                    && !state.moved.contains_key(&site.previous)
                    && proved(&site.next, state)
            } else {
                state.moved.get(&site.previous) == Some(&site.move_spans[1])
                    && !state
                        .loans
                        .iter()
                        .any(|loan| loan.owner == ActiveLoanOwner::Closure(site.next.formation))
            }
        });
        capture.invalid |= !result || std::mem::replace(&mut capture.armed[arm], true);
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn finish_previous_pick(
        &mut self,
        active: bool,
        checked: &Result<Flows, super::super::OwnershipCheckingError>,
    ) {
        if !active {
            return;
        }
        let Some(capture) = self.conditional_alias.previous_pick.current.take() else {
            return;
        };
        let call = capture.site.call;
        let first_proved = capture.site.first.is_none() || capture.first_armed == [true; 2];
        let result = (first_proved
            && !capture.invalid
            && capture.armed == [true; 2]
            && capture.diagnostics == self.diagnostics.len()
            && checked.as_ref().is_ok_and(|flows| {
                flows.next.is_some() && flows.breaks.is_none() && flows.continues.is_none()
            }))
        .then_some(capture.site);
        self.conditional_alias
            .previous_pick
            .complete
            .entry(call)
            .and_modify(|prior| {
                if prior.as_ref() != result.as_ref() {
                    *prior = None;
                }
            })
            .or_insert(result);
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn previous_pick_sites(
        &self,
    ) -> impl Iterator<Item = &Site> {
        self.conditional_alias
            .previous_pick
            .complete
            .values()
            .flatten()
    }

    fn previous_pick_site(&self, scope: StatementId, elements: &[StatementId]) -> Option<Site> {
        let &[first, chosen, terminal] = elements else {
            return None;
        };
        let ast = self.parsed.ast();
        let payload = |id| ast.expressions().get(id).ok().map(|node| node.payload());
        let decl = |statement| {
            let Statement::LocalVariable { declaration } =
                ast.statements().get(statement).ok()?.payload()
            else {
                return None;
            };
            let Item::Variable {
                kind: VariableKind::Val,
                name: name @ NameMarker::Present(_),
                initializer,
                ..
            } = ast.items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            Some((*self.marker_symbol(*name)?, *initializer))
        };
        let named = |expression| {
            let node = ast.expressions().get(expression).ok()?;
            matches!(node.payload(), Expression::Name).then(|| {
                self.reference_symbol(node.span())
                    .map(|symbol| (symbol, node.span()))
            })?
        };
        let call = |expression, root| {
            let Expression::Call {
                callee, arguments, ..
            } = payload(expression)?
            else {
                return None;
            };
            let id = self.unit_expression(expression);
            let d = self.typed.call(id)?;
            let (callee, used) = named(*callee)?;
            (callee == root
                && arguments.is_empty()
                && d.arguments().is_empty()
                && d.target() == UnitCallTarget::FunctionValue
                && d.receiver().is_none()
                && !d.aborts()
                && d.borrow_return().is_none()
                && self.typed.types().get(d.return_type())
                    == Some(&UnitTypeKind::Builtin(BuiltinType::Unit)))
            .then_some((id, used))
        };
        let tail = |statement| {
            let Statement::Expression { expression } =
                ast.statements().get(statement).ok()?.payload()
            else {
                return None;
            };
            Some(*expression)
        };
        let (previous, old) = decl(first)?;
        let (destination, split) = decl(chosen)?;
        let (_, invoke) = decl(terminal)?;
        let Expression::If {
            condition: condition_for_pick,
            then_branch,
            else_branch: Some(other),
            ..
        } = payload(split)?
        else {
            return None;
        };
        if self.symbol_kind(named(*condition_for_pick)?.0) != Some(SymbolKind::ValueParameter) {
            return None;
        }
        let Statement::ControlBody { elements } =
            ast.statements().get(*then_branch).ok()?.payload()
        else {
            return None;
        };
        let [wrapper, taken] = elements.as_slice() else {
            return None;
        };
        let (wrapper, formed) = decl(*wrapper)?;
        let Expression::Lambda { body, .. } = payload(formed)? else {
            return None;
        };
        let Statement::LambdaBody { elements } = ast.statements().get(*body).ok()?.payload() else {
            return None;
        };
        let [nested] = elements.as_slice() else {
            return None;
        };
        let (_, borrowed_call) = decl(*nested)?;
        let (_, nested_use) = call(borrowed_call, previous)?;
        let (invoke, terminal_use) = call(invoke, destination)?;
        let arms = [tail(*taken)?, tail(*other)?];
        let (left, left_use) = named(arms[0])?;
        let (right, right_use) = named(arms[1])?;
        if (left, right) != (wrapper, previous) {
            return None;
        }
        let first_choice = (|| {
            let Expression::If {
                condition,
                then_branch,
                else_branch: Some(other),
                ..
            } = payload(old)?
            else {
                return None;
            };
            let flag = named(*condition)?.0;
            if flag == named(*condition_for_pick)?.0
                || self.symbol_kind(flag) != Some(SymbolKind::ValueParameter)
            {
                return None;
            }
            let tails = [tail(*then_branch)?, tail(*other)?];
            let form = |mut expression| {
                while let Expression::Group {
                    expression: grouped,
                } = payload(expression)?
                {
                    expression = *grouped;
                }
                self.conditional_capture_identity(expression)
            };
            let arms = [form(tails[0])?, form(tails[1])?];
            if arms[0].source == arms[1].source || arms[0].formation == arms[1].formation {
                return None;
            }
            Some(First {
                split: self.unit_expression(old),
                arms,
                tails: tails.map(|tail| self.unit_expression(tail)),
            })
        })();
        let prior = first_choice
            .as_ref()
            .map(|first| first.arms[0].clone())
            .or_else(|| self.conditional_capture_identity(old))?;

        let next = self.conditional_capture_identity(formed)?;
        if next.source != previous
            || next.origin != nested_use
            || prior.source == previous
            || !self.is_move_only_variable(wrapper)
            || !self.is_move_only_variable(destination)
            || self.statement_live_after[terminal.index()].contains(&destination)
        {
            return None;
        }
        let scope_span = ast.statements().get(scope).ok()?.span();
        let uses = |symbol, expected: &[Span]| {
            self.references_by_span
                .range((scope_span.start(), 0)..(scope_span.end(), 0))
                .filter_map(|(key, referenced)| (*referenced == symbol).then_some(*key))
                .eq(expected.iter().copied().map(super::super::span_key))
        };
        if !uses(previous, &[nested_use, right_use])
            || !uses(wrapper, &[left_use])
            || !uses(destination, &[terminal_use])
        {
            return None;
        }
        Some(Site {
            scope,
            initial: first,
            joined: chosen,
            terminal,
            previous,
            wrapper,
            destination,
            prior,
            next,
            split: self.unit_expression(split),
            call: invoke,
            tails: arms.map(|arm| self.unit_expression(arm)),
            move_spans: [left_use, right_use],
            first: first_choice,
        })
    }
}
