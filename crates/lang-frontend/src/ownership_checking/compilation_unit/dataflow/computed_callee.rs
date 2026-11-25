//! Original arm identities retained through an immediate synchronous call.
use super::{ActiveLoan, ActiveLoanOwner, ActiveLoanTarget, Checker, ExpressionUse, Flows, State};
use crate::{
    ast::{ExpressionId, StatementId},
    name_resolution::{SymbolKind, UnitSymbolId},
    ownership_checking::{LoanKind, OwnershipCheckingError, UnitClosureCaptureSource},
    parser::{Expression, Statement},
    type_checking::{BuiltinType, UnitCallTarget, UnitExpressionId, UnitTypeKind},
};

#[derive(Clone)]
pub(super) struct Site {
    pub(super) split: UnitExpressionId,
    pub(super) call: UnitExpressionId,
    formations: [UnitExpressionId; 2],
    sources: [UnitSymbolId; 2],
    reference_spans: [crate::source::Span; 2],
    incoming: Option<[ActiveLoan; 2]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in super::super) struct Retirement {
    pub(in crate::ownership_checking::compilation_unit) call: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) split: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) arms: [(UnitExpressionId, UnitSymbolId); 2],
    pub(in crate::ownership_checking::compilation_unit) origins: [crate::source::Span; 2],
}

impl Site {
    pub(super) fn arm(&self, index: usize, flows: &Flows) -> Option<ActiveLoan> {
        if flows.breaks.is_some() || flows.continues.is_some() {
            return None;
        }
        let state = flows.next.as_ref()?;
        let formation = self.formations[index];
        let mut loans = state
            .loans
            .iter()
            .filter(|loan| matches!(loan.owner, ActiveLoanOwner::Closure(_)));
        let loan = loans.next()?;
        (loans.next().is_none()
            && loan.owner == ActiveLoanOwner::Closure(formation)
            && loan.kind == LoanKind::Shared && !loan.reserved
            && loan.origin == self.reference_spans[index]
            && matches!(&loan.target, ActiveLoanTarget::Place(place) if place.is_root() && place.root() == self.sources[index]))
            .then(|| loan.clone())
    }

    pub(super) fn observe(&mut self, arms: [Option<ActiveLoan>; 2]) {
        self.incoming = match arms {
            [Some(left), Some(right)] => Some([left, right]),
            _ => None,
        };
    }

    pub(super) fn watch(&self, state: &State) -> Option<Watch> {
        let expected = self.incoming.clone()?;
        let pending = state.pending_closure_calls.get(&self.call)?;
        if pending.len() != 2 || !self.formations.iter().all(|id| pending.contains(id)) {
            return None;
        }
        let mut loans = state
            .loans
            .iter()
            .filter(|loan| matches!(loan.owner, ActiveLoanOwner::Closure(_)));
        let actual = [loans.next()?, loans.next()?];
        if loans.next().is_some() || !expected.iter().all(|loan| actual.contains(&loan)) {
            return None;
        }
        Some(Watch {
            expected,
            removed: [false; 2],
            invalid: false,
        })
    }

    pub(super) fn finish(&self, watch: Watch, state: &State) -> Option<Retirement> {
        (!watch.invalid
            && watch.removed == [true, true]
            && !state.pending_closure_calls.contains_key(&self.call)
            && !state
                .loans
                .iter()
                .any(|loan| matches!(loan.owner, ActiveLoanOwner::Closure(_))))
        .then_some(Retirement {
            call: self.call,
            split: self.split,
            origins: self.reference_spans,
            arms: [
                (self.formations[0], self.sources[0]),
                (self.formations[1], self.sources[1]),
            ],
        })
    }
}

pub(super) struct Watch {
    expected: [ActiveLoan; 2],
    removed: [bool; 2],
    invalid: bool,
}

impl Watch {
    pub(super) fn removed(&mut self, loan: &ActiveLoan) {
        if let Some(index) = self.expected.iter().position(|expected| expected == loan) {
            self.invalid |= std::mem::replace(&mut self.removed[index], true);
        } else {
            self.invalid = true;
        }
    }
}

