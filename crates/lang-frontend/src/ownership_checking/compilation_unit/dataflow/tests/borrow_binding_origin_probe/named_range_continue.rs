use super::*;

#[test]
fn named_range_loop_reuse_conditional_continue_retains_provider_until_exhaustion() {
    use crate::ownership_checking::{
        UnitDropPoint, UnitIterationCleanupAction as Action, UnitIterationExitKind as Exit,
        UnitLoanTarget,
    };
    let provider = include_str!("../../../../../../../lang-std/koven/algorithms/ranges.ko")
        .strip_prefix("package koven.algorithms\n")
        .unwrap();
    let source = format!(
        r#"{provider}
fun observe(part: View<Int>): Unit {{
    if (part.size == 2) {{ println("view") }}
}}
fun consume(own xs: List<Int>): Unit {{
    if (xs.size == 2) {{ println("owner") }}
}}
fun main(): Unit {{
    val xs = listOf(7, 9)
    borrow val part = take(xs, 2)
    for (item in part) {{
        if (item == 7) {{ continue }}
    }}
    observe(part)
    consume(xs)
}}
"#
    );
    for rooted in [false, true] {
        let f = Fixture::range_receiver_source("named-range-continue.ko", &source, rooted);
        let (owned, events) = capture(|| f.shared());
        assert!(
            owned.diagnostics().is_empty() && owned.deferred().is_empty(),
            "rooted={rooted}: {:?} {:?}",
            owned.diagnostics(),
            owned.deferred(),
        );
        let [binding] = owned.borrow_results().bindings() else {
            panic!("one descriptor")
        };
        let [end] = owned.borrow_results().ends() else {
            panic!("one descriptor end")
        };
        let ids = |spelling| UnitExpressionId::new(f.source(0), f.expression(0, spelling));
        assert_eq!(binding.source_loan().unwrap().call(), ids("take(xs, 2)"));
        let plan = owned
            .iterations()
            .iter()
            .find(|plan| {
                matches!(plan.source(),
            Some(UnitLoanTarget::Place(place)) if place.root() == binding.binding())
            })
            .unwrap();
        let stmt = plan.descriptor().statement();
        let [item] = plan.bindings() else {
            panic!("one actual iteration item")
        };
        let jump = ids("continue");
        use crate::ownership_checking::NamedRangeLoopTransfer;
        let control = ids("if (item == 7) { continue }");
        assert_eq!(
            owned
                .named_range_loop_reuse_controls()
                .get(&binding.binding()),
            Some(&(control, Some(NamedRangeLoopTransfer::Continue(jump)))),
        );
        let mut mislabelled = owned.clone();
        mislabelled.borrow_results.named_range_loop_reuses[0].transfer =
            Some(NamedRangeLoopTransfer::Break(jump));
        assert!(mislabelled.named_range_loop_reuse_controls().is_empty());
        let mut premature_retirement = owned.clone();
        let provider_retirement = plan
            .exits()
            .iter()
            .find(|exit| exit.kind() == Exit::Exhaustion)
            .expect("real provider retirement")
            .actions();
        premature_retirement
            .iterations
            .iter_mut()
            .flat_map(|p| &mut p.exits)
            .find(|exit| exit.kind() == Exit::Continue(jump))
            .unwrap()
            .actions
            .extend_from_slice(provider_retirement);
        assert!(
            premature_retirement
                .named_range_loop_reuse_controls()
                .is_empty()
        );
        let mut wrong_point = owned.clone();
        let mut wrong_owner = owned.clone();
        for (product, is_wrong_point) in [(&mut wrong_point, true), (&mut wrong_owner, false)] {
            let exit = product
                .iterations
                .iter_mut()
                .flat_map(|p| &mut p.exits)
                .find(|exit| exit.kind() == Exit::Continue(jump))
                .unwrap();
            if is_wrong_point {
                exit.point = UnitDropPoint::ControlTransfer(control);
            } else {
                let Action::EndBinding { symbol, .. } = &mut exit.actions[0] else {
                    panic!("actual item ends first");
                };
                *symbol = binding.binding();
            }
            assert!(product.named_range_loop_reuse_controls().is_empty());
        }

        use crate::ownership_checking::{BorrowSourceLoan, UnitPreflightFacts};
        assert!(
            owned
                .named_range_observer_continuations()
                .contains_key(&stmt),
            "the actual Continue closes only its own element"
        );
        let mut detached_source = owned.clone();
        let claimed_source = binding.source_loan().unwrap();
        // The original carrier call and all loop-edge actions are unchanged;
        // only the claimed source argument now points at a same-file jump.
        detached_source.borrow_results.bindings[0].source_loan = Some(BorrowSourceLoan {
            call: claimed_source.call(),
            argument: jump,
        });
        assert!(
            !detached_source
                .named_range_observer_continuations()
                .contains_key(&stmt),
            "a genuine Continue edge cannot authorize an unrecorded source loan"
        );

        let jump_edge = plan
            .exits()
            .iter()
            .find(|exit| exit.kind() == Exit::Continue(jump))
            .unwrap();
        assert_eq!(jump_edge.point(), UnitDropPoint::ControlTransfer(jump));
        let closes_item = |actions: &[Action]| {
            matches!(actions,
            [Action::EndBinding { statement, symbol }, Action::EndElement(owner)]
                if *statement == stmt && *owner == stmt && *symbol == item.symbol())
        };
        assert!(closes_item(jump_edge.actions()));
        let backedge = plan
            .exits()
            .iter()
            .find(|exit| exit.kind() == Exit::Fallthrough)
            .unwrap();
        assert_ne!(jump_edge.point(), backedge.point());
        assert!(closes_item(backedge.actions()));
        let exhaustion = plan
            .exits()
            .iter()
            .find(|exit| exit.kind() == Exit::Exhaustion)
            .unwrap();
        assert_eq!(exhaustion.point(), UnitDropPoint::LoopExit(stmt));
        assert!(
            matches!(exhaustion.actions(), [Action::FinishProvider(finish), Action::EndSource(source)]
            if *finish == stmt && *source == stmt)
        );
        assert_eq!(end.binding(), binding.binding());
        assert_ne!(end.point(), jump_edge.point());
        assert_ne!(end.point(), exhaustion.point());
        let UnitDropPoint::AfterStatement(observer) = end.point() else {
            panic!("the descriptor must finish at the actual final observer");
        };
        assert!(
            matches!(f.parsed[0].ast().statements().get(observer.statement()).unwrap().payload(),
            crate::parser::Statement::Expression { expression } if *expression == ids("observe(part)").expression())
        );
        removal_index(&owned, &events, binding, end);
        let UnitLoanTarget::Place(original) = binding.origin() else {
            panic!("original List root")
        };
        let root = original.root();
        assert!(owned.value_deliveries().iter().any(|delivery| {
            delivery.call() == ids("consume(xs)")
                && delivery.kind() == crate::ownership_checking::UnitValueDeliveryKind::Move
                && delivery
                    .place()
                    .is_some_and(|place| place.is_root() && place.root() == root)
        }));
        assert!(!owned.drops().iter().any(|drop|
            drop.target() == crate::ownership_checking::UnitDropTarget::Named(root)));
        for negative in [
            source.replace(
                "    observe(part)\n    consume(xs)",
                "    consume(xs)\n    observe(part)",
            ),
            source.replace(
                "if (item == 7) { continue }",
                "if (item == 7) { continue }; println(\"other\")",
            ),
            source.replace(
                "if (item == 7) { continue }",
                "if (item == 7) { return }; if (item == 9) { return }",
            ),
        ] {
            assert_ne!(negative, source);
            let blocked =
                Fixture::range_receiver_source("blocked-range-continue.ko", &negative, rooted)
                    .shared();
            assert!(
                blocked
                    .diagnostics()
                    .iter()
                    .any(|diagnostic| diagnostic.code().to_string() == "L0135"),
                "{:?}",
                blocked.diagnostics()
            );
            assert!(blocked.named_range_loop_reuse_controls().is_empty());
        }
    }
}
