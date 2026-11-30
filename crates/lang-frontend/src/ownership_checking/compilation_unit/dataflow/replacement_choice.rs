//! A closed conditional RHS: protect the old environment, acquire each new one, then commit.
use super::{
    conditional_alias::{Identity, Retirement},
    *,
};
use crate::{
    ast::StatementId,
    parser::{AssignmentOperator, Expression, Item, Statement, VariableKind},
    type_checking::{BuiltinType, IntrinsicTypeConstructor, UnitCallTarget, UnitTypeKind},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Arm {
    pub(in crate::ownership_checking::compilation_unit) old_call: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) replacement: Identity,
    pub(in crate::ownership_checking::compilation_unit) result: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) transfer: Span,
    pub(in crate::ownership_checking::compilation_unit) local: UnitSymbolId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Site {
    pub(in crate::ownership_checking::compilation_unit) scope: StatementId,
    pub(in crate::ownership_checking::compilation_unit) statements: [StatementId; 3],
    pub(in crate::ownership_checking::compilation_unit) root: UnitSymbolId,
    pub(in crate::ownership_checking::compilation_unit) old: Identity,
    pub(in crate::ownership_checking::compilation_unit) assignment: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) rhs: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) arms: [Arm; 2],
    pub(in crate::ownership_checking::compilation_unit) final_call: UnitExpressionId,
    // Shared across the two alternatives, not the identity of either environment.
    common_backing: Option<UnitSymbolId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Witness {
    pub(in crate::ownership_checking::compilation_unit) site: Site,
    pub(super) old_loan: ActiveLoan,
    pub(super) result_loans: [ActiveLoan; 2],
}

impl Witness {
    pub(super) fn is_passive_backing(&self) -> bool {
        self.common_backing().is_some()
    }

    pub(in crate::ownership_checking::compilation_unit) fn common_backing(
        &self,
    ) -> Option<UnitSymbolId> {
        self.site.common_backing
    }
}

#[derive(Default)]
pub(super) struct Observations {
    pub(super) function_body: Option<StatementId>,
    current: Option<Box<Pending>>,
    pub(super) complete: BTreeMap<UnitExpressionId, Option<Witness>>,
}

struct Pending {
    site: Site,
    diagnostics: usize,
    seen: usize,
    old: Option<ActiveLoan>,
    arms: [Option<ActiveLoan>; 2],
    old_entered: [bool; 2],
    formed_before_call: [Option<ActiveLoan>; 2],
    old_called: [bool; 2],
    acquired: bool,
    committed: bool,
    retired: bool,
    invalid: bool,
}

