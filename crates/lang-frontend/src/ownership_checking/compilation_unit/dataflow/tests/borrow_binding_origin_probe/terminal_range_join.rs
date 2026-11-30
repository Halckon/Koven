use super::*;

#[test]
fn closed_named_range_terminal_arm_uses_real_edges() {
    use crate::ownership_checking::{
        UnitDropPoint, UnitDropTarget, UnitLoanTarget, UnitPreflightFacts, UnitValueDeliveryKind,
    };
    let provider = include_str!("../../../../../../../lang-std/koven/algorithms/ranges.ko")
        .strip_prefix("package koven.algorithms\n")
        .unwrap();
    for arm in [
        "if (flag) { return } else { mark(2) }",
        "if (flag) { mark(1) } else { return }",
    ] {
        for rooted in [false, true] {
            let text = format!(
                "{provider}
                fun mark(n: Int): Unit {{}}
                fun observe(window: View<Int>): Unit {{}}
                fun consume(own value: List<Int>): Unit {{}}
                fun run(flag: Boolean): Unit {{
                    val backing = listOf(7, 9)
                    borrow val part = take(backing, 1)
                    {arm}
                    observe(part)
                    consume(backing)
                }}"
            );
            let fixture = Fixture::range_receiver_source("range-return.ko", &text, rooted);
            let (owned, events) = capture(|| fixture.shared());
            assert!(
                owned.clone().validate().is_ok(),
                "{arm}, rooted={rooted}: {:?} {:?}",
                owned.diagnostics(),
                owned.deferred()
            );
            let source = fixture.source(0);
            let id = |code| UnitExpressionId::new(source, fixture.expression(0, code));
            let root = fixture.symbol(0, "backing");
            let [binding] = owned.borrow_results().bindings() else {
                panic!("one actual binding")
            };
            assert!(
                matches!(binding.origin(), UnitLoanTarget::Place(place) if place.root() == root && place.is_root())
            );
            let mut ends = owned
                .borrow_results()
                .ends()
                .iter()
                .filter(|end| end.binding() == binding.binding());
            let early = UnitDropPoint::ControlTransfer(id("return"));
            let terminal_end = ends.clone().filter(|end| end.point() == early).count();
            let normal_end = ends.find(|end| matches!(end.point(), UnitDropPoint::AfterStatement(point)
                if matches!(fixture.parsed[0].ast().statements().get(point.statement()).unwrap().payload(),
                    crate::parser::Statement::Expression { expression } if *expression == id("observe(part)").expression()
                ))).expect("actual post-observe end");
            removal_index(&owned, &events, binding, normal_end);
            let root_drops: Vec<_> = owned
                .drops()
                .iter()
                .filter(|drop| drop.target() == UnitDropTarget::Named(root))
                .map(|drop| drop.point())
                .collect();
            let moves: Vec<_> = owned
                .value_deliveries()
                .iter()
                .filter(|delivery| {
                    delivery.kind() == UnitValueDeliveryKind::Move
                        && delivery
                            .place()
                            .is_some_and(|place| place.is_root() && place.root() == root)
                })
                .map(|delivery| delivery.call())
                .collect();
            assert_eq!(moves, [id("consume(backing)")]);
            assert_eq!(root_drops, [early]);
            let authorities = owned.closed_range_join_authorities();
            let authority = authorities
                .get(&binding.binding())
                .expect("certified ordinary terminal arm");
            assert_eq!(authority.terminal(), Some(id("return")));
            let mut missing = owned.clone();
            missing
                .borrow_results
                .ends
                .retain(|end| end.point() != early);
            assert!(missing.closed_range_join_authorities().is_empty());
            assert_eq!(
                terminal_end,
                1,
                "ordinary product must publish the actual early end; ends: {:?}",
                owned.borrow_results().ends()
            );
        }
    }
}
