//! Pair of actual continuing inputs for a terminal, same-round capture choice.
//! It does not describe a closure move, a retirement, or lowering admission.
use super::{ActiveLoan, ActiveLoanOwner, ActiveLoanTarget, Checker, Flows, State};
use crate::{
    ast::StatementId,
    name_resolution::{SymbolKind, UnitSymbolId},
    ownership_checking::LoanKind,
    parser::{AssignmentOperator, Expression, Item, Statement, VariableKind},
    source::Span,
    type_checking::{
        IterationProvider, UnitCallTarget, UnitExpressionId, UnitSequentialIterationBinding,
        UnitStatementId,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Site {
    pub(super) control: UnitExpressionId,
    pub(super) provider: UnitStatementId,
    element: UnitSymbolId,
    pub(super) selected: UnitSymbolId,
    pub(super) wrapper: UnitExpressionId,
    pub(super) owner: UnitSymbolId,
    pub(super) call: UnitExpressionId,
    jump: UnitExpressionId,
    pub(super) formations: [UnitExpressionId; 2],
    capture_origin: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in super::super) struct Pair {
    pub(super) site: Site,
    provider_loan: ActiveLoan,
    capture: ActiveLoan,
}

pub(super) struct Incoming {
    provider: ActiveLoan,
    child: Option<ActiveLoan>,
}

impl Site {
    pub(super) fn arm(self, arm: usize, flows: &Flows) -> Option<Incoming> {
        if flows.breaks.is_some() || flows.continues.is_some() {
            return None;
        }
        let state = flows.next.as_ref()?;
        let expected = *self.formations.get(arm)?;
        let actual = state.closures.get(&self.selected)?;
        if actual.len() != 1 || !actual.contains(&expected) {
            return None;
        }
        let provider = self.active_element(state)?.clone();
        let mut captures = state
            .loans
            .iter()
            .filter(|loan| matches!(loan.owner, ActiveLoanOwner::Closure(_)));
        let child = captures.next().cloned();
        if captures.next().is_some()
            || match (arm, &child) {
                (0, Some(loan)) => {
                    loan.owner != ActiveLoanOwner::Closure(expected)
                        || loan.kind != LoanKind::Shared
                        || loan.reserved
                        || loan.origin != self.capture_origin
                        || !matches!(&loan.target, ActiveLoanTarget::Place(place) if place.root() == self.element)
                }
                (1, None) => false,
                _ => true,
            }
        {
            return None;
        }
        Some(Incoming { provider, child })
    }

    fn active_element(self, state: &State) -> Option<&ActiveLoan> {
        let mut loans = state
            .loans
            .iter()
            .filter(|loan| loan.owner == ActiveLoanOwner::IterationElement(self.provider));
        let loan = loans.next()?;
        (loans.next().is_none() && loan.kind == LoanKind::Shared && !loan.reserved
            && matches!(&loan.target, ActiveLoanTarget::Place(place) if place.root() == self.element))
            .then_some(loan)
    }

    pub(super) fn pair(self, arms: [Option<Incoming>; 2]) -> Option<Pair> {
        let [Some(left), Some(right)] = arms else {
            return None;
        };
        if left.provider != right.provider || right.child.is_some() {
            return None;
        }
        Some(Pair {
            site: self,
            provider_loan: left.provider,
            capture: left.child?,
        })
    }
}

impl Checker<'_> {
    pub(super) fn finish_guarded_capture_scope(
        &mut self,
        site: Option<Site>,
        checked: &Result<Flows, crate::ownership_checking::OwnershipCheckingError>,
    ) {
        if let Some(site) = site
            && (!checked.as_ref().is_ok_and(|flow| {
                flow.next.is_none() && flow.breaks.is_some() && flow.continues.is_none()
            }) || self.call_dispatch.get(&site.call) != Some(&true))
        {
            self.guarded_capture_inputs.insert(site.control, None);
        }
    }

    pub(super) fn guarded_capture_site(
        &self,
        scope: StatementId,
        elements: &[StatementId],
        state: &State,
    ) -> Option<Site> {
        let [g_decl, split, f_decl, use_stmt, jump] = elements else {
            return None;
        };
        let ast = self.parsed.ast();
        let mut providers = state.loans.iter().filter_map(|loan| match loan.owner {
            ActiveLoanOwner::IterationElement(statement) => Some(statement),
            _ => None,
        });
        let provider = providers.next()?;
        if providers.next().is_some() || provider.source_unit() != self.source_unit {
            return None;
        }
        let descriptor = self.typed.sequential_iteration(provider)?;
        let UnitSequentialIterationBinding::Name(element) = descriptor.binding() else {
            return None;
        };
        if !matches!(descriptor.provider(), IterationProvider::Sequential(_))
            || !matches!(ast.statements().get(provider.statement()).ok()?.payload(),
                Statement::For { body, .. } if *body == scope)
        {
            return None;
        }
        let local = |id| {
            let Statement::LocalVariable { declaration } = ast.statements().get(id).ok()?.payload()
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
            Some((*kind, *self.marker_symbol(*name)?, *initializer))
        };
        let expression = |id| match ast.statements().get(id).ok()?.payload() {
            Statement::Expression { expression } => Some(*expression),
            _ => None,
        };
        let only_expression = |id| match ast.statements().get(id).ok()?.payload() {
            Statement::Block { elements }
            | Statement::ControlBody { elements }
            | Statement::LambdaBody { elements } => {
                let [only] = elements.as_slice() else {
                    return None;
                };
                expression(*only)
            }
            _ => expression(id),
        };
        let reference = |id| {
            let node = ast.expressions().get(id).ok()?;
            matches!(node.payload(), Expression::Name)
                .then_some(self.reference_symbol(node.span())?)
        };
        let direct_call = |id, symbol| {
            let Expression::Call {
                callee, arguments, ..
            } = ast.expressions().get(id).ok()?.payload()
            else {
                return None;
            };
            let typed = self.typed.call(self.unit_expression(id))?;
            (arguments.is_empty()
                && reference(*callee) == Some(symbol)
                && typed.target() == UnitCallTarget::FunctionValue
                && !typed.aborts())
            .then_some(())
        };
        let (VariableKind::Var, selected, initial) = local(*g_decl)? else {
            return None;
        };
        if !matches!(
            ast.expressions().get(initial).ok()?.payload(),
            Expression::Lambda {
                move_span: None,
                ..
            }
        ) || self.captures_of(initial).next().is_some()
        {
            return None;
        }
        let split = expression(*split)?;
        let Expression::If {
            condition,
            then_branch,
            else_branch: Some(other),
            ..
        } = ast.expressions().get(split).ok()?.payload()
        else {
            return None;
        };
        // The ordinary checker may conservatively visit both arms of a
        // constant test. Require an actual parameter input for this receipt.
        if self.symbol_kind(reference(*condition)?) != Some(SymbolKind::ValueParameter) {
            return None;
        }
        let formation = |arm| {
            let assign = only_expression(arm)?;
            let Expression::Assignment {
                target,
                value,
                operator: AssignmentOperator::Assign,
                ..
            } = ast.expressions().get(assign).ok()?.payload()
            else {
                return None;
            };
            let descriptor = self.typed.assignment(self.unit_expression(assign))?;
            if !descriptor.falls_through()
                || descriptor.target() != self.unit_expression(*target)
                || descriptor.value() != self.unit_expression(*value)
                || reference(*target) != Some(selected)
            {
                return None;
            }
            let mut rhs = *value;
            while let Expression::Group { expression } = ast.expressions().get(rhs).ok()?.payload()
            {
                rhs = *expression;
            }
            matches!(
                ast.expressions().get(rhs).ok()?.payload(),
                Expression::Lambda {
                    move_span: None,
                    ..
                }
            )
            .then_some(rhs)
        };
        let left = formation(*then_branch)?;
        let right = formation(*other)?;
        let mut left_captures = self.captures_of(left);
        let child = left_captures.next()?;
        if left == right
            || left_captures.next().is_some()
            || self.captures_of(right).next().is_some()
            || child.borrow_kind() != Some(LoanKind::Shared)
            || child.source()
                != crate::ownership_checking::UnitClosureCaptureSource::Symbol(*element)
        {
            return None;
        }
        let (VariableKind::Val, f, wrapper) = local(*f_decl)? else {
            return None;
        };
        let Expression::Lambda {
            move_span: Some(_),
            body,
            ..
        } = ast.expressions().get(wrapper).ok()?.payload()
        else {
            return None;
        };
        direct_call(only_expression(*body)?, selected)?;
        let (VariableKind::Val, _, call) = local(*use_stmt)? else {
            return None;
        };
        direct_call(call, f)?;
        let jump = expression(*jump)?;
        if !matches!(
            ast.expressions().get(jump).ok()?.payload(),
            Expression::Break { .. }
        ) {
            return None;
        }
        let site = Site {
            control: self.unit_expression(split),
            provider,
            element: *element,
            selected,
            wrapper: self.unit_expression(wrapper),
            owner: f,
            call: self.unit_expression(call),
            jump: self.unit_expression(jump),
            formations: [self.unit_expression(left), self.unit_expression(right)],
            capture_origin: child.reference_span(),
        };
        site.active_element(state).map(|_| site)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ownership_checking::compilation_unit::{
        capture, contracts,
        formed_tests::{Fixture, Parts},
    };

    const SOURCE: &str = "fun read(n: Int) {}
fun run(xs: List<Int>, flag: Boolean) { for (n in xs) {
var g: () -> Unit = {}
if (flag) { g = ({ read(n) }) } else { g = ({}) }
val f: move () -> Unit = move { g() }
val used = f()
break } }";

    #[test]
    fn default_checker_records_only_complete_guarded_capture_inputs() {
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("iteration.ko", SOURCE, rooted);
            let shared = fixture.shared();
            assert!(
                shared.clone().validate().is_ok(),
                "{:?}",
                shared.diagnostics()
            );
            let raw = fixture.dataflow(&fixture.parts(&shared));
            let [receipt] = raw.guarded_capture_inputs.as_slice() else {
                panic!("one complete pair from real default checker arms");
            };
            let pair = &receipt.pair;
            let source = fixture.source(0);
            let expr = |text| UnitExpressionId::new(source, fixture.expression(0, text));
            let selected = fixture.local(0, "g");
            let [provider] = shared.iterations() else {
                panic!("one actual provider")
            };
            let [binding] = provider.bindings() else {
                panic!("one actual element")
            };
            let element = binding.symbol();
            assert_eq!(pair.site.provider, provider.descriptor().statement());
            let control = expr("if (flag) { g = ({ read(n) }) } else { g = ({}) }");
            assert_eq!(pair.site.control, control);
            assert_eq!(pair.site.selected, selected);
            assert_eq!(pair.site.element, element);
            assert_eq!(pair.site.wrapper, expr("move { g() }"));
            assert_eq!(pair.site.call, expr("f()"));
            assert_eq!(pair.site.jump, expr("break"));
            assert_eq!(receipt.plan.control, pair.site.control);
            for (arm, formation) in receipt.plan.arms.iter().zip(pair.site.formations) {
                assert_eq!(arm.formation, formation);
                let [captured, named] = &arm.drops;
                use crate::ownership_checking::{
                    UnitClosureCaptureSource, UnitDropPoint, UnitDropTarget,
                };
                assert_eq!(captured.point(), UnitDropPoint::CallReturn(pair.site.call));
                assert_eq!(named.point(), captured.point());
                assert_eq!(
                    captured.target(),
                    UnitDropTarget::Captured {
                        closure: pair.site.wrapper,
                        source: UnitClosureCaptureSource::Symbol(selected),
                    }
                );
                assert_eq!(named.target(), UnitDropTarget::Named(pair.site.owner));
                assert!(!raw.drops.contains(captured));
                assert!(!raw.drops.contains(named));
            }
            assert_eq!(
                pair.provider_loan.owner,
                ActiveLoanOwner::IterationElement(pair.site.provider)
            );
            assert_eq!(
                pair.capture.owner,
                ActiveLoanOwner::Closure(pair.site.formations[0])
            );
            assert_eq!(fixture.sources.slice(pair.capture.origin), Ok("n"));
            assert_ne!(pair.site.formations[0], pair.site.formations[1]);
            // The receipt is not a published guarded End and does not affect Flat output.
            assert!(!raw.iteration_loan_ends.iter().any(|(_, action)| matches!(
                action, crate::ownership_checking::UnitIterationCleanupAction::EndCaptureLoan { closure, .. }
                    if *closure == pair.site.formations[0]
            )));

            assert!(pair.site.pair([None, None]).is_none());
            let left = || Incoming {
                provider: pair.provider_loan.clone(),
                child: Some(pair.capture.clone()),
            };
            let right = || Incoming {
                provider: pair.provider_loan.clone(),
                child: None,
            };
            assert!(pair.site.pair([Some(right()), Some(left())]).is_none());
            let mut foreign = right();
            foreign.provider.owner = ActiveLoanOwner::Closure(pair.site.formations[1]);
            assert!(pair.site.pair([Some(left()), Some(foreign)]).is_none());

            for invalid in [
                SOURCE.replace("read(n)", "read(1)"),
                SOURCE.replace("if (flag)", "if (true)"),
                SOURCE.replace("val used = f()", "val used = f()\nval again = f()"),
            ] {
                let fixture = Fixture::standard_source("iteration.ko", &invalid, rooted);
                let shared = fixture.shared();
                let raw = fixture.dataflow(&fixture.parts(&shared));
                assert!(raw.guarded_capture_inputs.is_empty(), "{invalid}");
            }
            let invalid = format!("{SOURCE}\nfun rejected() {{ val target = 0; target = 1 }}");
            let rejected = Fixture::standard_source("iteration.ko", &invalid, rooted);
            let shared = rejected.shared();
            assert!(!shared.diagnostics().is_empty());
            // Re-run raw analysis with the original closure inputs, rather than
            // requiring the rejected shared Unit to publish them.
            let inputs = rejected.inputs();
            let names = rejected.names.names();
            let types = rejected.typed.types();
            let parts = Parts {
                bindings: shared
                    .bindings()
                    .iter()
                    .map(|binding| (binding.symbol(), *binding))
                    .collect(),
                arguments: contracts::collect_call_argument_contracts(&inputs, names, types)
                    .unwrap(),
                receivers: contracts::collect_call_receiver_contracts(&inputs, names, types)
                    .unwrap(),
                capture: capture::analyze(&inputs, names, types).unwrap(),
            };
            let raw = rejected.dataflow(&parts);
            assert!(!raw.diagnostics.is_empty());
            assert!(raw.guarded_capture_inputs.is_empty());
        }
    }
}
