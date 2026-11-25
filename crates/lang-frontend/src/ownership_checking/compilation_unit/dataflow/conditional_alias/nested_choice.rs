//! Observe a single-use named closure selected by exactly two nested binary controls.
use super::*;
use crate::ownership_checking::OwnershipCheckingError;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Site {
    pub(in crate::ownership_checking::compilation_unit) scope: StatementId,
    pub(in crate::ownership_checking::compilation_unit) outer: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) inner: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) statements: [StatementId; 2],
    pub(in crate::ownership_checking::compilation_unit) binding: UnitSymbolId,
    pub(in crate::ownership_checking::compilation_unit) call: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) leaves: [Identity; 3],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct NestedWitness {
    pub(in crate::ownership_checking::compilation_unit) site: Site,
    loans: [ActiveLoan; 3],
}

#[derive(Default)]
pub(super) struct Observations {
    current: Option<Box<Scope>>,
    complete: BTreeMap<UnitExpressionId, Option<NestedWitness>>,
}

struct Scope {
    site: Site,
    incoming: [Option<ActiveLoan>; 3],
    outer_true: bool,
    seen: usize,
    invalid: bool,
    retired: bool,
    diagnostics: usize,
}

impl Observations {
    pub(super) fn active(&self) -> bool {
        self.current.is_some()
    }

    pub(super) fn arm(&mut self, control: UnitExpressionId, branch: usize, flows: &Flows) {
        let Some(scope) = self.current.as_mut() else {
            return;
        };
        let leaf = match (control, branch) {
            (id, 0 | 1) if id == scope.site.inner => Some(branch),
            (id, 0) if id == scope.site.outer => None,
            (id, 1) if id == scope.site.outer => Some(2),
            _ => return,
        };
        let Some(state) = flows
            .next
            .as_ref()
            .filter(|_| flows.breaks.is_none() && flows.continues.is_none())
        else {
            scope.invalid = true;
            return;
        };
        let mut actual = scope.site.leaves.each_ref().map(|expected| {
            let mut rows = state.loans.iter().filter(|loan| loan.owner == ActiveLoanOwner::Closure(expected.formation));
            let Some(loan) = rows.next() else { return Ok(None); };
            if rows.next().is_some() || loan.kind != LoanKind::Shared || loan.reserved
                || loan.origin != expected.origin
                || !matches!(&loan.target, ActiveLoanTarget::Place(place) if place.root() == expected.source && place.is_root())
            {
                return Err(());
            }
            Ok(Some(loan.clone()))
        });
        if let Some(index) = leaf {
            let Ok(Some(loan)) = std::mem::replace(&mut actual[index], Ok(None)) else {
                scope.invalid = true;
                return;
            };
            scope.invalid |= actual != [Ok(None), Ok(None), Ok(None)]
                || scope.incoming[index].replace(loan).is_some()
                || (index == 2) != scope.outer_true;
        } else {
            scope.invalid |= scope.outer_true
                || scope.incoming[0].is_none()
                || scope.incoming[1].is_none()
                || scope.incoming[2].is_some()
                || actual != scope.incoming.clone().map(Ok);
            scope.outer_true = true;
        }
    }

