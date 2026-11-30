use super::*;
use crate::{
    diagnostic::DiagnosticDetail,
    ownership_checking::{UnitDropPoint, UnitValueDeliveryKind, UnitValueDeliverySource},
    type_checking::UnitExpressionId,
};

// Exact original Single inputs, with the current callee-first ownership contract.
const DIRECT: &str = "fun read(xs: List<Int>) {}\nfun consume(own g: move (Unit) -> Unit) {}\nfun run(own xs: List<Int>) {\nval f: move (Unit) -> Unit = move { arg -> read(xs) }\nval used = f(consume(f)) }";
const CONDITIONAL: &str = "fun read(xs: List<Int>) {}\nfun consume(own g: move (Unit) -> Unit) {}\nfun noop(): Unit {}\nfun run(flag: Boolean, own xs: List<Int>) {\nval f: move (Unit) -> Unit = move { arg -> read(xs) }\nval used = f(if (flag) (consume(f)) else (noop())) }";

// Two concrete formations feed the same evaluated place. Whichever arm ran,
// the later owned operand must not invalidate that place before dispatch.
const SELECTED: &str = "fun read(xs: List<Int>) {}\nfun consume(own g: move (Unit) -> Unit) {}\nfun run(flag: Boolean, own xs: List<Int>, own ys: List<Int>) {\nval f: move (Unit) -> Unit = if (flag) (move { arg -> read(xs) }) else (move { arg -> read(ys) })\nval used = f(consume(f)) }";

#[test]
fn evaluated_move_callee_cannot_be_consumed_by_a_continuing_operand() {
    for text in [DIRECT, CONDITIONAL, SELECTED] {
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("held-callee.ko", text, rooted);
            let facts = fixture.shared();
            let [error] = facts.diagnostics() else {
                panic!(
                    "expected one callee loan conflict: {:?}",
                    facts.diagnostics()
                );
            };
            assert_eq!(error.code().to_string(), "L0135");
            assert_eq!(fixture.sources.slice(error.primary_span()), Ok("f"));
            assert_eq!(
                error.primary_span().start(),
                text.find("consume(f)").unwrap() + "consume(".len()
            );
            let labels = error
                .details()
                .iter()
                .filter_map(|detail| match detail {
                    DiagnosticDetail::Label(label) => Some(label.span()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let [held, contract] = labels.as_slice() else {
                panic!("expected evaluated callee and own parameter labels: {labels:?}");
            };
            assert_eq!(fixture.sources.slice(*held), Ok("f"));
            assert_eq!(held.start(), text.find(" = f(").unwrap() + " = ".len());
            assert_eq!(
                fixture.sources.slice(*contract),
                Ok("own g: move (Unit) -> Unit")
            );
            assert!(facts.value_deliveries().is_empty());
            assert!(facts.drops().is_empty());
            assert!(facts.validate().is_err());
        }
    }
}

#[test]
fn pending_move_callee_allows_shared_read_and_bare_return() {
    const NORMAL: &str = "fun read(xs: List<Int>) {}\nfun consume(own g: move (Unit) -> Unit) {}\nfun inspect(borrow g: move (Unit) -> Unit) {}\nfun run(own xs: List<Int>) {\nval f: move (Unit) -> Unit = move { arg -> read(xs) }\nval used = f(inspect(f)); consume(f) }";
    const EARLY: &str = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>) {\nval f: move (Unit) -> Unit = move { arg -> read(xs) }\nf(return) }";
    let selected_normal = SELECTED
        .replace(
            "val used = f(consume(f))",
            "val used = f(inspect(f)); consume(f)",
        )
        .replace(
            "fun run(flag:",
            "fun inspect(borrow g: move (Unit) -> Unit) {}\nfun run(flag:",
        );
    let selected_early = SELECTED.replace("f(consume(f))", "f(return)");
    for (text, outer, normal) in [
        (NORMAL, "f(inspect(f))", true),
        (EARLY, "f(return)", false),
        (selected_normal.as_str(), "f(inspect(f))", true),
        (selected_early.as_str(), "f(return)", false),
    ] {
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("held-callee.ko", text, rooted);
            let call = |text| UnitExpressionId::new(fixture.source(0), fixture.expression(0, text));
            let facts = fixture.shared();
            assert!(
                facts.diagnostics().is_empty(),
                "{text}: {:?}",
                facts.diagnostics()
            );
            assert!(
                facts.deferred().is_empty(),
                "{text}: {:?}",
                facts.deferred()
            );
            let outer = call(outer);
            assert_eq!(facts.call_may_dispatch(outer), Some(normal));
            if normal {
                assert_eq!(facts.call_may_dispatch(call("inspect(f)")), Some(true));
                let binding = fixture.local(0, "f");
                let moved = call("consume(f)");
                assert!(facts.value_deliveries().iter().any(|delivery| {
                    delivery.call() == moved
                        && delivery.kind() == UnitValueDeliveryKind::Move
                        && matches!(delivery.source(), UnitValueDeliverySource::Place(place)
                            if place.is_root() && place.root() == binding)
                }));
            } else {
                assert!(
                    !facts
                        .drops()
                        .iter()
                        .any(|drop| { drop.point() == UnitDropPoint::CallReturn(outer) })
                );
            }
            assert!(facts.validate().is_ok());
        }
    }
}
