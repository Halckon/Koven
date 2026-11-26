use super::*;
use crate::{
    diagnostic::DiagnosticDetail,
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, UnitClosureCaptureSource, UnitValueDeliveryKind,
        UnitValueDeliverySource,
    },
    type_checking::UnitExpressionId,
};

const TAKE: &str = "fun take(own input: List<Int>) {}\nfun run(own xs: List<Int>) { val outer: move () -> Unit = move { take(xs) }; val used = outer() }";
const RETURN: &str = "fun run(own xs: List<Int>) { val outer: move () -> List<Int> = move { return xs }; val used = outer() }";

#[test]
fn direct_transfer_cannot_consume_a_closed_over_owner() {
    for (text, leading, parameter) in [(TAKE, "take(", true), (RETURN, "return ", false)] {
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("read-only-direct.ko", text, rooted);
            let facts = fixture.shared();
            let [error] = facts.diagnostics() else {
                panic!(
                    "one ownership diagnostic in {text}: {:?}",
                    facts.diagnostics()
                );
            };
            assert_eq!(error.code().to_string(), "L0133");
            let primary = error.primary_span();
            assert_eq!(fixture.sources.slice(primary), Ok("xs"));
            assert_eq!(
                primary.start(),
                text.find(&format!("{leading}xs")).unwrap() + leading.len()
            );
            let labels = error
                .details()
                .iter()
                .filter_map(|detail| match detail {
                    DiagnosticDetail::Label(label) => Some(label.span()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let capture = labels.first().copied().expect("the original owner label");
            assert_eq!(fixture.sources.slice(capture), Ok("xs"));
            assert_eq!(capture.start(), text.find("own xs").unwrap() + "own ".len());
            assert_eq!(labels.len(), 1 + usize::from(parameter));
            if parameter {
                assert_eq!(fixture.sources.slice(labels[1]), Ok("own input: List<Int>"));
            }
            assert!(
                facts.value_deliveries().is_empty(),
                "a rejected move cannot publish a transfer"
            );
            assert!(facts.drops().is_empty());
            assert!(facts.validate().is_err());
        }
    }
}

#[test]
fn invocation_locals_and_copy_captures_keep_their_real_deliveries() {
    const LOCAL: &str = "fun take(own input: List<Int>) {}\nfun run() { val outer: move () -> Unit = move { val ys = listOf(1); take(ys) }; val used = outer() }";
    const COPY: &str = "fun take(own input: Int) {}\nfun run(xs: Int) { val outer: move () -> Unit = move { take(xs) }; val used = outer() }";
    const PARAM: &str = "fun take(own input: List<Int>) {}\nfun run(own xs: List<Int>) { val outer: move (own List<Int>) -> Unit = move { ys -> take(ys) }; val used = outer(xs) }";
    for (text, argument, kind) in [
        (LOCAL, "ys", UnitValueDeliveryKind::Move),
        (COPY, "xs", UnitValueDeliveryKind::Copy),
        (PARAM, "ys", UnitValueDeliveryKind::Move),
    ] {
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("read-only-direct.ko", text, rooted);
            let facts = fixture.shared();
            assert!(
                facts.diagnostics().is_empty(),
                "{text}: {:?}",
                facts.diagnostics()
            );
            assert!(facts.deferred().is_empty());
            let unit =
                |input| UnitExpressionId::new(fixture.source(0), fixture.expression(0, input));
            let call = unit(if argument == "xs" {
                "take(xs)"
            } else {
                "take(ys)"
            });
            let symbol = fixture.symbol(0, argument);
            let deliveries = facts
                .value_deliveries()
                .iter()
                .filter(|item| item.call() == call)
                .collect::<Vec<_>>();
            let [delivery] = deliveries.as_slice() else {
                panic!("one actual operand delivery at the call: {deliveries:?}");
            };
            assert_eq!(delivery.kind(), kind);
            assert!(
                matches!(delivery.source(), UnitValueDeliverySource::Place(place) if place.is_root() && place.root() == symbol)
            );
            if text == COPY {
                assert!(facts.captures_of(unit("move { take(xs) }")).any(|capture| {
                    capture.source() == UnitClosureCaptureSource::Symbol(symbol)
                        && capture.mode() == ClosureCaptureMode::Owned
                        && capture.effect() == ClosureCaptureEffect::Copy
                }));
            }
            assert!(facts.validate().is_ok());
        }
    }
}
