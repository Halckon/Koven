//! Selected named environment at the actual exits of one scalar call prefix.
//! These are liveness witnesses, not permission to emit Drop or a flat End.
use super::{ActiveLoan, ActiveLoanOwner, ActiveLoanTarget, Checker, Flows, State};
use crate::{
    ast::{ExpressionId, StatementId},
    name_resolution::{SymbolKind, UnitSymbolId},
    ownership_checking::{LoanKind, UnitClosureCaptureSource},
    parser::{CallArgument, Expression, LiteralKind, Statement},
    type_checking::{BuiltinType, UnitCallTarget, UnitExpressionId, UnitTypeKind},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in super::super) struct Arm {
    pub(in crate::ownership_checking::compilation_unit) binding: UnitSymbolId,
    pub(in crate::ownership_checking::compilation_unit) formation: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) source: UnitSymbolId,
    pub(super) loan: ActiveLoan,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in super::super) struct Witness {
    pub(in crate::ownership_checking::compilation_unit) call: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) split: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) argument: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) exit: Option<UnitExpressionId>,
    pub(in crate::ownership_checking::compilation_unit) arms: [Arm; 2],
}

pub(super) struct Scope {
    pub(super) witness: Witness,
    actual_arms: [bool; 2],
    early: bool,
}

impl Scope {
    fn observation(&self, state: &State) -> bool {
        let Some(held) = state.pending_closure_calls.get(&self.witness.call) else {
            return false;
        };
        self.actual_arms == [true, true]
            && held.len() == 2
            && self.witness.arms.iter().all(|arm| {
                held.contains(&arm.formation)
                    && state.loans.iter().filter(|loan| **loan == arm.loan).count() == 1
            })
    }

    pub(super) fn arm(&mut self, split: UnitExpressionId, index: usize, flows: &Flows) {
        if split != self.witness.split {
            return;
        }
        let arm = &self.witness.arms[index];
        let unselected = &self.witness.arms[1 - index];
        self.actual_arms[index] = flows.next.as_ref().is_some_and(|state| {
            flows.breaks.is_none()
                && flows.continues.is_none()
                && state.loans.iter().filter(|loan| **loan == arm.loan).count() == 1
                && !state.loans.contains(&unselected.loan)
        });
    }
}

