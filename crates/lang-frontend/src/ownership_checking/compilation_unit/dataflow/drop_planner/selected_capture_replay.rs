//! Experimental per-arm execution of the real planner, with no published evidence.
//! The test preserves child identity at the actual move so the opaque slot cleanup
//! can recover it, linked to real checker removals. It emits no child EndCaptureLoan.
use super::super::{
    ActiveLoanOwner, ActiveLoanTarget,
    tests::selected_capture_probe::{SelectedReturn, observe_selected_return},
};
use std::cell::RefCell;

use super::{
    ExpressionId, PlannerDropPoint, UnitStatementId, UnitSymbolId, ValueState,
    action_source::ActionHandle,
};
use crate::{
    ownership_checking::{
        LoanKind, UnitClosureCaptureDescriptor, UnitClosureCaptureSource as Source, UnitDropPoint,
        UnitDropTarget, UnitIterationCleanupAction, UnitIterationExitKind,
        compilation_unit::formed_tests::Fixture,
    },
    parser::Expression,
    source::Span,
    type_checking::UnitExpressionId,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Selection {
    control: ExpressionId,
    arm: usize,
    g: UnitSymbolId,
    f: UnitSymbolId,
    wrapper: ExpressionId,
}

#[derive(Clone, Copy)]
pub(super) struct Child {
    pub(super) lambda: ExpressionId,
    provider: UnitStatementId,
}

#[derive(Debug, Clone)]
struct SlotCleanup {
    arm: usize,
    child: ExpressionId,
    provider: UnitStatementId,
    borrow: Vec<Source>,
    origin: Span,
    captured_drop: (usize, ActionHandle),
    owner_drop: Option<(usize, ActionHandle)>,
    point: PlannerDropPoint,
}

struct Replay {
    selection: Selection,
    incoming: Option<[ExpressionId; 2]>,
    saved: Option<(Child, Span, Vec<Source>)>,
    slot_cleanup: Option<SlotCleanup>,
}

thread_local! {
    static REPLAY: RefCell<Option<Replay>> = const { RefCell::new(None) };
}

fn replay<T>(selection: Selection, analyze: impl FnOnce() -> T) -> (T, Replay) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            REPLAY.with_borrow_mut(|replay| *replay = None);
        }
    }
    REPLAY.with_borrow_mut(|replay| {
        assert!(replay.is_none());
        *replay = Some(Replay {
            selection,
            incoming: None,
            saved: None,
            slot_cleanup: None,
        });
    });
    let _reset = Reset;
    let data = analyze();
    let observation = REPLAY.with_borrow_mut(|replay| replay.take().unwrap());
    (data, observation)
}

pub(super) fn select(control: ExpressionId, states: &mut Vec<ValueState>) {
    REPLAY.with_borrow_mut(|replay| {
        let Some(replay) = replay.as_mut().filter(|r| r.selection.control == control) else {
            return;
        };
        let [left, right] = states.as_slice() else {
            panic!("both original arms must actually continue");
        };
        assert!(replay.incoming.is_none());
        replay.incoming = Some([
            left.closures[&replay.selection.g],
            right.closures[&replay.selection.g],
        ]);
        let selected = states.swap_remove(replay.selection.arm);
        states.clear();
        states.push(selected);
    });
}

pub(super) fn before_move(
    wrapper: ExpressionId,
    symbol: UnitSymbolId,
    state: &ValueState,
) -> Option<Child> {
    REPLAY.with_borrow(|replay| {
        let selection = replay.as_ref()?.selection;
        (selection.wrapper == wrapper && selection.g == symbol).then_some(())?;
        Some(Child {
            lambda: *state.closures.get(&symbol)?,
            provider: state.iterations.last()?.statement,
        })
    })
}

pub(super) fn moved(
    child: Child,
    origin: Span,
    captures: impl Iterator<Item = UnitClosureCaptureDescriptor>,
) {
    REPLAY.with_borrow_mut(|replay| {
        let replay = replay.as_mut().unwrap();
        let borrowed = captures
            .filter(|capture| capture.borrow_kind() == Some(LoanKind::Shared))
            .map(|capture| capture.source())
            .collect();
        assert!(replay.saved.replace((child, origin, borrowed)).is_none());
    });
}

pub(super) fn cleanup(
    point: PlannerDropPoint,
    wrapper: ExpressionId,
    source: Source,
    captured_drop: Option<(usize, ActionHandle)>,
) {
    REPLAY.with_borrow_mut(|replay| {
        let Some(replay) = replay
            .as_mut()
            .filter(|r| r.selection.wrapper == wrapper && source == Source::Symbol(r.selection.g))
        else {
            return;
        };
        let (child, origin, borrow) = replay
            .saved
            .take()
            .expect("actual captured child still belongs to the wrapper");
        assert!(
            replay
                .slot_cleanup
                .replace(SlotCleanup {
                    arm: replay.selection.arm,
                    child: child.lambda,
                    provider: child.provider,
                    borrow,
                    origin,
                    captured_drop: captured_drop.expect("a real captured-slot action"),
                    owner_drop: None,
                    point,
                })
                .is_none()
        );
    });
}