    pub(super) fn statement(&mut self, statement: StatementId, flows: &Flows) {
        let Some(scope) = self.current.as_mut() else {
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
        let usable = flows.next.as_ref().is_some_and(|state| {
            if index == 0 {
                scope.live(state).is_some()
                    && !state.moved.contains_key(&scope.site.binding)
                    && state.closures.get(&scope.site.binding).is_some_and(|held| {
                        held.len() == 3
                            && scope
                                .site
                                .leaves
                                .iter()
                                .all(|leaf| held.contains(&leaf.formation))
                    })
            } else {
                scope.retired && !state.closures.contains_key(&scope.site.binding)
            }
        });
        scope.invalid |=
            scope.seen != index || !usable || flows.breaks.is_some() || flows.continues.is_some();
        scope.seen += 1;
    }
}

impl Scope {
    fn live(&self, state: &State) -> Option<[ActiveLoan; 3]> {
        let [Some(a), Some(b), Some(c)] = &self.incoming else {
            return None;
        };
        [a, b, c]
            .into_iter()
            .all(|expected| state.loans.iter().filter(|loan| *loan == expected).count() == 1)
            .then(|| [a.clone(), b.clone(), c.clone()])
    }
}

impl Checker<'_> {
    pub(in crate::ownership_checking::compilation_unit) fn start_nested_choice_retirement(
        &self,
        call: UnitExpressionId,
        flows: &Flows,
    ) -> Option<Retirement<3>> {
        let scope = self.conditional_alias.nested.current.as_ref()?;
        if scope.invalid || scope.retired || scope.site.call != call || scope.seen != 1 {
            return None;
        }
        let state = flows.next.as_ref()?;
        let held = state.pending_closure_calls.get(&call)?;
        if held.len() != 3
            || !scope
                .site
                .leaves
                .iter()
                .all(|leaf| held.contains(&leaf.formation))
            || state.closures.contains_key(&scope.site.binding)
        {
            return None;
        }
        Some(Retirement {
            loans: scope.live(state)?,
            removed: [false; 3],
            invalid: false,
        })
    }

    pub(in crate::ownership_checking::compilation_unit) fn finish_nested_choice_retirement(
        &mut self,
        call: UnitExpressionId,
        watch: Option<Retirement<3>>,
        flows: &Flows,
    ) {
        if let Some(scope) = self
            .conditional_alias
            .nested
            .current
            .as_mut()
            .filter(|scope| scope.site.call == call)
        {
            scope.retired = watch.is_some_and(|watch| {
                !watch.invalid
                    && watch.removed == [true; 3]
                    && flows.next.as_ref().is_some_and(|state| {
                        !state.pending_closure_calls.contains_key(&call)
                            && watch.loans.iter().all(|loan| !state.loans.contains(loan))
                    })
            });
        }
    }

    pub(super) fn enter_nested_callable_choice(
        &mut self,
        scope: StatementId,
        elements: &[StatementId],
    ) -> bool {
        let Some(site) = self.nested_choice_site(scope, elements) else {
            return false;
        };
        self.conditional_alias.nested.current = Some(Box::new(Scope {
            site,
            incoming: [None, None, None],
            outer_true: false,
            seen: 0,
            invalid: false,
            retired: false,
            diagnostics: self.diagnostics.len(),
        }));
        true
    }

    pub(super) fn finish_nested_callable_choice(
        &mut self,
        checked: &Result<Flows, OwnershipCheckingError>,
    ) {
        let Some(scope) = self.conditional_alias.nested.current.take() else {
            return;
        };
        let call = scope.site.call;
        let witness = (|| {
            let flows = checked.as_ref().ok()?;
            let [Some(a), Some(b), Some(c)] = scope.incoming else {
                return None;
            };
            (!scope.invalid
                && scope.outer_true
                && scope.retired
                && scope.seen == 2
                && scope.diagnostics == self.diagnostics.len()
                && flows.next.is_some()
                && flows.breaks.is_none()
                && flows.continues.is_none())
            .then_some(NestedWitness {
                site: scope.site,
                loans: [a, b, c],
            })
        })();
        self.conditional_alias
            .nested
            .complete
            .entry(call)
            .and_modify(|prior| {
                if prior.as_ref() != witness.as_ref() {
                    *prior = None;
                }
            })
            .or_insert(witness);
    }

    pub(in crate::ownership_checking::compilation_unit) fn nested_choices(
        &self,
    ) -> impl Iterator<Item = &NestedWitness> {
        self.conditional_alias.nested.complete.values().flatten()
    }

