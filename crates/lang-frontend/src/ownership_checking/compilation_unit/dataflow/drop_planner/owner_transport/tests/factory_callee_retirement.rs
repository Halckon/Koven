//! The actual normal pending-owner removal and actual early-return drop are
//! separate cleanup points, not computed-callee or named-holder receipts.
use super::*;
use crate::ownership_checking::{
    UnitCallableOrigin, UnitDropPoint, UnitDropTarget, UnitLoweringFacts,
};

const OLD: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../lang-codegen/src/ssa/refine_closure_tests/callable_control.rs"
));

fn original() -> String {
    let source = OLD
        .split_once("fn returned_factory_callee_is_invoked_and_retired_once()")
        .unwrap()
        .1
        .split_once("let source = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    format!("package p\n{source}")
}

#[test]
fn direct_owned_factory_callee_retires_actual_temporary_on_normal_and_argument_return() {
    let original = original();
    let early = original
        .split_once("fun main(): Unit")
        .unwrap()
        .0
        .to_string()
        + "fun run(flag: Boolean): Unit { val result = make(Data(10))(if (flag) { return } else { 4 }); if (result == 14) { println(\"ok\") } }\nfun main(): Unit { run(true); run(false) }";
    for rooted in [false, true] {
        for (source, interrupted) in [(&original, false), (&early, true)] {
            let fixture = Fixture::standard_source("p/main.ko", source, rooted);
            let owned = fixture.shared();
            assert!(owned.diagnostics().is_empty() && owned.deferred().is_empty());
            let id = |spelling| {
                UnitExpressionId::new(fixture.source(0), fixture.expression(0, spelling))
            };
            let factory = id("make(Data(10))");
            let input = id("Data(10)");
            let call = id(if interrupted {
                "make(Data(10))(if (flag) { return } else { 4 })"
            } else {
                "make(Data(10))(4)"
            });
            assert_eq!(
                owned.callable_origin(factory).map(|fact| fact.origin()),
                Some(UnitCallableOrigin::FactoryResult(factory))
            );
            assert_eq!(owned.call_may_dispatch(call), Some(true));
            assert!(owned.call_site_was_entered(factory) && owned.call_site_was_entered(call));
            let rows = owned
                .drops()
                .iter()
                .filter(|row| row.target() == UnitDropTarget::Temporary(factory))
                .collect::<Vec<_>>();
            let span = fixture.parsed[0]
                .ast()
                .expressions()
                .get(factory.expression())
                .unwrap()
                .span();
            assert!(
                rows.iter()
                    .all(|row| row.value_origin() == span && !row.is_conditional_temporary())
            );
            let mut expected = vec![UnitDropPoint::CallReturn(call)];
            if interrupted {
                expected.push(UnitDropPoint::ControlTransfer(id("return")));
            }
            assert_eq!(
                rows.len(),
                expected.len(),
                "actual factory retirements {rows:?}"
            );
            for point in expected {
                assert_eq!(
                    rows.iter().filter(|row| row.point() == point).count(),
                    1,
                    "exact actual retirement at {point:?}"
                );
            }
            assert!(
                !owned
                    .drops()
                    .iter()
                    .any(|row| row.target() == UnitDropTarget::Temporary(input)),
                "factory's delivered constructor must not be dropped by caller"
            );
            assert!(
                owned.computed_callee_cleanup(call).is_none()
                    && owned.named_callable_cleanup(call).is_none()
            );
        }
    }
}

/// SPEC-1562: the callee temporary is held for exactly its own invocation, whatever the
/// returned callable captures and whatever expression surrounds the call.
#[test]
fn every_returned_callee_retires_at_its_own_invocation() {
    let original = original();
    for (from, to, factory, call) in [
        // A captureless result is still an owned callable value.
        (
            "move { n -> n + d.v }",
            "{ n -> n + 1 }",
            "make(Data(10))",
            "make(Data(10))(4)",
        ),
        (
            "val result = make(Data(10))(4)",
            "val result = make(Data(10))(4) + 1",
            "make(Data(10))",
            "make(Data(10))(4)",
        ),
        // The authored callee, parentheses included, names the temporary.
        (
            "val result = make(Data(10))(4)",
            "val result = (make(Data(10)))(4)",
            "(make(Data(10)))",
            "(make(Data(10)))(4)",
        ),
        (
            "fun main(): Unit { val result = make(Data(10))(4)",
            "class Maker(val k: Int) { fun make(own d: Data): (Int) -> Int = move { n -> n + d.v } }\nfun main(): Unit { val result = Maker(1).make(Data(10))(4)",
            "Maker(1).make(Data(10))",
            "Maker(1).make(Data(10))(4)",
        ),
    ] {
        let source = original.replace(from, to);
        assert_ne!(original, source);
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("p/main.ko", &source, rooted);
            let owned = fixture.shared();
            assert!(owned.diagnostics().is_empty() && owned.deferred().is_empty());
            let id = |spelling| {
                UnitExpressionId::new(fixture.source(0), fixture.expression(0, spelling))
            };
            let points = owned
                .drops()
                .iter()
                .filter(|row| row.target() == UnitDropTarget::Temporary(id(factory)))
                .map(|row| row.point())
                .collect::<Vec<_>>();
            assert_eq!(points, [UnitDropPoint::CallReturn(id(call))], "{to}");
        }
    }
}