fn normal(flows: &Flows) -> Option<&State> {
    flows
        .next
        .as_ref()
        .filter(|_| flows.breaks.is_none() && flows.continues.is_none())
}
fn set_contains(
    actual: Option<&BTreeSet<UnitExpressionId>>,
    expected: &[UnitExpressionId],
) -> bool {
    actual.is_some_and(|set| {
        set.len() == expected.len() && expected.iter().all(|item| set.contains(item))
    })
}
fn capture<'a>(state: &'a State, id: &Identity) -> Option<&'a ActiveLoan> {
    let mut found = state
        .loans
        .iter()
        .filter(|loan| loan.owner == ActiveLoanOwner::Closure(id.formation));
    let first = found.next()?;
    (found.next().is_none() && !first.reserved && first.kind==LoanKind::Shared && first.origin==id.origin
       && matches!(&first.target,ActiveLoanTarget::Place(place) if place.is_root() && place.root()==id.source)).then_some(first)
}
impl Pending {
    fn replacements(&self) -> [UnitExpressionId; 2] {
        self.site
            .arms
            .each_ref()
            .map(|arm| arm.replacement.formation)
    }
    fn new_live(&self, state: &State) -> bool {
        self.site
            .arms
            .iter()
            .zip(&self.arms)
            .all(|(a, b)| b.is_some() && capture(state, &a.replacement) == b.as_ref())
    }
    fn old_live(&self, state: &State) -> bool {
        self.old.is_some() && capture(state, &self.site.old) == self.old.as_ref()
    }
}
impl Observations {
    pub(super) fn observe_statement(&mut self, statement: StatementId, flows: &Flows) {
        let Some(p) = self.current.as_mut() else {
            return;
        };
        let Some(index) = p.site.statements.iter().position(|id| *id == statement) else {
            return;
        };
        let ok = normal(flows).is_some_and(|s| match index {
            0 => {
                p.old = capture(s, &p.site.old).cloned();
                p.old.is_some()
                    && set_contains(s.closures.get(&p.site.root), &[p.site.old.formation])
            }
            1 => {
                p.acquired
                    && p.committed
                    && p.new_live(s)
                    && set_contains(s.closures.get(&p.site.root), &p.replacements())
            }
            _ => p.retired && !s.closures.contains_key(&p.site.root),
        });
        p.invalid |= !ok || p.seen != index;
        p.seen += 1;
    }
    pub(super) fn observe_arm(&mut self, rhs: UnitExpressionId, index: usize, flows: &Flows) {
        let Some(p) = self.current.as_mut().filter(|p| p.site.rhs == rhs) else {
            return;
        };
        let Some(s) = normal(flows) else {
            p.invalid = true;
            return;
        };
        let arm = &p.site.arms[index];
        let other = &p.site.arms[1 - index];
        let found = capture(s, &arm.replacement).cloned();
        if p.seen != 1
            || !p.old_called[index]
            || !p.old_live(s)
            || !s.replacements.contains(&p.site.root)
            || !set_contains(s.closures.get(&p.site.root), &[p.site.old.formation])
            || !set_contains(
                s.closure_results.get(&arm.result),
                &[arm.replacement.formation],
            )
            || s.moved.get(&arm.local) != Some(&arm.transfer)
            || capture(s, &other.replacement).is_some()
            || found.is_none()
            || (p.site.common_backing.is_some()
                && found.as_ref() != p.formed_before_call[index].as_ref())
            || p.arms[index].is_some()
        {
            p.invalid = true;
            return;
        }
        p.arms[index] = found;
    }
    pub(super) fn before_commit(
        &mut self,
        a: UnitExpressionId,
        root: UnitSymbolId,
        forming: &BTreeSet<UnitExpressionId>,
        s: &State,
    ) {
        let Some(p) = self.current.as_mut().filter(|p| p.site.assignment == a) else {
            return;
        };
        let candidates = p.replacements();
        let ok = p.seen == 1
            && !p.acquired
            && p.old_called == [true; 2]
            && root == p.site.root
            && p.old_live(s)
            && p.new_live(s)
            && set_contains(s.closures.get(&root), &[p.site.old.formation])
            && set_contains(s.closure_results.get(&p.site.rhs), &candidates)
            && set_contains(Some(forming), &candidates);
        p.invalid |= !ok;
        p.acquired = ok;
    }
    pub(super) fn after_commit(&mut self, a: UnitExpressionId, root: UnitSymbolId, s: &State) {
        let Some(p) = self.current.as_mut().filter(|p| p.site.assignment == a) else {
            return;
        };
        p.committed = p.acquired
            && !p.committed
            && root == p.site.root
            && p.new_live(s)
            && p.old.as_ref().is_some_and(|old| !s.loans.contains(old))
            && !s.closure_captures.contains_key(&p.site.old.formation)
            && set_contains(s.closures.get(&root), &p.replacements());
    }
    pub(super) fn before_call(
        &mut self,
        call: UnitExpressionId,
        flows: &Flows,
    ) -> Option<Retirement<2>> {
        let p = self.current.as_mut()?;
        let s = normal(flows)?;
        if let Some(index) = p.site.arms.iter().position(|arm| arm.old_call == call) {
            let before_call = if p.site.common_backing.is_some() {
                capture(s, &p.site.arms[index].replacement).cloned()
            } else {
                None
            };
            let ok = p.seen == 1
                && (p.site.common_backing.is_none() || before_call.is_some())
                && p.old_live(s)
                && s.replacements.contains(&p.site.root)
                && set_contains(s.pending_closure_calls.get(&call), &[p.site.old.formation]);
            p.invalid |= !ok || p.old_entered[index];
            p.old_entered[index] = ok;
            p.formed_before_call[index] = before_call;
            return None;
        }
        let [Some(left), Some(right)] = &p.arms else {
            return None;
        };
        (!p.invalid
            && p.site.final_call == call
            && p.seen == 2
            && p.committed
            && p.new_live(s)
            && !s.closures.contains_key(&p.site.root)
            && set_contains(s.pending_closure_calls.get(&call), &p.replacements()))
        .then(|| Retirement {
            loans: [left.clone(), right.clone()],
            removed: [false; 2],
            invalid: false,
        })
    }
    pub(super) fn after_call(
        &mut self,
        call: UnitExpressionId,
        watch: Option<Retirement<2>>,
        flows: &Flows,
    ) {
        let Some(p) = self.current.as_mut() else {
            return;
        };
        if let Some(index) = p.site.arms.iter().position(|arm| arm.old_call == call) {
            // Normal resolution removed its pending entry, but its replacement context
            // still protects the very same old closure across the remaining RHS.
            let ok = normal(flows).is_some_and(|s| {
                !s.pending_closure_calls.contains_key(&call)
                    && s.replacements.contains(&p.site.root)
                    && p.old_live(s)
                    && set_contains(s.closures.get(&p.site.root), &[p.site.old.formation])
            });
            p.invalid |= !ok || !p.old_entered[index] || p.old_called[index] || p.seen != 1;
            p.old_called[index] = ok;
        } else if p.site.final_call == call {
            p.retired = watch.is_some_and(|watch| {
                !watch.invalid
                    && watch.removed == [true; 2]
                    && normal(flows).is_some_and(|s| {
                        !s.pending_closure_calls.contains_key(&call)
                            && watch.loans.iter().all(|loan| !s.loans.contains(loan))
                    })
            });
        }
    }
}