    fn nested_choice_site(&self, scope: StatementId, elements: &[StatementId]) -> Option<Site> {
        let [first, invoke] = *elements else {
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
        let declaration = |id| {
            let Statement::LocalVariable { declaration } = ast.statements().get(id).ok()?.payload()
            else {
                return None;
            };
            let Item::Variable {
                kind: VariableKind::Val,
                name,
                initializer,
                ..
            } = ast.items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            Some((*self.marker_symbol(*name)?, ungroup(*initializer)?))
        };
        let name = |id| {
            let node = ast.expressions().get(id).ok()?;
            matches!(node.payload(), Expression::Name)
                .then(|| self.reference_symbol(node.span()))
                .flatten()
        };
        let tail = |id| {
            let stmt = ast.statements().get(id).ok()?;
            let stmt = match stmt.payload() {
                Statement::ControlBody { elements } => {
                    let [only] = elements.as_slice() else {
                        return None;
                    };
                    ast.statements().get(*only).ok()?
                }
                _ => stmt,
            };
            let Statement::Expression { expression } = stmt.payload() else {
                return None;
            };
            ungroup(*expression)
        };
        let branch = |id| {
            let Expression::If {
                condition,
                then_branch,
                else_branch: Some(other),
                ..
            } = payload(id)?
            else {
                return None;
            };
            let selector = name(*condition)?;
            (self.symbol_kind(selector) == Some(SymbolKind::ValueParameter))
                .then(|| Some((selector, tail(*then_branch)?, tail(*other)?)))
                .flatten()
        };
        let (binding, outer) = declaration(first)?;
        let (_, call_expr) = declaration(invoke)?;
        let (outer_selector, inner, otherwise) = branch(outer)?;
        let (inner_selector, left, right) = branch(inner)?;
        if outer_selector == inner_selector
            || !self.is_move_only_variable(binding)
            || self.statement_live_after[invoke.index()].contains(&binding)
        {
            return None;
        }
        let Expression::Call {
            callee, arguments, ..
        } = payload(call_expr)?
        else {
            return None;
        };
        let call = self.unit_expression(call_expr);
        let typed = self.typed.call(call)?;
        if !arguments.is_empty()
            || !typed.arguments().is_empty()
            || name(ungroup(*callee)?)? != binding
            || typed.target() != UnitCallTarget::FunctionValue
            || typed.aborts()
            || typed.receiver().is_some()
            || typed.borrow_return().is_some()
            || !matches!(
                self.typed.types().get(typed.return_type()),
                Some(UnitTypeKind::Builtin(BuiltinType::Unit))
            )
        {
            return None;
        }
        let leaf = |id| self.conditional_capture_identity(id);
        let leaves = [leaf(left)?, leaf(right)?, leaf(otherwise)?];
        if leaves
            .iter()
            .map(|leaf| leaf.source)
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            != 3
            || leaves
                .iter()
                .map(|leaf| leaf.formation)
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                != 3
        {
            return None;
        }
        Some(Site {
            scope,
            outer: self.unit_expression(outer),
            inner: self.unit_expression(inner),
            statements: [first, invoke],
            binding,
            call,
            leaves,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ownership_checking::compilation_unit::formed_tests::Fixture;

    const ORIGINAL: &str = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, own ys: List<Int>, own zs: List<Int>, outer: Boolean, inner: Boolean) { val f: () -> Unit = if (outer) (if (inner) ({ read(xs) }) else ({ read(ys) })) else ({ read(zs) })\nval used = f() }";

    #[test]
    fn exact_nested_callable_choice_observes_three_actual_leaves() {
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("nested-callable-choice.ko", ORIGINAL, rooted);
            let shared = fixture.shared();
            assert!(shared.clone().validate().is_ok());
            let raw = fixture.dataflow(&fixture.parts(&shared));
            assert!(raw.deferred.is_empty(), "{:?}", raw.deferred);
            let [receipt] = raw.nested_callable_choices.as_slice() else {
                panic!(
                    "actual inner branches and outer false only: {:?}",
                    raw.drops
                );
            };
            let witness = &receipt.witness;
            use crate::ownership_checking::{
                UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
            };
            let point = UnitDropPoint::CallReturn(witness.site.call);
            assert_eq!(receipt.flat_binding.point(), point);
            assert_eq!(
                receipt.flat_binding.target(),
                UnitDropTarget::Named(witness.site.binding)
            );
            assert_eq!(
                raw.drops
                    .iter()
                    .filter(|row| **row == receipt.flat_binding)
                    .count(),
                1
            );
            for (index, selected) in witness.site.leaves.iter().enumerate() {
                let branch = if index < 2 {
                    UnitDropPoint::BranchExit {
                        control: witness.site.inner,
                        branch: index,
                    }
                } else {
                    UnitDropPoint::BranchExit {
                        control: witness.site.outer,
                        branch: 1,
                    }
                };
                let rows = &receipt.branch_exits[index];
                assert!(rows.iter().all(|row| {
                    row.point() == branch
                        && raw
                            .drops
                            .iter()
                            .filter(|candidate| *candidate == row)
                            .count()
                            == 1
                }));
                let [
                    Action::EndCaptureLoan { closure, source },
                    Action::Drop(environment),
                    Action::Drop(backing),
                ] = &receipt.leaves[index]
                else {
                    panic!("each leaf has one actual capture End and the ordered owner drops");
                };
                assert_eq!(*closure, selected.formation);
                assert_eq!(*source, UnitClosureCaptureSource::Symbol(selected.source));
                assert_eq!(*environment, receipt.flat_binding);
                assert_eq!(backing.target(), UnitDropTarget::Named(selected.source));
                assert_eq!(backing.point(), point);
                assert!(!raw.drops.contains(backing));
                for owner in &witness.site.leaves {
                    let target = UnitDropTarget::Named(owner.source);
                    let [row] = rows
                        .iter()
                        .filter(|row| row.target() == target)
                        .collect::<Vec<_>>()[..]
                    else {
                        panic!("exactly one original drop per owner and edge");
                    };
                    if target == backing.target() {
                        assert_eq!(row.value_origin(), backing.value_origin());
                    }
                }
            }
            assert!(!raw.drops.iter().any(|row| row.point()
                == UnitDropPoint::BranchExit {
                    control: witness.site.outer,
                    branch: 0
                }));
            let id = |text| UnitExpressionId::new(fixture.source(0), fixture.expression(0, text));
            assert_eq!(
                witness.site.outer,
                id(
                    "if (outer) (if (inner) ({ read(xs) }) else ({ read(ys) })) else ({ read(zs) })"
                )
            );
            assert_eq!(
                witness.site.inner,
                id("if (inner) ({ read(xs) }) else ({ read(ys) })")
            );
            assert_eq!(witness.site.call, id("f()"));
            for ((leaf, loan), (formation, source)) in
                witness.site.leaves.iter().zip(&witness.loans).zip([
                    ("{ read(xs) }", "xs"),
                    ("{ read(ys) }", "ys"),
                    ("{ read(zs) }", "zs"),
                ])
            {
                assert_eq!(leaf.formation, id(formation));
                assert_eq!(loan.owner, ActiveLoanOwner::Closure(leaf.formation));
                assert_eq!(fixture.sources.slice(loan.origin), Ok(source));
                assert!(
                    matches!(&loan.target, ActiveLoanTarget::Place(place) if place.is_root() && place.root() == leaf.source)
                );
            }
            for invalid in [
                ORIGINAL.replace("if (outer)", "if (false)"),
                ORIGINAL.replace("if (inner)", "if (outer)"),
                ORIGINAL.replace("read(zs)", "read(xs)"),
                ORIGINAL.replace("val used = f()", "val used = f()\nval again = f()"),
            ] {
                let fixture = Fixture::standard_source(
                    "nested-callable-choice-negative.ko",
                    &invalid,
                    rooted,
                );
                let shared = fixture.shared();
                let raw = fixture.dataflow(&fixture.parts(&shared));
                assert!(raw.nested_callable_choices.is_empty(), "{invalid}");
            }
        }
    }
}