impl Checker<'_> {
    pub(super) fn computed_call_site(
        &self,
        call: UnitExpressionId,
        callee: ExpressionId,
    ) -> Option<Site> {
        let typed = self.typed.call(call)?;
        if typed.target() != UnitCallTarget::FunctionValue
            || typed.aborts()
            || typed.receiver().is_some()
            || !typed.arguments().is_empty()
            || !matches!(
                self.typed
                    .expression_type(call)
                    .and_then(|ty| self.typed.types().get(ty)),
                Some(UnitTypeKind::Builtin(BuiltinType::Unit))
            )
        {
            return None;
        }

        let ast = self.parsed.ast();
        let strip = |mut expression| {
            while let Expression::Group { expression: child } =
                ast.expressions().get(expression).ok()?.payload()
            {
                expression = *child;
            }
            Some(expression)
        };
        let split = strip(callee)?;
        let Expression::If {
            condition,
            then_branch,
            else_branch: Some(else_branch),
            ..
        } = ast.expressions().get(split).ok()?.payload()
        else {
            return None;
        };
        let condition = ast.expressions().get(*condition).ok()?;
        if !matches!(condition.payload(), Expression::Name)
            || self.symbol_kind(self.reference_symbol(condition.span())?)
                != Some(SymbolKind::ValueParameter)
        {
            return None;
        }
        let branch = |id: StatementId| {
            let node = ast.statements().get(id).ok()?;
            let body = match node.payload() {
                Statement::ControlBody { elements } => {
                    let [only] = elements.as_slice() else {
                        return None;
                    };
                    ast.statements().get(*only).ok()?
                }
                _ => node,
            };
            let Statement::Expression { expression } = body.payload() else {
                return None;
            };
            let lambda = strip(*expression)?;
            if !matches!(
                ast.expressions().get(lambda).ok()?.payload(),
                Expression::Lambda {
                    move_span: None,
                    ..
                }
            ) {
                return None;
            }
            let mut captures = self.captures_of(lambda);
            let capture = captures.next()?;
            let UnitClosureCaptureSource::Symbol(source) = capture.source() else {
                return None;
            };
            (captures.next().is_none() && capture.borrow_kind() == Some(LoanKind::Shared))
                .then_some((
                    self.unit_expression(lambda),
                    source,
                    capture.reference_span(),
                ))
        };
        let (left, left_source, left_span) = branch(*then_branch)?;
        let (right, right_source, right_span) = branch(*else_branch)?;
        (left != right && left_source != right_source).then_some(Site {
            call,
            split: self.unit_expression(split),
            formations: [left, right],
            sources: [left_source, right_source],
            reference_spans: [left_span, right_span],
            incoming: None,
        })
    }

    pub(super) fn check_computed_callee(
        &mut self,
        site: Option<Site>,
        callee: ExpressionId,
        state: State,
    ) -> Result<(Flows, Option<Site>), OwnershipCheckingError> {
        if site.is_none() {
            return Ok((
                self.check_expression(callee, state, ExpressionUse::Read)?,
                None,
            ));
        }
        let prior = std::mem::replace(&mut self.computed_callee_site, site);
        let flows = self.check_expression(callee, state, ExpressionUse::Read);
        let site = std::mem::replace(&mut self.computed_callee_site, prior);
        Ok((flows?, site))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ownership_checking::compilation_unit::formed_tests::Fixture;

    const ORIGINAL: &str = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean) { val used = (if (flag) ({ read(xs) }) else ({ read(ys) }))() }";

    #[test]
    fn actual_computed_callee_records_its_two_terminal_owners() {
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("computed-callee.ko", ORIGINAL, rooted);
            let shared = fixture.shared();
            assert!(
                shared.clone().validate().is_ok(),
                "{:?}",
                shared.diagnostics()
            );
            let raw = fixture.dataflow(&fixture.parts(&shared));
            let [planned] = raw.computed_callee_retirements.as_slice() else {
                panic!("one complete receipt, rooted={rooted}: {:?}", raw.drops);
            };
            let receipt = &planned.retirement;
            let source = fixture.source(0);
            let id = |text| UnitExpressionId::new(source, fixture.expression(0, text));
            assert_eq!(
                receipt.call,
                id("(if (flag) ({ read(xs) }) else ({ read(ys) }))()")
            );
            assert_eq!(
                receipt.split,
                id("if (flag) ({ read(xs) }) else ({ read(ys) })")
            );
            let source_symbol = |name: &str| {
                let start = ORIGINAL.find(&format!("own {name}")).unwrap() + 4;
                let resolution = fixture.names.names().source_units()[source.index()].resolution();
                let symbol = resolution
                    .symbols()
                    .iter()
                    .find(|symbol| symbol.span().start() == start)
                    .unwrap();
                assert_eq!(symbol.name(), name);
                UnitSymbolId::new(source, symbol.id())
            };
            assert_eq!(
                receipt.arms,
                [
                    (id("{ read(xs) }"), source_symbol("xs")),
                    (id("{ read(ys) }"), source_symbol("ys")),
                ]
            );
            for (branch, (arm, &(formation, symbol))) in
                planned.arms.iter().zip(&receipt.arms).enumerate()
            {
                use crate::ownership_checking::{UnitDropPoint, UnitDropTarget};
                assert_eq!(
                    arm.at_return.point(),
                    UnitDropPoint::CallReturn(receipt.call)
                );
                assert_eq!(arm.at_return.target(), UnitDropTarget::Temporary(formation));
                assert_eq!(arm.early.target(), UnitDropTarget::Named(symbol));
                assert_eq!(
                    arm.early.point(),
                    UnitDropPoint::BranchExit {
                        control: receipt.split,
                        branch
                    }
                );
                assert!(raw.drops.contains(&arm.early));
                assert!(!raw.drops.contains(&arm.at_return));
            }
            assert_eq!(
                receipt
                    .origins
                    .map(|span| fixture.sources.slice(span).unwrap()),
                ["xs", "ys"]
            );
            assert!(
                !raw.drops.iter().any(|drop| drop.point()
                    == crate::ownership_checking::UnitDropPoint::CallReturn(receipt.call)),
                "branch owners must not be published as unguarded CallReturn drops"
            );
            for invalid in [
                ORIGINAL.replace("read(ys)", "read(xs)"),
                ORIGINAL.replace("if (flag)", "if (true)"),
                ORIGINAL.replace("({ read(ys) })", "({})"),
            ] {
                let fixture = Fixture::standard_source("computed-callee.ko", &invalid, rooted);
                let shared = fixture.shared();
                let raw = fixture.dataflow(&fixture.parts(&shared));
                assert!(raw.computed_callee_retirements.is_empty(), "{invalid}");
            }
        }
    }
}
