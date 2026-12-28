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
        .split_once("fn temporary_factory_callee_without_cleanup_is_rejected()")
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

#[test]
fn immediate_pointer_factory_does_not_claim_owned_capturing_temporary_retirement() {
    let original = original();
    let source = original.replace("move { n -> n + d.v }", "{ n -> n + 1 }");
    assert_ne!(original, source);
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("p/main.ko", &source, rooted);
        let owned = fixture.shared();
        assert!(owned.diagnostics().is_empty() && owned.deferred().is_empty());
        let factory =
            UnitExpressionId::new(fixture.source(0), fixture.expression(0, "make(Data(10))"));
        assert!(
            !owned
                .drops()
                .iter()
                .any(|row| row.target() == UnitDropTarget::Temporary(factory)),
            "the separate pointer factory is not a move-capture owner proof"
        );
    }
}

// An enclosing expression has its own temporary lifetime; this narrow
// factory receipt cannot authorize early retirement at the nested call.
#[test]
fn nested_factory_invocation_does_not_inherit_standalone_initializer_retirement() {
    let original = original();
    let source = original.replace(
        "val result = make(Data(10))(4)",
        "val result = make(Data(10))(4) + 1",
    );
    assert_ne!(original, source);
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("p/main.ko", &source, rooted);
        let owned = fixture.shared();
        assert!(owned.diagnostics().is_empty() && owned.deferred().is_empty());
        let id =
            |spelling| UnitExpressionId::new(fixture.source(0), fixture.expression(0, spelling));
        let factory = id("make(Data(10))");
        let invoke = id("make(Data(10))(4)");
        assert!(
            !owned
                .drops()
                .iter()
                .any(|row| row.target() == UnitDropTarget::Temporary(factory)
                    && row.point() == UnitDropPoint::CallReturn(invoke))
        );
    }
}