pub(super) fn owner_cleanup(
    point: PlannerDropPoint,
    wrapper: ExpressionId,
    symbol: UnitSymbolId,
    owner_drop: Option<(usize, ActionHandle)>,
) {
    REPLAY.with_borrow_mut(|replay| {
        let Some(replay) = replay
            .as_mut()
            .filter(|r| r.selection.wrapper == wrapper && r.selection.f == symbol)
        else {
            return;
        };
        let evidence = replay
            .slot_cleanup
            .as_mut()
            .expect("wrapper drop follows the captured slot");
        assert_eq!(evidence.point, point);
        let owner_drop = owner_drop.expect("a real named-owner action");
        assert!(evidence.owner_drop.replace(owner_drop).is_none());
    });
}

fn verifies(
    evidence: &SlotCleanup,
    arm: usize,
    incoming: [ExpressionId; 2],
    provider: UnitStatementId,
    element: UnitSymbolId,
    call: ExpressionId,
    origin: Span,
) -> bool {
    evidence.arm == arm
        && evidence.child == incoming[arm]
        && evidence.provider == provider
        && evidence.point == PlannerDropPoint::CallReturn(call)
        && evidence.origin == origin
        && evidence
            .owner_drop
            .as_ref()
            .is_some_and(|(ordinal, owner)| {
                evidence.captured_drop.0 + 1 == *ordinal && evidence.captured_drop.1.precedes(owner)
            })
        && if arm == 0 {
            evidence.borrow == [Source::Symbol(element)]
        } else {
            evidence.borrow.is_empty()
        }
}

fn matches_actual_retirement(
    selected: &SelectedReturn,
    arm: usize,
    provider: UnitStatementId,
    child: UnitExpressionId,
    element: UnitSymbolId,
    call: UnitExpressionId,
    capture_origin: Option<Span>,
) -> bool {
    if selected.call != call
        || selected.provider != provider
        || !selected.provider_loan_stayed_active
        || selected.selected_children != [child]
    {
        return false;
    }
    match (arm, capture_origin, selected.removed.as_slice()) {
        (0, Some(origin), [loan]) => {
            loan.owner == ActiveLoanOwner::Closure(child)
                && loan.kind == LoanKind::Shared
                && !loan.reserved
                && loan.origin == origin
                && matches!(&loan.target, ActiveLoanTarget::Place(place) if place.root() == element)
        }
        (1, None, []) => true,
        _ => false,
    }
}

