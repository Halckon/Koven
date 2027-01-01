//! Bounded normal Shared call ends for a caller-owned MoveOnly Result.
use super::*;
use lang_frontend::analysis::{UnitNameSnapshot, UnitSourceDescriptor, analyze_unit_names};

fn observe_with_real_result(
    source: &str,
    root: &str,
) -> (UnitNameSnapshot, CompilationUnitOwnership) {
    const RESULT_PATH: &str = "koven/core/result.ko";
    let mut sources = SourceMap::new();
    let source = sources.add_source("n08.ko", source).unwrap();
    let result = sources
        .add_source(
            "koven-std/koven/core/result.ko",
            include_str!("../../../lang-std/koven/core/result.ko"),
        )
        .unwrap();
    let user = UnitSourceDescriptor::new(root, "n08.ko", source);
    let (mut environment, types) = standard_environments();
    environment
        .authorize_builtin_source(&sources, result)
        .unwrap();
    let unit = analyze_unit_names(
        sources,
        vec![
            user,
            UnitSourceDescriptor::new("koven-std", RESULT_PATH, result),
        ],
        environment,
    )
    .unwrap();
    assert!(
        unit.names().diagnostics().is_empty(),
        "{:?}",
        unit.names().diagnostics()
    );
    let names = unit
        .validated_names()
        .expect("validated names with the real Result");
    let inputs = unit.inputs();
    let typed = check_compilation_unit_types(unit.sources(), &inputs, names, &types).unwrap();
    assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    complete_compilation_unit_types(unit.sources(), &inputs, names, &types, &typed).unwrap();
    let typed = typed.validate().unwrap();
    let owned =
        check_compilation_unit_ownership(unit.sources(), &inputs, names, &types, &typed).unwrap();
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
    owned.clone().validate().unwrap();
    (unit, owned)
}

#[test]
fn owned_result_temporary_loan_end_requires_completed_positional_scalar_literals() {
    for (arguments, admitted) in [
        ("true, 7", true),
        ("true, 3 + 4", false),
        ("fail = true, code = 7", false),
    ] {
        let producer = format!("make({arguments})");
        let source = format!(
            r#"class Failure(val code: Int)
fun make(fail: Boolean, code: Int): Result<Unit, Failure> {{
    if (fail) {{ return Err(Failure(code)) }}
    return Ok(println("ok"))
}}
fun show(outcome: Result<Unit, Failure>): Unit {{}}
fun run(): Unit {{ show({producer}) }}"#
        );
        // Result is a real additional rooted source; MemoryDocument does not
        // admit it. These are both supported rooted layouts, not CLI launches.
        for root in ["single", "src"] {
            let (snapshot, unit) = observe_with_real_result(&source, root);
            let sources = snapshot.sources();
            let matching: Vec<_> = unit
                .loans()
                .iter()
                .filter(|loan| {
                    loan.kind() == LoanKind::Shared
                        && loan.target() == &UnitLoanTarget::Temporary(loan.argument())
                        && sources.slice(loan.begin_span()).ok() == Some(producer.as_str())
                })
                .collect();
            let [loan] = matching.as_slice() else {
                panic!("one actual Shared temporary loan for {producer}: {matching:?}");
            };
            assert!(unit.call_argument_completed(loan.argument()), "{producer}");
            assert_eq!(
                unit.call_may_dispatch(loan.call()),
                Some(true),
                "{producer}"
            );
            let point = UnitDropPoint::CallReturn(loan.call());
            let ends: Vec<_> = unit
                .direct_call_loan_ends()
                .iter()
                .filter(|end| end.point() == point)
                .collect();
            if admitted {
                let [end] = ends.as_slice() else {
                    panic!("one ordinary loan end before the Result drop: {ends:?}");
                };
                assert_eq!(end.loan(), *loan);
                assert_eq!(end.preceding_drops(), 0);
                assert_eq!(end.preceding_call_loan_ends(), 0);
                let drops: Vec<_> = unit
                    .drops()
                    .iter()
                    .filter(|drop| drop.point() == point)
                    .collect();
                let [drop] = drops.as_slice() else {
                    panic!("one Result drop after its Shared loan end: {drops:?}");
                };
                assert_eq!(drop.target(), UnitDropTarget::Temporary(loan.argument()));
                assert_eq!(drop.value_origin(), loan.begin_span());
                assert!(!drop.is_conditional_temporary());
            } else {
                assert!(ends.is_empty(), "{producer}: {ends:?}");
            }
        }
    }
}

