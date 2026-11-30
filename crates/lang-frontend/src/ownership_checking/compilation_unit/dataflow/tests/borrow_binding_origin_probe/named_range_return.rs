use super::*;

#[test]
fn named_range_loop_return_closes_original_backing_only_on_early_edge() {
    use crate::ownership_checking::{
        UnitDropPoint as Point, UnitDropTarget, UnitIterationCleanupAction as Action,
        UnitIterationExitKind as Exit, UnitLoanTarget, UnitValueDeliveryKind,
    };
    let provider = include_str!("../../../../../../../lang-std/koven/algorithms/ranges.ko")
        .strip_prefix("package koven.algorithms\n")
        .unwrap();
    let source = format!(
        r#"{provider}
fun observe(part: View<Int>): Unit {{ if (part.size == 2) {{ println("view") }} }}
fun consume(own xs: List<Int>): Unit {{ if (xs.size == 2) {{ println("owner") }} }}
fun scan(): Unit {{
    val xs = listOf(7, 9)
    borrow val part = take(xs, 2)
    for (item in part) {{
        if (item == 7) {{ return }}
    }}
    observe(part)
    consume(xs)
}}
fun main(): Unit {{ scan() }}
"#
    );
    for rooted in [false, true] {
        let f = Fixture::range_receiver_source("named-range-return.ko", &source, rooted);
        let (owned, events) = capture(|| f.shared());
        assert!(
            owned.diagnostics().is_empty() && owned.deferred().is_empty(),
            "{rooted}: {:?} {:?}",
            owned.diagnostics(),
            owned.deferred()
        );
        let ids = |spelling| UnitExpressionId::new(f.source(0), f.expression(0, spelling));
        let [binding] = owned.borrow_results().bindings() else {
            panic!("one Range")
        };
        let UnitLoanTarget::Place(root) = binding.origin() else {
            panic!("same source root")
        };
        assert_eq!(binding.source_loan().unwrap().call(), ids("take(xs, 2)"));
        let root = root.root();
        let jump = ids("return");
        let early = Point::ControlTransfer(jump);
        let control = ids("if (item == 7) { return }");
        assert_eq!(
            owned
                .named_range_loop_reuse_controls()
                .get(&binding.binding()),
            Some(&(
                control,
                Some(crate::ownership_checking::NamedRangeLoopTransfer::Return(
                    jump
                ))
            )),
        );
        let mut missing_early_end = owned.clone();
        missing_early_end
            .borrow_results
            .ends
            .retain(|end| end.point() != early);
        assert!(
            missing_early_end
                .named_range_loop_reuse_controls()
                .is_empty()
        );

        let [early_end, normal_end] = owned.borrow_results().ends() else {
            panic!("two ends")
        };
        assert_eq!(early_end.binding(), binding.binding());
        assert_eq!(normal_end.binding(), binding.binding());
        assert_eq!(early_end.point(), early);
        let Point::AfterStatement(observer) = normal_end.point() else {
            panic!("last observer")
        };
        assert!(
            matches!(f.parsed[0].ast().statements().get(observer.statement()).unwrap().payload(),
            crate::parser::Statement::Expression { expression } if *expression == ids("observe(part)").expression())
        );
        removal_index(&owned, &events, binding, normal_end);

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
            panic!("actual loop item")
        };
        let returned = plan
            .exits()
            .iter()
            .find(|exit| exit.kind() == Exit::Return(jump))
            .unwrap();
        assert_eq!(returned.point(), early);
        let drops: Vec<_> = owned
            .drops()
            .iter()
            .filter(|drop| drop.target() == UnitDropTarget::Named(root))
            .collect();
        let [drop] = drops.as_slice() else {
            panic!("unique original owner retirement")
        };
        assert_eq!(drop.point(), early);
        let mut missing_shared_drop = owned.clone();
        missing_shared_drop.drops.retain(|other| other != *drop);
        assert!(
            missing_shared_drop
                .named_range_loop_reuse_controls()
                .is_empty()
        );

        assert!(matches!(returned.actions(),
            [Action::EndBinding { statement, symbol }, Action::EndElement(element),
             Action::FinishProvider(provider), Action::EndSource(source), Action::Drop(owner)]
                if *statement == stmt && *symbol == item.symbol() && *element == stmt
                    && *provider == stmt && *source == stmt && owner == *drop));
        let exhaustion = plan
            .exits()
            .iter()
            .find(|exit| exit.kind() == Exit::Exhaustion)
            .unwrap();
        assert_eq!(exhaustion.point(), Point::LoopExit(stmt));
        assert!(
            matches!(exhaustion.actions(), [Action::FinishProvider(p), Action::EndSource(s)]
            if *p == stmt && *s == stmt)
        );
        assert!(owned.value_deliveries().iter().any(|delivery| {
            delivery.call() == ids("consume(xs)")
                && delivery.kind() == UnitValueDeliveryKind::Move
                && delivery
                    .place()
                    .is_some_and(|place| place.is_root() && place.root() == root)
        }));
        for negative in [
            source.replace(
                "    observe(part)\n    consume(xs)",
                "    consume(xs)\n    observe(part)",
            ),
            source.replace(
                "if (item == 7) { return }",
                "if (item == 7) { return }; if (item == 9) { return }",
            ),
        ] {
            let f =
                Fixture::range_receiver_source("blocked-named-range-return.ko", &negative, rooted);
            let blocked = f.shared();
            assert!(
                blocked
                    .diagnostics()
                    .iter()
                    .any(|diag| diag.code().to_string() == "L0135")
            );
            assert!(blocked.named_range_loop_reuse_controls().is_empty());
        }
    }
}