#[test]
fn actual_planner_consumes_each_arm_and_reads_child_at_outer_slot_cleanup() {
    const SOURCE: &str = "fun read(n: Int) {}\nfun run(xs: List<Int>, flag: Boolean) { for (n in xs) {\nvar g: () -> Unit = {}\nif (flag) { g = ({ read(n) }) } else { g = ({}) }\nval f: move () -> Unit = move { g() }\nval used = f()\nbreak } }";
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("iteration.ko", SOURCE, rooted);
        let unit = fixture.source(0);
        let expr = |text| fixture.expression(0, text);
        let lambda = |text| match fixture.parsed[0]
            .ast()
            .expressions()
            .get(expr(text))
            .unwrap()
            .payload()
        {
            Expression::Group { expression } => *expression,
            other => panic!("expected grouped lambda, got {other:?}"),
        };
        let incoming = [lambda("({ read(n) })"), lambda("({})")];
        assert_ne!(incoming[0], incoming[1]);
        let g = fixture.local(0, "g");
        let f = fixture.local(0, "f");
        let wrapper = expr("move { g() }");
        let call = expr("f()");
        let jump = expr("break");
        let control = expr("if (flag) { g = ({ read(n) }) } else { g = ({}) }");
        let qualified = |expr| UnitExpressionId::new(unit, expr);
        let statement = fixture.parsed[0]
            .ast()
            .statements()
            .iter()
            .find_map(|(id, node)| {
                matches!(node.payload(), crate::parser::Statement::For { .. })
                    .then_some(UnitStatementId::new(unit, id))
            })
            .expect("the actual outer provider");
        for arm in 0..2 {
            // Both observers use the same actual selected analysis, not a fabricated
            // capture-end action or equality of unrelated partial analyses.
            let ((trial, selected), replay) = replay(
                Selection {
                    control,
                    arm,
                    g,
                    f,
                    wrapper,
                },
                || {
                    observe_selected_return(
                        qualified(control),
                        arm,
                        qualified(call),
                        qualified(wrapper),
                        statement,
                        || fixture.shared(),
                    )
                },
            );
            assert!(trial.diagnostics().is_empty(), "{:?}", trial.diagnostics());
            assert!(trial.deferred().is_empty(), "{:?}", trial.deferred());
            assert_eq!(replay.incoming, Some(incoming));
            assert!(replay.saved.is_none());
            let evidence = replay.slot_cleanup.expect("actual captured owner cleanup");
            let [provider] = trial.iterations() else {
                panic!("one real provider")
            };
            assert_eq!(statement, provider.descriptor().statement());
            let [binding] = provider.bindings() else {
                panic!("one real element")
            };
            let element = binding.symbol();
            assert_eq!(fixture.sources.slice(binding.declaration_span()), Ok("n"));
            let assignment = expr(if arm == 0 {
                "g = ({ read(n) })"
            } else {
                "g = ({})"
            });
            let origin = fixture.parsed[0]
                .ast()
                .expressions()
                .get(assignment)
                .unwrap()
                .span();
            assert!(verifies(
                &evidence, arm, incoming, statement, element, call, origin
            ));
            let wrong_provider = fixture.parsed[0]
                .ast()
                .statements()
                .iter()
                .map(|(id, _)| UnitStatementId::new(unit, id))
                .find(|id| *id != statement)
                .unwrap();
            assert!(!verifies(
                &evidence,
                arm,
                incoming,
                wrong_provider,
                element,
                call,
                origin
            ));
            let child = qualified(evidence.child);
            let capture_origin = trial.captures().iter().find_map(|capture| {
                (capture.lambda() == child && capture.source() == Source::Symbol(element))
                    .then_some(capture.reference_span())
            });
            let check = |returned, arm, source, provider| {
                matches_actual_retirement(
                    returned,
                    arm,
                    provider,
                    child,
                    source,
                    qualified(call),
                    capture_origin,
                )
            };
            assert!(check(&selected, arm, element, statement));
            assert!(!check(&selected, 1 - arm, element, statement));
            assert!(!check(&selected, arm, element, wrong_provider));
            let mut early = selected.clone();
            early.call = qualified(wrapper);
            assert!(!check(&early, arm, element, statement));
            if arm == 0 {
                assert!(!check(&selected, arm, g, statement));
                let mut duplicate = selected.clone();
                duplicate.removed.push(selected.removed[0].clone());
                assert!(!check(&duplicate, arm, element, statement));
                let mut absent = selected.clone();
                absent.removed.clear();
                assert!(!check(&absent, arm, element, statement));
            }
            for bad in [
                SlotCleanup {
                    arm: 1 - arm,
                    ..evidence.clone()
                },
                SlotCleanup {
                    owner_drop: Some((
                        evidence.captured_drop.0 + 1,
                        evidence.captured_drop.1.clone(),
                    )),
                    ..evidence.clone()
                },
                SlotCleanup {
                    owner_drop: evidence
                        .owner_drop
                        .clone()
                        .map(|(ordinal, handle)| (ordinal + 1, handle)),
                    ..evidence.clone()
                },
                SlotCleanup {
                    child: incoming[1 - arm],
                    ..evidence.clone()
                },
                SlotCleanup {
                    point: PlannerDropPoint::ControlTransfer(jump),
                    ..evidence.clone()
                },
                SlotCleanup {
                    borrow: if arm == 0 {
                        vec![]
                    } else {
                        vec![Source::Symbol(element)]
                    },
                    ..evidence.clone()
                },
            ] {
                assert!(!verifies(
                    &bad, arm, incoming, statement, element, call, origin
                ));
            }
            let jump = UnitExpressionId::new(unit, jump);
            let exit = provider
                .exits()
                .iter()
                .find(|exit| exit.kind() == UnitIterationExitKind::Break(jump))
                .expect("actual provider reaches the original break");
            assert_eq!(exit.point(), UnitDropPoint::ControlTransfer(jump));
            let end_element = exit
                .actions()
                .iter()
                .position(|action| *action == UnitIterationCleanupAction::EndElement(statement))
                .expect("real break ends the iteration element");
            let end_provider = exit
                .actions()
                .iter()
                .position(|action| *action == UnitIterationCleanupAction::EndSource(statement))
                .expect("real break ends the provider after the element");
            assert!(end_element < end_provider);
            assert!(
                !exit.actions().iter().any(|action| matches!(
                    action,
                    UnitIterationCleanupAction::EndCaptureLoan { .. }
                )),
                "break must not end the child again"
            );
            let wrapper = UnitExpressionId::new(unit, wrapper);
            let call = UnitExpressionId::new(unit, call);
            let drops = trial
                .drops()
                .iter()
                .filter(|drop| {
                    drop.target()
                        == UnitDropTarget::Captured {
                            closure: wrapper,
                            source: Source::Symbol(g),
                        }
                })
                .map(|drop| drop.point())
                .collect::<Vec<_>>();
            assert_eq!(drops, [UnitDropPoint::CallReturn(call)]);
            let named = trial
                .drops()
                .iter()
                .filter(|drop| drop.target() == UnitDropTarget::Named(f))
                .map(|drop| drop.point())
                .collect::<Vec<_>>();
            assert_eq!(named, [UnitDropPoint::CallReturn(call)]);
            assert!(
                !trial.iteration_loan_ends.iter().any(|(_, action)| matches!(
                    action,
                    UnitIterationCleanupAction::EndCaptureLoan { closure, .. }
                        if *closure == UnitExpressionId::new(unit, incoming[arm])
                )),
                "this prototype must not manufacture child-loan retirement"
            );
        }
    }
}