#[test]
fn scalar_string_result_temporary_receipts_keep_exact_loan_and_drop() {
    for (success, payload, supported) in [
        ("Int", "code", true),
        ("Boolean", "fail", true),
        ("String", r#""good""#, false),
    ] {
        for (arguments, admitted) in [
            ("true, 7", true),
            ("false, -7", true),
            ("true, 3 + 4", false),
            ("true, -(3 + 4)", false),
            ("fail = true, code = 7", false),
            ("true, effect()", false),
        ] {
            let producer = format!("make({arguments})");
            let consumer = format!("show({producer})");
            let text = format!(
                r#"fun effect(): Int {{
    println("side")
    return 7
}}
fun make(fail: Boolean, code: Int): Result<{success}, String> {{
    if (fail) {{ return Err("bad") }}
    return Ok({payload})
}}
fun show(outcome: Result<{success}, String>): Unit {{}}
fun run(): Unit {{ {consumer} }}"#
            );
            for root in ["single", "src"] {
                let (snapshot, unit) = observe_with_real_result(&text, root);
                let sources = snapshot.sources();
                let matching: Vec<_> = unit
                    .loans()
                    .iter()
                    .filter(|loan| sources.slice(loan.end_span()).ok() == Some(consumer.as_str()))
                    .collect();
                let [loan] = matching.as_slice() else {
                    panic!("{root} {success} {consumer}: one source-qualified loan {matching:?}");
                };
                assert_eq!(loan.kind(), LoanKind::Shared);
                assert_eq!(loan.target(), &UnitLoanTarget::Temporary(loan.argument()));
                assert_eq!(sources.slice(loan.begin_span()), Ok(producer.as_str()));
                assert!(unit.call_argument_completed(loan.argument()));
                assert_eq!(unit.call_may_dispatch(loan.call()), Some(true));
                assert_eq!(unit.call_may_dispatch(loan.argument()), Some(true));
                let point = UnitDropPoint::CallReturn(loan.call());
                let ends: Vec<_> = unit
                    .direct_call_loan_ends()
                    .iter()
                    .filter(|end| end.point() == point || end.loan() == *loan)
                    .collect();
                let drops: Vec<_> = unit
                    .drops()
                    .iter()
                    .filter(|drop| drop.point() == point)
                    .collect();
                let [drop] = drops.as_slice() else {
                    panic!("{root} {success} {consumer}: one actual Result drop {drops:?}");
                };
                assert_eq!(drop.target(), UnitDropTarget::Temporary(loan.argument()));
                assert_eq!(drop.value_origin(), loan.begin_span());
                assert!(!drop.is_conditional_temporary());
                if admitted && supported {
                    let [end] = ends.as_slice() else {
                        panic!("{root} {success} {consumer}: one actual call end {ends:?}");
                    };
                    assert_eq!(end.loan(), *loan);
                    assert_eq!(end.point(), point);
                    assert_eq!(end.preceding_drops(), 0);
                    assert_eq!(end.preceding_call_loan_ends(), 0);
                } else {
                    assert!(ends.is_empty(), "{root} {success} {consumer}: {ends:?}");
                }
            }
        }
    }
}

#[path = "result_temporary_borrow/concat_prefix_receipt.rs"]
mod concat_prefix_receipt;

