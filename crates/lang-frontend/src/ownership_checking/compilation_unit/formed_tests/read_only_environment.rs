use super::*;
use crate::{
    diagnostic::DiagnosticDetail,
    ownership_checking::{ClosureCaptureEffect, ClosureCaptureMode, UnitClosureCaptureSource},
    type_checking::UnitExpressionId,
};

// ADR-0009: a MoveOnly environment is still accessed through a shared,
// non-consuming thunk. Its owned slots are not ordinary owned locals.
const ORIGINAL: &str = "fun make(): move () -> Unit = move {}\nfun read(xs: List<Int>) {}\nfun run(flag: Boolean, own xs: List<Int>) {\nval base: move () -> Unit = if (flag) (move { read(xs) }) else (make())\nval outer: move () -> Unit = move {\nval inner: move () -> Unit = move { base() }\nval used = inner() }\nval used = outer() }";

#[test]
fn nested_move_rejects_taking_read_only_owned_environment_slots() {
    let twice = ORIGINAL.replace(
        "val used = outer() }",
        "val used = outer()\nval again = outer() }",
    );
    // No capture allocation does not make the factory's function pointer Copyable.
    let pointer = ORIGINAL.replace("if (flag) (move { read(xs) }) else (make())", "make()");
    for source in [ORIGINAL, twice.as_str(), pointer.as_str()] {
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("read-only-environment.ko", source, rooted);
            let facts = fixture.shared();
            let [error] = facts.diagnostics() else {
                panic!("one nested owned capture error: {:?}", facts.diagnostics());
            };
            assert_eq!(error.code().to_string(), "L0138");
            assert_eq!(fixture.sources.slice(error.primary_span()), Ok("base"));
            assert_eq!(error.primary_span().start(), source.find("base()").unwrap());
            let [DiagnosticDetail::Label(label)] = error.details() else {
                panic!("the actual capture source is identified");
            };
            assert_eq!(fixture.sources.slice(label.span()), Ok("base"));
            assert_eq!(
                label.span().start(),
                source.find("val base").unwrap() + "val ".len()
            );
            assert!(facts.drops().is_empty());
            assert!(facts.validate().is_err());
        }
    }
}

#[test]
fn read_only_calls_and_owning_locals_remain_supported() {
    let ordinary = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>) { val base: move () -> Unit = move { read(xs) }\nval outer: move () -> Unit = move { base() }\nval used = outer()\nval again = outer() }";
    let new_local = "fun read(xs: List<Int>) {}\nfun run() { val outer: move () -> Unit = move { val local = listOf(1)\nval inner: move () -> Unit = move { read(local) }\nval used = inner() }\nval used = outer()\nval again = outer() }";
    for source in [ordinary, new_local] {
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("read-only-environment.ko", source, rooted);
            let facts = fixture.shared();
            assert!(facts.diagnostics().is_empty(), "{:?}", facts.diagnostics());
            assert!(facts.deferred().is_empty(), "{:?}", facts.deferred());
            let id = |name| UnitExpressionId::new(fixture.source(0), fixture.expression(0, name));
            let (formation, source_symbol) = if source == ordinary {
                ("move { base() }", "base")
            } else {
                ("move { read(local) }", "local")
            };
            let source_symbol = UnitClosureCaptureSource::Symbol(fixture.local(0, source_symbol));
            assert!(
                facts.captures_of(id(formation)).any(|capture| {
                    capture.source() == source_symbol
                        && capture.mode() == ClosureCaptureMode::Owned
                        && capture.effect() == ClosureCaptureEffect::Move
                }),
                "the control must involve a genuine Owned/Move capture"
            );
            let mut outer_calls = 0;
            for (expr, node) in fixture.parsed[0].ast().expressions().iter() {
                if fixture.sources.slice(node.span()) == Ok("outer()") {
                    outer_calls += 1;
                    assert_eq!(
                        facts.call_may_dispatch(UnitExpressionId::new(fixture.source(0), expr)),
                        Some(true)
                    );
                }
            }
            assert_eq!(outer_calls, 2);
            assert_eq!(
                facts.call_may_dispatch(id(if source == ordinary {
                    "base()"
                } else {
                    "inner()"
                })),
                Some(true)
            );
            assert!(facts.validate().is_ok());
        }
    }
}

#[test]
fn exact_old_nested_list_owners_cannot_move_the_same_parent_slot_twice() {
    // Exact legacy source; the diagnostic replaces the illegal second move,
    // not the separate valid contract of independent invocation lifetimes.
    let text = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>) {
            val outer: move () -> Unit = move {
                val inner: move () -> Unit = move { read(xs) }
                val used = inner()
            }
            val used = outer()
        }";
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("nested-list-owner.ko", text, rooted);
        let facts = fixture.shared();
        let [error] = facts.diagnostics() else {
            panic!(
                "one real nested owned-capture error: {:?}",
                facts.diagnostics()
            );
        };
        assert_eq!(error.code().to_string(), "L0138");
        assert_eq!(fixture.sources.slice(error.primary_span()), Ok("xs"));
        assert_eq!(
            error.primary_span().start(),
            text.find("read(xs)").unwrap() + "read(".len()
        );
        let [DiagnosticDetail::Label(label)] = error.details() else {
            panic!("the original owning declaration must be identified");
        };
        assert_eq!(fixture.sources.slice(label.span()), Ok("xs"));
        assert_eq!(
            label.span().start(),
            text.find("own xs").unwrap() + "own ".len()
        );
        assert!(facts.value_deliveries().is_empty() && facts.drops().is_empty());
        assert!(facts.validate().is_err());
    }
}
