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

#[test]
fn old_readonly_owned_descendants_cannot_create_child_slot_or_snapshot() {
    // Each exact legacy source tried to move the same owned slot a second time,
    // from an ordinary shared invocation. Some are physically thin, not Copy.
    const READ_OLD: &str = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>) {
            val base: move () -> Unit = move { read(xs) }
            val outer: move () -> Unit = move {
                var f: move () -> Unit = move { base() }
                for (_ in listOf(1)) {}
                val used = f()
            }
            val used = outer()
        }";
    const CONSUME_OLD: &str = "fun take(own xs: List<Int>) {}\nfun run(own xs: List<Int>) {\nval base: move () -> Unit = move { take(xs) }\nval outer: move () -> Unit = move { var f: move () -> Unit = move { base() }\nfor (_ in listOf(1)) {}\nval used = f() }\nval used = outer() }";
    const THIN_OLD: &str = "fun run(flag: Boolean) {\nval base: move () -> Unit = move {}\nval outer: move () -> Unit = if (flag) (move { val f: move () -> Unit = move { base() }\nval used = f() }) else (move {})\nval used = outer() }";
    for (text, consumes) in [(READ_OLD, false), (CONSUME_OLD, true), (THIN_OLD, false)] {
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("readonly-retirement.ko", text, rooted);
            let facts = fixture.shared();
            let mut seen_nested = false;
            let mut seen_consume = false;
            for error in facts.diagnostics() {
                let primary = error.primary_span();
                let labels = error
                    .details()
                    .iter()
                    .filter_map(|detail| match detail {
                        DiagnosticDetail::Label(label) => Some(label.span()),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                match error.code().to_string().as_str() {
                    "L0138" => {
                        assert!(!seen_nested, "only one actual illegal second move");
                        seen_nested = true;
                        assert_eq!(fixture.sources.slice(primary), Ok("base"));
                        assert_eq!(primary.start(), text.find("base()").unwrap());
                        let [label] = labels.as_slice() else {
                            panic!("the outer-owned captured slot is labeled");
                        };
                        assert_eq!(fixture.sources.slice(*label), Ok("base"));
                        assert_eq!(label.start(), text.find("val base").unwrap() + "val ".len());
                    }
                    "L0133" if consumes => {
                        assert!(!seen_consume, "only one actual illegal take");
                        seen_consume = true;
                        assert_eq!(fixture.sources.slice(primary), Ok("xs"));
                        assert_eq!(
                            primary.start(),
                            text.find("take(xs)").unwrap() + "take(".len()
                        );
                        assert_eq!(labels.len(), 2);
                        assert_eq!(
                            labels[0].start(),
                            text.find("fun run(own xs").unwrap() + "fun run(own ".len()
                        );
                        assert_eq!(fixture.sources.slice(labels[0]), Ok("xs"));
                        assert_eq!(fixture.sources.slice(labels[1]), Ok("own xs: List<Int>"));
                        assert_eq!(
                            labels[1].start(),
                            text.find("fun take(own xs").unwrap() + "fun take(".len()
                        );
                    }
                    _ => panic!("unexpected source diagnostic rooted={rooted}: {error:?}"),
                }
            }
            assert!(
                seen_nested && seen_consume == consumes,
                "rooted={rooted}: {text}: {:?}",
                facts.diagnostics()
            );
            assert!(
                facts.deferred().is_empty(),
                "this is an ownership error, not a queued deferral"
            );
            assert!(
                facts.drops().is_empty()
                    && facts.iterations().is_empty()
                    && facts.value_deliveries().is_empty()
            );
            assert!(facts.validate().is_err());
        }
    }
}

#[test]
fn exact_enclosing_thin_leaf_loop_sources_reject_second_move() {
    const ONE: &str = "fun run() { val base: move () -> Unit = move {}\nval outer: move () -> Unit = move { var f: move () -> Unit = move { base() }\nfor (_ in listOf(1)) {}\nval used = f() }\nval used = outer() }";
    const TWO: &str = "fun run() { val a: move () -> Unit = move {}\nval b: move () -> Unit = move {}\nval outer: move () -> Unit = move { var f: move () -> Unit = move { val x = a()\nval y = b() }\nfor (_ in listOf(1)) {}\nval used = f() }\nval used = outer() }";
    for (text, bindings) in [(ONE, &["base"][..]), (TWO, &["a", "b"][..])] {
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("readonly-thin-loop.ko", text, rooted);
            let facts = fixture.shared();
            let mut actual = std::collections::BTreeSet::new();
            for error in facts.diagnostics() {
                assert_eq!(error.code().to_string(), "L0138");
                let primary = error.primary_span();
                let name = fixture.sources.slice(primary).unwrap();
                assert!(bindings.contains(&name));
                assert_eq!(primary.start(), text.find(&format!("{name}()")).unwrap());
                let [DiagnosticDetail::Label(label)] = error.details() else {
                    panic!("the original owning declaration must be identified");
                };
                assert_eq!(fixture.sources.slice(label.span()), Ok(name));
                assert_eq!(
                    label.span().start(),
                    text.find(&format!("val {name}:")).unwrap() + 4
                );
                assert!(actual.insert(name));
            }
            assert_eq!(
                actual,
                bindings.iter().copied().collect(),
                "both independent captures must be rejected; rooted={rooted}"
            );
            assert!(facts.deferred().is_empty());
            assert!(facts.drops().is_empty());
            assert!(facts.iterations().is_empty());
            assert!(facts.value_deliveries().is_empty());
            assert!(facts.validate().is_err());
        }
    }
}

