//! Candidate for a borrowed conditional callback retained across a later scalar operand.
use super::{ActiveLoan, ActiveLoanOwner, ActiveLoanTarget, Checker, Flows, State};
use crate::{
    ast::{ExpressionId, StatementId},
    name_resolution::{SymbolKind, UnitSymbolId},
    ownership_checking::{LoanKind, UnitClosureCaptureSource, UnitLoanFact, UnitLoanTarget},
    parser::{CallArgument, Expression, LiteralKind, Statement},
    type_checking::{BuiltinType, UnitCallTarget, UnitExpressionId, UnitTypeKind},
};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Witness {
    pub(in crate::ownership_checking::compilation_unit) call: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) split: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) first: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) scalar: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) exit: Option<UnitExpressionId>,
    pub(in crate::ownership_checking::compilation_unit) arms: [Arm; 2],
    pub(in crate::ownership_checking::compilation_unit) loan: UnitLoanFact,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Arm {
    pub(in crate::ownership_checking::compilation_unit) formation: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) source: UnitSymbolId,
    pub(super) capture: ActiveLoan,
}

pub(super) struct Scope {
    call: UnitExpressionId,
    split: UnitExpressionId,
    first: UnitExpressionId,
    scalar: UnitExpressionId,
    exit: Option<UnitExpressionId>,
    arms: [(UnitExpressionId, UnitSymbolId, crate::source::Span); 2],
    observed: [Option<Arm>; 2],
    loan: Option<UnitLoanFact>,
    duplicate: bool,
    early: bool,
}

#[derive(Default)]
pub(super) struct Observations {
    current: Option<Box<Scope>>,
    pub(super) complete: BTreeMap<UnitExpressionId, Option<Witness>>,
}

impl Scope {
    fn holds(&self, state: &State) -> bool {
        let Some(held) = state.pending_closure_calls.get(&self.call) else {
            return false;
        };
        let [Some(left), Some(right)] = &self.observed else {
            return false;
        };
        self.loan.is_some()
            && !self.duplicate
            && held.len() == 2
            && [left, right].into_iter().all(|arm| {
                held.contains(&arm.formation)
                    && !state.moved.contains_key(&arm.source)
                    && state
                        .loans
                        .iter()
                        .filter(|loan| **loan == arm.capture)
                        .count()
                        == 1
            })
    }
}