#[test]
fn scalar_string_named_singleton_requires_actual_borrow_formal_and_bare_positive_int() {
    for (formal, producer, consumer, admitted) in [
        ("x", "make(x = 5)", "show(make(x = 5))", true),
        ("number", "make(number = 5)", "show(make(number = 5))", true),
        ("x", "make(x = 3 + 2)", "show(make(x = 3 + 2))", false),
        ("x", "make(x = -5)", "show(make(x = -5))", false),
        ("x", "make(x = 0)", "show(make(x = 0))", false),
        ("x", "make(x = 5)", "show(outcome = make(x = 5))", false),
        ("x", "make(x = effect())", "show(make(x = effect()))", false),
    ] {
        let text = format!(
            r#"fun effect(): Int {{ return 5 }}
fun make({formal}: Int): Result<Int, String> {{
    if ({formal} < 0) {{ return Err("bad") }}
    return Ok({formal})
}}
fun show(outcome: Result<Int, String>): Unit {{}}
fun run(): Unit {{ {consumer} }}"#
        );
        for root in ["single", "src"] {
            let (snapshot, unit) = observe_with_real_result(&text, root);
            let sources = snapshot.sources();
            let matching: Vec<_> = unit
                .loans()
                .iter()
                .filter(|loan| {
                    sources.slice(loan.end_span()) == Ok(consumer)
                        && sources.slice(loan.begin_span()) == Ok(producer)
                })
                .collect();
            let [loan] = matching.as_slice() else {
                panic!("{root} {consumer}: one actual Shared temporary loan {matching:?}");
            };
            assert_eq!(loan.kind(), LoanKind::Shared);
            assert_eq!(loan.target(), &UnitLoanTarget::Temporary(loan.argument()));
            assert!(unit.call_argument_completed(loan.argument()));
            assert_eq!(unit.call_may_dispatch(loan.argument()), Some(true));
            let point = UnitDropPoint::CallReturn(loan.call());
            let ends: Vec<_> = unit
                .direct_call_loan_ends()
                .iter()
                .filter(|end| end.point() == point || end.loan() == *loan)
                .collect();
            let drops: Vec<_> = unit
                .drops()
                .iter()
                .filter(|drop| drop.point() == point)
                .collect();
            let [drop] = drops.as_slice() else {
                panic!("{root} {consumer}: one actual temporary drop {drops:?}");
            };
            assert_eq!(drop.target(), UnitDropTarget::Temporary(loan.argument()));
            assert_eq!(drop.value_origin(), loan.begin_span());
            assert!(!drop.is_conditional_temporary());
            if admitted {
                let [end] = ends.as_slice() else {
                    panic!("{root} {consumer}: expected actual call end {ends:?}");
                };
                assert_eq!(end.loan(), *loan);
                assert_eq!(end.point(), point);
                assert_eq!(end.preceding_drops(), 0);
                assert_eq!(end.preceding_call_loan_ends(), 0);
            } else {
                assert!(ends.is_empty(), "{root} {consumer}: {ends:?}");
            }
        }
    }
}

#[test]
fn scalar_string_wrong_named_singleton_remains_a_type_error() {
    const TEXT: &str = r#"fun make(x: Int): Result<Int, String> { return Ok(x) }
fun show(outcome: Result<Int, String>): Unit {}
fun run(): Unit { show(make(wrong = 5)) }"#;
    for root in ["single", "src"] {
        let mut sources = SourceMap::new();
        let source = sources.add_source("n08.ko", TEXT).unwrap();
        let result = sources
            .add_source(
                "koven-std/koven/core/result.ko",
                include_str!("../../../lang-std/koven/core/result.ko"),
            )
            .unwrap();
        let (mut environment, types) = standard_environments();
        environment
            .authorize_builtin_source(&sources, result)
            .unwrap();
        let unit = analyze_unit_names(
            sources,
            vec![
                UnitSourceDescriptor::new(root, "n08.ko", source),
                UnitSourceDescriptor::new("koven-std", "koven/core/result.ko", result),
            ],
            environment,
        )
        .unwrap();
        let names = unit
            .validated_names()
            .expect("valid names, wrong named actual is a type error");
        let typed =
            check_compilation_unit_types(unit.sources(), &unit.inputs(), names, &types).unwrap();
        assert!(
            !typed.diagnostics().is_empty(),
            "{root} wrong named actual accepted"
        );
        assert!(
            typed.validate().is_err(),
            "{root} invalid type product escaped"
        );
    }
}