use std::collections::BTreeSet;

impl Checker<'_> {
    pub(super) fn enter_replacement_choice(
        &mut self,
        scope: StatementId,
        elements: &[StatementId],
    ) -> bool {
        if self.replacement_choice.current.is_some() {
            return false;
        }
        let Some(site) = self.replacement_choice_site(scope, elements) else {
            return false;
        };
        self.replacement_choice.current = Some(Box::new(Pending {
            site,
            diagnostics: self.diagnostics.len(),
            seen: 0,
            old: None,
            arms: [None, None],
            old_entered: [false; 2],
            formed_before_call: [None, None],
            old_called: [false; 2],
            acquired: false,
            committed: false,
            retired: false,
            invalid: false,
        }));
        true
    }
    pub(super) fn finish_replacement_choice(
        &mut self,
        active: bool,
        checked: &Result<Flows, OwnershipCheckingError>,
    ) {
        if !active {
            return;
        }
        let Some(p) = self.replacement_choice.current.take() else {
            return;
        };
        let call = p.site.final_call;
        let valid = !p.invalid
            && p.seen == 3
            && p.acquired
            && p.committed
            && p.retired
            && p.diagnostics == self.diagnostics.len()
            && checked.as_ref().ok().and_then(normal).is_some();
        let proof = match (valid, p.old, p.arms) {
            (true, Some(old), [Some(left), Some(right)]) => Some(Witness {
                site: p.site,
                old_loan: old,
                result_loans: [left, right],
            }),
            _ => None,
        };
        #[cfg(test)]
        if let Some(witness) = proof
            .as_ref()
            .filter(|witness| witness.is_passive_backing())
        {
            super::tests::selected_capture_probe::passive_backing_witness(witness);
        }
        self.replacement_choice
            .complete
            .entry(call)
            .and_modify(|prior| {
                if prior.as_ref() != proof.as_ref() {
                    *prior = None;
                }
            })
            .or_insert(proof);
    }

    fn replacement_choice_site(
        &self,
        scope: StatementId,
        statements: &[StatementId],
    ) -> Option<Site> {
        let [first, update, end] = *statements else {
            return None;
        };
        let ast = self.parsed.ast();
        let expr = |id| ast.expressions().get(id).ok();
        let stmt = |id| ast.statements().get(id).ok();
        let ungroup = |mut id| {
            while let Expression::Group { expression } = expr(id)?.payload() {
                id = *expression;
            }
            Some(id)
        };
        let decl = |id, kind| {
            let Statement::LocalVariable { declaration } = stmt(id)?.payload() else {
                return None;
            };
            let Item::Variable {
                kind: found,
                name,
                initializer,
                ..
            } = ast.items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            (*found == kind).then_some((*self.marker_symbol(*name)?, ungroup(*initializer)?))
        };
        let reference = |id| {
            let node = expr(id)?;
            if !matches!(node.payload(), Expression::Name) {
                return None;
            }
            Some((self.reference_symbol(node.span())?, node.span()))
        };
        let call_of = |id, root| {
            let Expression::Call {
                callee, arguments, ..
            } = expr(id)?.payload()
            else {
                return None;
            };
            let call = self.unit_expression(id);
            let desc = self.typed.call(call)?;
            (reference(ungroup(*callee)?)?.0 == root
                && arguments.is_empty()
                && desc.arguments().is_empty()
                && desc.target() == UnitCallTarget::FunctionValue
                && desc.receiver().is_none()
                && desc.borrow_return().is_none()
                && !desc.aborts()
                && matches!(
                    self.typed.types().get(desc.return_type()),
                    Some(UnitTypeKind::Builtin(BuiltinType::Unit))
                ))
            .then_some(call)
        };

        let (root, old) = decl(first, VariableKind::Var)?;
        let old = self.conditional_capture_identity(old)?;
        let (_, terminal) = decl(end, VariableKind::Val)?;
        let final_call = call_of(terminal, root)?;
        let Statement::Expression {
            expression: assignment,
        } = stmt(update)?.payload()
        else {
            return None;
        };
        let ass = *assignment;
        let Expression::Assignment {
            target,
            operator,
            value,
            ..
        } = expr(ass)?.payload()
        else {
            return None;
        };
        if *operator != AssignmentOperator::Assign
            || reference(*target)?.0 != root
            || self.statement_live_after[end.index()].contains(&root)
            || !self.is_move_only_variable(root)
        {
            return None;
        }
        let rhs = ungroup(*value)?;
        let Expression::If {
            condition,
            then_branch,
            else_branch: Some(other),
            ..
        } = expr(rhs)?.payload()
        else {
            return None;
        };
        if self.symbol_kind(reference(*condition)?.0) != Some(SymbolKind::ValueParameter) {
            return None;
        }
        let arm = |body, fresh_first| {
            let (Statement::ControlBody { elements } | Statement::Block { elements }) =
                stmt(body)?.payload()
            else {
                return None;
            };
            let [first, second, tail] = elements.as_slice() else {
                return None;
            };
            let (observe, formation) = if fresh_first {
                (second, first)
            } else {
                (first, second)
            };
            let (_, callee) = decl(*observe, VariableKind::Val)?;
            let old_call = call_of(callee, root)?;
            let (local, replacement) = decl(*formation, VariableKind::Val)?;
            let Statement::Expression { expression: result } = stmt(*tail)?.payload() else {
                return None;
            };
            let result = ungroup(*result)?;
            let (name, transfer) = reference(result)?;
            if name != local || local == root || !self.is_move_only_variable(local) {
                return None;
            }
            Some(Arm {
                old_call,
                replacement: self.conditional_capture_identity(replacement)?,
                result: self.unit_expression(result),
                transfer,
                local,
            })
        };
        if old.source == root {
            return None;
        }
        let legacy = || {
            let arms = [arm(*then_branch, false)?, arm(*other, false)?];
            (arms[0].replacement.source != arms[1].replacement.source
                && arms.iter().all(|arm| {
                    arm.replacement.source != root && arm.replacement.source != old.source
                }))
            .then_some(arms)
        };
        let passive_backing = || {
            // The matching backend continuation owns a complete function body, not
            // a nested scope that can return to another use of the same parameter.
            if self.replacement_choice.function_body != Some(scope)
                || self.current_receiver.is_some()
                || self.expression_live_after[final_call.expression().index()].contains(&old.source)
            {
                return None;
            }
            let arms = [arm(*then_branch, true)?, arm(*other, true)?];
            (arms.iter().all(|arm| arm.replacement.source == old.source)
                && self.symbol_kind(old.source) == Some(SymbolKind::ValueParameter)
                && self
                    .bindings
                    .get(&old.source)
                    .is_some_and(|binding| binding.kind() == OwnershipBindingKind::Owned)
                && matches!(
                    self.typed
                        .symbol_type(old.source)
                        .and_then(|ty| self.typed.types().get(ty)),
                    Some(UnitTypeKind::Intrinsic {
                        constructor: IntrinsicTypeConstructor::List,
                        ..
                    })
                ))
            .then_some(arms)
        };
        let (arms, common_backing) = legacy()
            .map(|arms| (arms, None))
            .or_else(|| Some((passive_backing()?, Some(old.source))))?;
        Some(Site {
            scope,
            statements: [first, update, end],
            root,
            old,
            assignment: self.unit_expression(ass),
            rhs: self.unit_expression(rhs),
            arms,
            final_call,
            common_backing,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ownership_checking::compilation_unit::formed_tests::Fixture;
    const ORIGINAL: &str = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, own ys: List<Int>, own zs: List<Int>, flag: Boolean) { var f: () -> Unit = { read(xs) }\nf = if (flag) { val observed = f()\nval replacement: () -> Unit = { read(ys) }\nreplacement } else { val observed = f()\nval replacement: () -> Unit = { read(zs) }\nreplacement }\nval used = f() }";
    #[test]
    fn exact_replacement_choice_acquires_before_old_retirement_then_calls_new() {
        use crate::ownership_checking::{UnitClosureCaptureSource, UnitDropPoint, UnitDropTarget};
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("replacement-choice.ko", ORIGINAL, rooted);
            let shared = fixture.shared();
            assert!(
                shared.clone().validate().is_ok(),
                "{:?}",
                shared.diagnostics()
            );
            let raw = fixture.dataflow(&fixture.parts(&shared));
            assert!(raw.deferred.is_empty());
            let [receipt] = raw.replacement_choices.as_slice() else {
                panic!(
                    "exact RHS acquisitions and old/new call retirement, rooted={rooted}: {:?}",
                    raw.drops
                );
            };
            let proof = &receipt.witness;
            assert_eq!(fixture.sources.slice(proof.old_loan.origin), Ok("xs"));
            assert_eq!(proof.site.root, fixture.local(0, "f"));
            for (index, name) in ["ys", "zs"].into_iter().enumerate() {
                let arm = &proof.site.arms[index];
                assert_eq!(
                    fixture.sources.slice(proof.result_loans[index].origin),
                    Ok(name)
                );
                assert_eq!(
                    proof.result_loans[index].owner,
                    ActiveLoanOwner::Closure(arm.replacement.formation)
                );
                // The witness does not relocate a flat BranchExit.
                assert!(raw.drops.iter().any(|row| row.point()
                    == UnitDropPoint::BranchExit {
                        control: proof.site.rhs,
                        branch: index
                    }
                    && row.target() == UnitDropTarget::Named(arm.replacement.source)));
            }
            let rows = |point| {
                raw.drops
                    .iter()
                    .filter(|row| row.point() == point)
                    .map(|row| row.target())
                    .collect::<Vec<_>>()
            };
            assert_eq!(
                rows(UnitDropPoint::AfterExpression(proof.site.rhs)),
                [
                    UnitDropTarget::Named(proof.site.root),
                    UnitDropTarget::Named(proof.site.old.source)
                ]
            );
            assert_eq!(
                rows(UnitDropPoint::CallReturn(proof.site.final_call)),
                [UnitDropTarget::Named(proof.site.root)]
            );
            for row in receipt
                .old
                .iter()
                .chain(receipt.exits.iter().flatten())
                .chain(std::iter::once(&receipt.final_environment))
            {
                assert_eq!(raw.drops.iter().filter(|other| *other == row).count(), 1);
            }
            for (index, actions) in receipt.scoped.iter().enumerate() {
                use crate::ownership_checking::UnitIterationCleanupAction as Action;
                let [
                    Action::EndCaptureLoan { closure, source },
                    Action::Drop(environment),
                    Action::Drop(backing),
                ] = actions
                else {
                    panic!("end precisely selected environment, then its original source");
                };
                let arm = &proof.site.arms[index];
                assert_eq!(*closure, arm.replacement.formation);
                assert_eq!(
                    *source,
                    UnitClosureCaptureSource::Symbol(arm.replacement.source)
                );
                assert_eq!(*environment, receipt.final_environment);
                assert_eq!(
                    backing.point(),
                    UnitDropPoint::CallReturn(proof.site.final_call)
                );
                assert_eq!(
                    backing.target(),
                    UnitDropTarget::Named(arm.replacement.source)
                );
                assert!(!raw.drops.contains(backing));
                assert!(
                    receipt.exits[index]
                        .iter()
                        .any(|row| row.target() == backing.target()
                            && row.value_origin() == backing.value_origin())
                );
            }
            for invalid in [
                ORIGINAL.replace("read(zs)", "read(ys)"),
                ORIGINAL.replace("if (flag)", "if (true)"),
                ORIGINAL.replacen("val observed = f()", "val observed = read(xs)", 1),
                ORIGINAL.replace("val used = f()", "val used = f()\nval again = f()"),
            ] {
                let fixture =
                    Fixture::standard_source("replacement-choice-negative.ko", &invalid, rooted);
                let shared = fixture.shared();
                assert!(
                    fixture
                        .dataflow(&fixture.parts(&shared))
                        .replacement_choices
                        .is_empty(),
                    "{invalid}"
                );
            }
        }
    }
}