#[test]
fn named_range_loop_block_return_preserves_exact_ownership() {
    assert_exact_named_range_return_arm(
        "block { return }",
        &[
            "block { println(\"extra\"); return }",
            "block { block { return } }",
        ],
    );
}

#[test]
fn named_range_loop_print_return_preserves_exact_ownership() {
    assert_exact_named_range_return_arm(
        r#"println("logged"); return"#,
        &[
            "observe(part); return",
            r#"println("logged"); println("extra"); return"#,
            r#"println("value=${item}"); return"#,
        ],
    );
}

fn assert_exact_named_range_return_arm(arm: &str, blocked_arms: &[&str]) {
    use crate::ownership_checking::{
        UnitDropPoint as Point, UnitDropTarget, UnitIterationCleanupAction as Action,
        UnitIterationExitKind as Exit, UnitLoanTarget, UnitValueDeliveryKind,
    };
    let provider = include_str!("../../../../../../../lang-std/koven/algorithms/ranges.ko")
        .strip_prefix("package koven.algorithms\n")
        .unwrap();
    let exact = format!(
        r#"{provider}
fun observe(part: View<Int>): Unit {{ if (part.size == 2) {{ println("view") }} }}
fun consume(own xs: List<Int>): Unit {{ if (xs.size == 2) {{ println("owner") }} }}
fun scan(): Unit {{
    val xs = listOf(7,9)
    borrow val part = take(xs,2)
    for (item in part) {{
        if (item == 7) {{ {arm} }}
    }}
    observe(part)
    consume(xs)
}}
fun main(): Unit {{ scan() }}
"#
    );
    for rooted in [false, true] {
        let f = Fixture::range_receiver_source("range-block-return.ko", &exact, rooted);
        let (owned, events) = capture(|| f.shared());
        assert!(
            owned.diagnostics().is_empty() && owned.deferred().is_empty(),
            "rooted={rooted}: {:?} {:?}",
            owned.diagnostics(),
            owned.deferred()
        );
        let [binding] = owned.borrow_results().bindings() else {
            panic!("one actual descriptor")
        };
        let UnitLoanTarget::Place(root) = binding.origin() else {
            panic!("original List")
        };
        let jump = UnitExpressionId::new(f.source(0), f.expression(0, "return"));
        let early = Point::ControlTransfer(jump);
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
            panic!("one iteration item")
        };
        let returned = plan
            .exits()
            .iter()
            .find(|exit| exit.kind() == Exit::Return(jump))
            .unwrap();
        assert_eq!(returned.point(), early);
        let owner_drops: Vec<_> = owned
            .drops()
            .iter()
            .filter(|drop| drop.target() == UnitDropTarget::Named(root.root()))
            .collect();
        let [original] = owner_drops.as_slice() else {
            panic!("one actual owner drop, early only");
        };
        assert_eq!(original.point(), early);
        assert!(matches!(returned.actions(),
            [Action::EndBinding { statement, symbol }, Action::EndElement(element),
             Action::FinishProvider(provider), Action::EndSource(source), Action::Drop(owner)]
                if *statement == stmt && *symbol == item.symbol() && *element == stmt
                    && *provider == stmt && *source == stmt && owner == *original));
        let [early_end, normal_end] = owned.borrow_results().ends() else {
            panic!("one actual end per edge");
        };
        assert_eq!(
            (early_end.binding(), early_end.point()),
            (binding.binding(), early)
        );
        assert_eq!(normal_end.binding(), binding.binding());
        let Point::AfterStatement(observer) = normal_end.point() else {
            panic!("normal Range end must follow its final observer");
        };
        let observed = f.expression(0, "observe(part)");
        assert!(
            matches!(f.parsed[0].ast().statements().get(observer.statement()).unwrap().payload(),
            crate::parser::Statement::Expression { expression } if *expression == observed)
        );
        removal_index(&owned, &events, binding, normal_end);
        let consume = UnitExpressionId::new(f.source(0), f.expression(0, "consume(xs)"));
        assert!(owned.value_deliveries().iter().any(|delivery| {
            delivery.call() == consume
                && delivery.kind() == UnitValueDeliveryKind::Move
                && delivery
                    .place()
                    .is_some_and(|place| place.is_root() && place.root() == root.root())
        }));
        let control = UnitExpressionId::new(
            f.source(0),
            f.expression(0, &format!("if (item == 7) {{ {arm} }}")),
        );
        assert_eq!(
            owned
                .named_range_loop_reuse_controls()
                .get(&binding.binding()),
            Some(&(
                control,
                Some(crate::ownership_checking::NamedRangeLoopTransfer::Return(
                    jump
                ))
            ))
        );
        let early_move = exact.replace(
            "    observe(part)\n    consume(xs)",
            "    consume(xs)\n    observe(part)",
        );
        for blocked in blocked_arms
            .iter()
            .map(|blocked| exact.replace(arm, blocked))
            .chain(std::iter::once(early_move))
        {
            let rejected =
                Fixture::range_receiver_source("unsupported-block-return.ko", &blocked, rooted)
                    .shared();
            assert!(
                rejected
                    .diagnostics()
                    .iter()
                    .any(|diag| diag.code().to_string() == "L0135"),
                "rooted={rooted}: {:?}",
                rejected.diagnostics()
            );
            assert!(rejected.named_range_loop_reuse_controls().is_empty());
        }
        assert!(
            plan.exits().iter().any(
                |exit| exit.kind() == Exit::Exhaustion && exit.point() == Point::LoopExit(stmt)
            )
        );
    }
}