impl Checker<'_> {
    pub(super) fn begin_callback_prefix(
        &mut self,
        call: UnitExpressionId,
        args: &[CallArgument],
    ) -> Option<Box<Scope>> {
        let prior = self.callback_prefix.current.take();
        if prior.is_none() {
            self.callback_prefix.current = self.callback_prefix_site(call, args).map(Box::new);
        }
        prior
    }

    pub(super) fn observe_callback_arm(
        &mut self,
        split: UnitExpressionId,
        index: usize,
        flows: &Flows,
    ) {
        let Some(scope) = self
            .callback_prefix
            .current
            .as_mut()
            .filter(|scope| scope.split == split)
        else {
            return;
        };
        if flows.breaks.is_some() || flows.continues.is_some() {
            return;
        }
        let Some(state) = &flows.next else { return };
        let (formation, source, origin) = scope.arms[index];
        let other = scope.arms[1 - index].0;
        let mut loans = state
            .loans
            .iter()
            .filter(|loan| loan.owner == ActiveLoanOwner::Closure(formation));
        let Some(loan) = loans.next() else { return };
        if loans.next().is_some()
            || state
                .loans
                .iter()
                .any(|loan| loan.owner == ActiveLoanOwner::Closure(other))
            || state.moved.contains_key(&source)
            || loan.kind != LoanKind::Shared
            || loan.reserved
            || loan.origin != origin
            || !matches!(&loan.target, ActiveLoanTarget::Place(place) if place.root() == source && place.is_root())
        {
            return;
        }
        scope.duplicate |= scope.observed[index]
            .replace(Arm {
                formation,
                source,
                capture: loan.clone(),
            })
            .is_some();
    }

    pub(super) fn observe_callback_operand_loan(&mut self, loan: &UnitLoanFact) {
        let Some(scope) = self.callback_prefix.current.as_mut() else {
            return;
        };
        if loan.call() == scope.call && loan.argument() == scope.first {
            if loan.kind() != LoanKind::Shared
                || loan.target() != &UnitLoanTarget::Temporary(scope.first)
            {
                scope.duplicate = true;
            } else {
                scope.duplicate |= scope.loan.replace(loan.clone()).is_some();
            }
        }
    }

    pub(super) fn observe_callback_return(&mut self, exit: ExpressionId, state: &State) {
        let id = self.unit_expression(exit);
        if let Some(scope) = self
            .callback_prefix
            .current
            .as_mut()
            .filter(|scope| scope.exit == Some(id))
        {
            scope.duplicate |= scope.early;
            scope.early = scope.holds(state);
        }
    }

    // The normal observed prefix is still live before ordinary Call-owned loans
    // are cleared. This is not itself a drop or an end on the selected path.
    pub(super) fn finish_callback_prefix(
        &mut self,
        id: UnitExpressionId,
        prior: Option<Box<Scope>>,
        flows: &Flows,
        clean: bool,
    ) {
        let Some(scope) = std::mem::replace(&mut self.callback_prefix.current, prior)
            .filter(|scope| scope.call == id)
        else {
            return;
        };
        let witness = (|| {
            if !clean
                || scope.exit.is_some() != scope.early
                || flows.breaks.is_some()
                || flows.continues.is_some()
                || !self.completed_arguments.contains(&scope.first)
                || !self.completed_arguments.contains(&scope.scalar)
                || !scope.holds(flows.next.as_ref()?)
            {
                return None;
            }
            let [Some(left), Some(right)] = scope.observed else {
                return None;
            };
            Some(Witness {
                call: id,
                split: scope.split,
                first: scope.first,
                scalar: scope.scalar,
                exit: scope.exit,
                arms: [left, right],
                loan: scope.loan?,
            })
        })();
        self.callback_prefix
            .complete
            .entry(id)
            .and_modify(|prior| {
                if prior.as_ref() != witness.as_ref() {
                    *prior = None;
                }
            })
            .or_insert(witness);
    }

    fn callback_prefix_site(&self, call: UnitExpressionId, args: &[CallArgument]) -> Option<Scope> {
        let [first, scalar] = args else { return None };
        let typed = self.typed.call(call)?;
        let [callback, integer] = typed.arguments() else {
            return None;
        };
        let kind = |id| self.typed.types().get(id);
        if !matches!(
            typed.target(),
            UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
        ) || typed.aborts()
            || typed.receiver().is_some()
            || callback.argument_index() != 0
            || integer.argument_index() != 1
            || callback.mode() != crate::type_checking::ParameterMode::Borrow
            || !matches!(
                kind(typed.return_type()),
                Some(UnitTypeKind::Builtin(BuiltinType::Unit))
            )
            || !matches!(
                kind(integer.parameter_type()),
                Some(UnitTypeKind::Builtin(BuiltinType::Int))
            )
            || !matches!(kind(callback.parameter_type()), Some(UnitTypeKind::Function { parameters, return_type, .. })
                if parameters.is_empty() && matches!(kind(*return_type), Some(UnitTypeKind::Builtin(BuiltinType::Unit))))
        {
            return None;
        }

        let ast = self.parsed.ast();
        let ungroup = |mut id| {
            while let Expression::Group { expression } = ast.expressions().get(id).ok()?.payload() {
                id = *expression;
            }
            Some(id)
        };
        let split = ungroup(first.value)?;
        let branch_leaf = |id: StatementId| {
            let node = ast.statements().get(id).ok()?;
            let node = match node.payload() {
                Statement::ControlBody { elements } => {
                    let [only] = elements.as_slice() else {
                        return None;
                    };
                    ast.statements().get(*only).ok()?
                }
                _ => node,
            };
            let Statement::Expression { expression } = node.payload() else {
                return None;
            };
            ungroup(*expression)
        };
        let edges = |id| {
            let Expression::If {
                condition,
                then_branch,
                else_branch: Some(other),
                ..
            } = ast.expressions().get(id).ok()?.payload()
            else {
                return None;
            };
            let node = ast.expressions().get(*condition).ok()?;
            if !matches!(node.payload(), Expression::Name) {
                return None;
            }
            let symbol = self.reference_symbol(node.span())?;
            if self.symbol_kind(symbol) != Some(SymbolKind::ValueParameter) {
                return None;
            }
            Some((symbol, branch_leaf(*then_branch)?, branch_leaf(*other)?))
        };
        let (flag, left, right) = edges(split)?;
        let (early, yes, no) = edges(ungroup(scalar.value)?)?;
        if early == flag {
            return None;
        }
        let payload = |id| ast.expressions().get(id).ok().map(|node| node.payload());
        let exit = match payload(yes)? {
            Expression::Return { value: None, .. } => Some(self.unit_expression(yes)),
            Expression::Literal(LiteralKind::Integer(_)) => None,
            _ => return None,
        };
        if !matches!(payload(no)?, Expression::Literal(LiteralKind::Integer(_))) {
            return None;
        }
        let arm = |lambda| {
            if !matches!(payload(lambda)?, Expression::Lambda { .. }) {
                return None;
            }
            let mut captures = self.captures_of(lambda);
            let capture = captures.next()?;
            let UnitClosureCaptureSource::Symbol(source) = capture.source() else {
                return None;
            };
            if captures.next().is_some() || capture.borrow_kind() != Some(LoanKind::Shared) {
                return None;
            }
            Some((
                self.unit_expression(lambda),
                source,
                capture.reference_span(),
            ))
        };
        let arms = [arm(left)?, arm(right)?];
        if arms[0].0 == arms[1].0 || arms[0].1 == arms[1].1 {
            return None;
        }
        Some(Scope {
            call,
            split: self.unit_expression(split),
            first: self.unit_expression(first.value),
            scalar: self.unit_expression(scalar.value),
            exit,
            arms,
            observed: [None, None],
            loan: None,
            duplicate: false,
            early: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ownership_checking::compilation_unit::formed_tests::Fixture;

    const WITH_RETURN: &str = "fun read(xs: List<Int>) {}\nfun invoke(f: () -> Unit, n: Int) { val used = f() }\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean, early: Boolean) { val used = invoke(if (flag) ({ read(xs) }) else ({ read(ys) }), if (early) return else 0) }";

    #[test]
    fn original_conditional_callback_prefix_keeps_both_real_formations() {
        for rooted in [false, true] {
            for returns in [true, false] {
                let source = if returns {
                    WITH_RETURN.to_string()
                } else {
                    WITH_RETURN.replace("if (early) return else 0", "if (early) 1 else 0")
                };
                let fixture = Fixture::standard_source("conditional-callback.ko", &source, rooted);
                let shared = fixture.shared();
                assert!(shared.clone().validate().is_ok());
                let raw = fixture.dataflow(&fixture.parts(&shared));
                assert!(raw.deferred.is_empty(), "{:?}", raw.deferred);
                let [receipt] = raw.callback_prefixes.as_slice() else {
                    panic!("missing actual callback custody: rooted={rooted} returns={returns}");
                };
                let fact = &receipt.witness;
                let id = |text: &str| {
                    UnitExpressionId::new(fixture.source(0), fixture.expression(0, text))
                };
                let scalar = if returns {
                    "if (early) return else 0"
                } else {
                    "if (early) 1 else 0"
                };
                assert_eq!(fact.scalar, id(scalar));
                assert_eq!(fact.exit, returns.then(|| id("return")));
                assert_eq!(
                    fact.call,
                    id(&format!(
                        "invoke(if (flag) ({{ read(xs) }}) else ({{ read(ys) }}), {scalar})"
                    ))
                );
                assert_eq!(
                    fact.split,
                    id("if (flag) ({ read(xs) }) else ({ read(ys) })")
                );
                assert_eq!(fact.first, fact.split);
                assert_eq!(fact.loan.call(), fact.call);
                assert_eq!(fact.loan.argument(), fact.first);
                assert_eq!(fact.loan.kind(), LoanKind::Shared);
                assert_eq!(fact.loan.target(), &UnitLoanTarget::Temporary(fact.first));
                assert_eq!(
                    raw.loans.iter().filter(|loan| **loan == fact.loan).count(),
                    1
                );
                for (arm, (lambda, root)) in fact
                    .arms
                    .iter()
                    .zip([("{ read(xs) }", "xs"), ("{ read(ys) }", "ys")])
                {
                    assert_eq!(arm.formation, id(lambda));
                    assert_eq!(arm.capture.owner, ActiveLoanOwner::Closure(arm.formation));
                    assert_eq!(arm.capture.kind, LoanKind::Shared);
                    assert_eq!(fixture.sources.slice(arm.capture.origin), Ok(root));
                    assert!(
                        matches!(&arm.capture.target, ActiveLoanTarget::Place(place) if place.root() == arm.source && place.is_root())
                    );
                }
                use crate::ownership_checking::{
                    UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
                };
                for (index, rows) in receipt.branch_exits.iter().enumerate() {
                    for (row, arm) in rows.iter().zip(fact.arms.iter().rev()) {
                        assert_eq!(
                            row.point(),
                            UnitDropPoint::BranchExit {
                                control: fact.split,
                                branch: index
                            }
                        );
                        assert_eq!(row.target(), UnitDropTarget::Named(arm.source));
                        assert_eq!(raw.drops.iter().filter(|actual| *actual == row).count(), 1);
                    }
                }
                assert_eq!(receipt.early.is_some(), returns);
                for (terminal, point) in [
                    (Some(&receipt.normal), UnitDropPoint::CallReturn(fact.call)),
                    (
                        receipt.early.as_ref(),
                        fact.exit.map_or(
                            UnitDropPoint::CallReturn(fact.call),
                            UnitDropPoint::ControlTransfer,
                        ),
                    ),
                ] {
                    let Some(terminal) = terminal else { continue };
                    assert_eq!(terminal.flat_temporary.point(), point);
                    assert_eq!(
                        terminal.flat_temporary.target(),
                        UnitDropTarget::Temporary(fact.first)
                    );
                    assert_eq!(
                        raw.drops
                            .iter()
                            .filter(|row| row.point() == point)
                            .collect::<Vec<_>>(),
                        [&terminal.flat_temporary]
                    );
                    for (index, (actions, arm)) in terminal.arms.iter().zip(&fact.arms).enumerate()
                    {
                        let [
                            Action::EndCallLoan(view),
                            Action::EndCaptureLoan { closure, source },
                            Action::Drop(environment),
                            Action::Drop(backing),
                        ] = actions
                        else {
                            panic!("actual end before both scoped drops");
                        };
                        assert_eq!(view, &fact.loan);
                        assert_eq!(*closure, arm.formation);
                        assert_eq!(*source, UnitClosureCaptureSource::Symbol(arm.source));
                        assert_eq!(environment.point(), point);
                        assert_eq!(
                            environment.target(),
                            UnitDropTarget::Temporary(arm.formation)
                        );
                        assert_eq!(backing.point(), point);
                        assert_eq!(backing.target(), UnitDropTarget::Named(arm.source));
                        let stale = receipt.branch_exits[index]
                            .iter()
                            .find(|row| row.target() == backing.target())
                            .unwrap();
                        assert_eq!(backing.value_origin(), stale.value_origin());
                    }
                }
            }
            for source in [
                WITH_RETURN.replace("read(ys)", "read(xs)"),
                WITH_RETURN.replace("if (flag)", "if (true)"),
                WITH_RETURN.replace("if (early)", "if (flag)"),
            ] {
                let fixture = Fixture::standard_source("conditional-callback.ko", &source, rooted);
                let shared = fixture.shared();
                let raw = fixture.dataflow(&fixture.parts(&shared));
                assert!(raw.callback_prefixes.is_empty(), "{source}");
            }
        }
    }
}