#[test]
fn selected_thin_idle_provider_rejects_original_parent_slot_moves() {
    // Former Single positives, including the two independently spelled jump edges.
    const CASES: &[(&str, &str)] = &[
        (
            "fallthrough",
            "fun run(flag: Boolean) {\nval base: move () -> Unit = if (flag) (move {}) else (move {})\nval outer: move () -> Unit = move { var f: move () -> Unit = move { base() }\nfor (_ in listOf(1)) {}\nval used = f() }\nval used = outer() }",
        ),
        (
            "continue",
            "fun run(flag: Boolean) {\nval base: move () -> Unit = if (flag) (move {}) else (move {})\nval outer: move () -> Unit = move { var f: move () -> Unit = move { base() }\nfor (_ in listOf(1)) { continue }\nval used = f() }\nval used = outer() }",
        ),
        (
            "break",
            "fun run(flag: Boolean) {\nval base: move () -> Unit = if (flag) (move {}) else (move {})\nval outer: move () -> Unit = move { var f: move () -> Unit = move { base() }\nfor (_ in listOf(1)) { break }\nval used = f() }\nval used = outer() }",
        ),
    ];
    for &(edge, source) in CASES {
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("selected-thin-child-loop.ko", source, rooted);
            let facts = fixture.shared();
            let [error] = facts.diagnostics() else {
                panic!("{edge}/{rooted}: {:?}", facts.diagnostics());
            };
            assert_eq!(error.code().to_string(), "L0138");
            let primary = error.primary_span();
            assert_eq!(fixture.sources.slice(primary), Ok("base"));
            assert_eq!(primary.start(), source.find("base()").unwrap());
            let [DiagnosticDetail::Label(label)] = error.details() else {
                panic!("the original owning declaration must be identified");
            };
            assert_eq!(fixture.sources.slice(label.span()), Ok("base"));
            assert_eq!(label.span().start(), source.find("val base:").unwrap() + 4);
            assert!(facts.deferred().is_empty());
            assert!(facts.drops().is_empty());
            assert!(facts.iterations().is_empty());
            assert!(facts.value_deliveries().is_empty());
            assert!(facts.validate().is_err());
        }
    }
}

#[test]
fn exact_enclosing_owned_list_loop_contract_rejects_second_move() {
    // The parent owns xs; an ordinary invocation lends a readonly environment
    // and cannot move its physical field into the child.
    const SOURCE: &str = r#"fun read(xs: List<Int>) {}
fun run(own xs: List<Int>) {
            val outer: move () -> Unit = move {
                var f: move () -> Unit = move { read(xs) }
                for (_ in listOf(1)) {}
                val used = f()
            }
            val used = outer()
        }"#;
    assert_eq!(SOURCE.len(), 288);
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("enclosing-owned-list-original.ko", SOURCE, rooted);
        let facts = fixture.shared();
        let [error] = facts.diagnostics() else {
            panic!("{rooted}: {:?}", facts.diagnostics());
        };
        assert_eq!(error.code().to_string(), "L0138");
        assert_eq!(fixture.sources.slice(error.primary_span()), Ok("xs"));
        assert_eq!(
            error.primary_span().start(),
            SOURCE.find("read(xs) }").unwrap() + 5
        );
        let [DiagnosticDetail::Label(label)] = error.details() else {
            panic!("real owning source declaration");
        };
        assert_eq!(fixture.sources.slice(label.span()), Ok("xs"));
        assert_eq!(label.span().start(), SOURCE.find("own xs:").unwrap() + 4);
        assert!(facts.deferred().is_empty() && facts.iterations().is_empty());
        assert!(facts.drops().is_empty() && facts.value_deliveries().is_empty());
        assert!(facts.validate().is_err());
    }
}

#[test]
fn exact_factory_selected_idle_parent_rejects_second_move() {
    const SOURCE: &str = "fun make(): move () -> Unit = move {}\nfun run(flag: Boolean) {\nval base: move () -> Unit = if (flag) (move {}) else (make())\nval outer: move () -> Unit = move { var f: move () -> Unit = move { base() }\nfor (_ in listOf(1)) {}\nval used = f() }\nval used = outer() }";
    assert_eq!(SOURCE.len(), 263);
    for rooted in [false, true] {
        let fixture =
            Fixture::standard_source("factory-thin-parent-second-move.ko", SOURCE, rooted);
        let facts = fixture.shared();
        let [error] = facts.diagnostics() else {
            panic!(
                "expected only the readonly capture error, rooted={rooted}: {:?}",
                facts.diagnostics()
            );
        };
        assert_eq!(error.code().to_string(), "L0138");
        let primary = error.primary_span();
        assert_eq!(fixture.sources.slice(primary), Ok("base"));
        assert_eq!((primary.start(), primary.end()), (193, 197));
        let [DiagnosticDetail::Label(label)] = error.details() else {
            panic!(
                "expected only the actual owning declaration label: {:?}",
                error.details()
            );
        };
        assert_eq!(fixture.sources.slice(label.span()), Ok("base"));
        assert_eq!(label.span().start(), SOURCE.find("val base:").unwrap() + 4);
        assert!(facts.deferred().is_empty());
        assert!(facts.drops().is_empty());
        assert!(facts.iterations().is_empty());
        assert!(facts.value_deliveries().is_empty());
        assert!(facts.validate().is_err());
    }
}