impl Checker<'_> {
    pub(super) fn begin_named_callable_prefix(
        &mut self,
        call: UnitExpressionId,
        callee: ExpressionId,
        args: &[CallArgument],
        state: &State,
    ) -> Option<Scope> {
        let prior = self.named_callable_prefix.take();
        if prior.is_none() {
            self.named_callable_prefix = self.named_callable_prefix_site(call, callee, args, state);
        }
        prior
    }

    pub(super) fn named_callable_return(&mut self, id: ExpressionId, state: &State) {
        let id = self.unit_expression(id);
        if let Some(scope) = self
            .named_callable_prefix
            .as_mut()
            .filter(|scope| scope.witness.exit == Some(id))
        {
            scope.early = scope.observation(state);
        }
    }

    pub(super) fn finish_named_callable_prefix(
        &mut self,
        call: UnitExpressionId,
        prior: Option<Scope>,
        flows: &Flows,
        clean: bool,
    ) {
        let completed = std::mem::replace(&mut self.named_callable_prefix, prior);
        let Some(scope) = completed.filter(|scope| scope.witness.call == call) else {
            return;
        };
        let witness = (clean
            && scope.witness.exit.is_some() == scope.early
            && self.completed_arguments.contains(&scope.witness.argument)
            && flows.breaks.is_none()
            && flows.continues.is_none()
            && flows
                .next
                .as_ref()
                .is_some_and(|state| scope.observation(state)))
        .then_some(scope.witness);
        self.named_callable_prefixes
            .entry(call)
            .and_modify(|previous| {
                if previous.as_ref() != witness.as_ref() {
                    *previous = None;
                }
            })
            .or_insert(witness);
    }

    fn named_callable_prefix_site(
        &self,
        call: UnitExpressionId,
        callee: ExpressionId,
        args: &[CallArgument],
        state: &State,
    ) -> Option<Scope> {
        let [argument] = args else { return None };
        let typed = self.typed.call(call)?;
        let builtin = |id| {
            self.typed
                .expression_type(id)
                .and_then(|ty| match self.typed.types().get(ty)? {
                    UnitTypeKind::Builtin(kind) => Some(*kind),
                    _ => None,
                })
        };
        if typed.target() != UnitCallTarget::FunctionValue
            || typed.aborts()
            || typed.receiver().is_some()
            || typed.arguments().len() != 1
            || builtin(call) != Some(BuiltinType::Unit)
            || builtin(self.unit_expression(argument.value)) != Some(BuiltinType::Int)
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
        let payload = |id| ast.expressions().get(id).ok().map(|node| node.payload());
        let only = |id: StatementId| {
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
        let parameter = |id| {
            let node = ast.expressions().get(id).ok()?;
            (matches!(node.payload(), Expression::Name)
                && self.symbol_kind(self.reference_symbol(node.span())?)
                    == Some(SymbolKind::ValueParameter))
            .then_some(self.reference_symbol(node.span())?)
        };
        let split = ungroup(callee)?;
        let Expression::If {
            condition,
            then_branch,
            else_branch: Some(other),
            ..
        } = payload(split)?
        else {
            return None;
        };
        let selector = parameter(*condition)?;
        let arg = ungroup(argument.value)?;
        let Expression::If {
            condition,
            then_branch: returning,
            else_branch: Some(normal),
            ..
        } = payload(arg)?
        else {
            return None;
        };
        if selector == parameter(*condition)? {
            return None;
        }
        let yes = only(*returning)?;
        let exit = match payload(yes)? {
            Expression::Return { value: None, .. } => Some(self.unit_expression(yes)),
            Expression::Literal(LiteralKind::Integer(_)) => None,
            _ => return None,
        };
        if !matches!(
            payload(only(*normal)?)?,
            Expression::Literal(LiteralKind::Integer(_))
        ) {
            return None;
        }
        let arm = |body| {
            let leaf = ast.expressions().get(only(body)?).ok()?;
            if !matches!(leaf.payload(), Expression::Name) {
                return None;
            }
            let binding = self.reference_symbol(leaf.span())?;
            let origins = state.closures.get(&binding)?;
            if origins.len() != 1
                || self.expression_live_after[call.expression().index()].contains(&binding)
            {
                return None;
            }
            let formation = *origins.iter().next()?;
            let mut captures = self.captures_of(formation.expression());
            let capture = captures.next()?;
            let UnitClosureCaptureSource::Symbol(source) = capture.source() else {
                return None;
            };
            if captures.next().is_some() || capture.borrow_kind() != Some(LoanKind::Shared) {
                return None;
            }
            let mut loans = state
                .loans
                .iter()
                .filter(|loan| loan.owner == ActiveLoanOwner::Closure(formation));
            let loan = loans.next()?;
            (loans.next().is_none() && !loan.reserved && loan.kind == LoanKind::Shared
                && capture.reference_span() == loan.origin
                && matches!(&loan.target, ActiveLoanTarget::Place(place) if place.is_root() && place.root() == source))
                .then(|| Arm { binding, formation, source, loan: loan.clone() })
        };
        let left = arm(*then_branch)?;
        let right = arm(*other)?;
        if left.formation == right.formation || left.source == right.source {
            return None;
        }
        Some(Scope {
            witness: Witness {
                call,
                split: self.unit_expression(split),
                argument: self.unit_expression(argument.value),
                exit,
                arms: [left, right],
            },
            actual_arms: [false; 2],
            early: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ownership_checking::compilation_unit::formed_tests::Fixture;

    const ORIGINAL: &str = "fun read(xs: List<Int>) {}\nfun invoke(f: () -> Unit, n: Int) { val used = f() }\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean, early: Boolean) { val first: (Int) -> Unit = { n -> read(xs) }\nval second: (Int) -> Unit = { n -> read(ys) }\nval used = (if (flag) first else second)(if (early) return else 0) }";

    #[test]
    fn actual_named_callable_operand_survives_to_both_prefix_exits() {
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("named-prefix.ko", ORIGINAL, rooted);
            let shared = fixture.shared();
            assert!(shared.clone().validate().is_ok());
            let raw = fixture.dataflow(&fixture.parts(&shared));
            let [receipt] = raw.named_callable_prefixes.as_slice() else {
                panic!("one original call prefix has both real exits, rooted={rooted}");
            };
            let witness = &receipt.witness;
            let source = fixture.source(0);
            let id = |text| UnitExpressionId::new(source, fixture.expression(0, text));
            assert_eq!(
                witness.call,
                id("(if (flag) first else second)(if (early) return else 0)")
            );
            assert_eq!(witness.argument, id("if (early) return else 0"));
            assert_eq!(witness.exit, Some(id("return")));
            assert_eq!(witness.split, id("if (flag) first else second"));
            for (arm, (name, source, formation)) in witness.arms.iter().zip([
                ("first", "xs", "{ n -> read(xs) }"),
                ("second", "ys", "{ n -> read(ys) }"),
            ]) {
                assert_eq!(arm.binding, fixture.local(0, name));
                assert_eq!(arm.formation, id(formation));
                assert_eq!(fixture.sources.slice(arm.loan.origin), Ok(source));
                assert!(
                    matches!(&arm.loan.target, ActiveLoanTarget::Place(place) if place.root() == arm.source)
                );
            }
            use crate::ownership_checking::{
                UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
            };
            for (branch, (selected, plan)) in witness.arms.iter().zip(&receipt.arms).enumerate() {
                let unselected = &witness.arms[1 - branch];
                let entry = UnitDropPoint::BranchEntry {
                    control: witness.split,
                    branch,
                };
                let entry_targets = raw
                    .drops
                    .iter()
                    .filter_map(|drop| (drop.point() == entry).then_some(drop.target()))
                    .collect::<Vec<_>>();
                assert_eq!(
                    entry_targets,
                    [
                        UnitDropTarget::Named(unselected.binding),
                        UnitDropTarget::Named(unselected.source)
                    ]
                );
                let old = plan.stale_backing;
                assert_eq!(
                    old.point(),
                    UnitDropPoint::BranchExit {
                        control: witness.split,
                        branch
                    }
                );
                assert_eq!(old.target(), UnitDropTarget::Named(selected.source));
                assert_eq!(raw.drops.iter().filter(|drop| **drop == old).count(), 1);
                for (actions, point) in [
                    (&plan.at_return, UnitDropPoint::CallReturn(witness.call)),
                    (
                        plan.at_transfer.as_ref().unwrap(),
                        UnitDropPoint::ControlTransfer(witness.exit.unwrap()),
                    ),
                ] {
                    let [end, Action::Drop(environment), Action::Drop(backing)] = actions else {
                        panic!("expected End then ordered destruction: {actions:?}");
                    };
                    assert_eq!(
                        *end,
                        Action::EndCaptureLoan {
                            closure: selected.formation,
                            source: UnitClosureCaptureSource::Symbol(selected.source),
                        }
                    );
                    assert_eq!(
                        environment.target(),
                        UnitDropTarget::Named(selected.binding)
                    );
                    assert_eq!(backing.target(), old.target());
                    assert_eq!(backing.value_origin(), old.value_origin());
                    assert_eq!(environment.point(), point);
                    assert_eq!(backing.point(), point);
                    assert!(!raw.drops.iter().any(|drop| drop.point() == point
                        && [environment.target(), backing.target()].contains(&drop.target())));
                }
            }
            for invalid in [
                ORIGINAL.replace("read(ys)", "read(xs)"),
                ORIGINAL.replace("if (early)", "if (flag)"),
                ORIGINAL.replace("if (flag)", "if (true)"),
            ] {
                let fixture = Fixture::standard_source("named-prefix.ko", &invalid, rooted);
                let shared = fixture.shared();
                let raw = fixture.dataflow(&fixture.parts(&shared));
                assert!(raw.named_callable_prefixes.is_empty(), "{invalid}");
            }
        }
    }
}
