use crate::ssa::{integer_range_value_tests::collect_sources, verify::verify_program};

#[test]
fn copyable_discard_underscore_locals_pass_refine_subset() {
    let sources = [
        r#"fun entry(): Unit { val xs = listOf(10, 20); val _ = xs[0] }"#,
        r#"enum class E { A, B }
fun entry(): Unit { val _ = E.A }"#,
        r#"enum class P { Ok(v: Int), Err }
fun entry(): Unit { val _ = P.Ok(42) }"#,
        r#"value class V(val x: Int)
fun entry(): Unit { val _ = V(9) }"#,
    ]
    .map(str::to_owned);
    let outcomes = collect_sources(&sources);
    assert_eq!(outcomes.len(), sources.len() * 2);
    for (index, result) in outcomes.into_iter().enumerate() {
        let program = result
            .unwrap_or_else(|error| panic!("case={} unit={}: {error}", index / 2, index % 2 == 1));
        verify_program(&program).unwrap_or_else(|error| {
            panic!(
                "case={} unit={} verify: {error:?}",
                index / 2,
                index % 2 == 1
            )
        });
    }
}

#[test]
fn move_only_discard_underscore_locals_lower_and_verify() {
    let sources = [
        r#"fun entry(): Unit { val _ = "hello" }"#,
        r#"class G { deinit() { println("d") } }
fun entry(): Unit { val _ = G() }"#,
        r#"fun entry(): Unit { val _ = listOf(1, 2, 3) }"#,
        r#"class H(val x: Int)
fun entry(): Unit { val h = H(1); val _ = h }"#,
        r#"fun make(): String = "hi"
fun entry(): Unit { val _ = make() }"#,
    ]
    .map(str::to_owned);
    let outcomes = collect_sources(&sources);
    assert_eq!(outcomes.len(), sources.len() * 2);
    for (index, result) in outcomes.into_iter().enumerate() {
        let program = result
            .unwrap_or_else(|error| panic!("case={} unit={}: {error}", index / 2, index % 2 == 1));
        verify_program(&program).unwrap_or_else(|error| {
            panic!(
                "case={} unit={} verify: {error:?}",
                index / 2,
                index % 2 == 1
            )
        });
    }
}

#[test]
fn copyable_underscore_locals_can_be_read_after_binding() {
    let sources = [
        r#"fun entry(): Unit { val _ = 42; val x = _ + 1; println("${x}") }"#,
        r#"fun entry(): Unit { val _ = 42; val x = _; println("${x}") }"#,
        r#"fun entry(): Unit { val _ = true; if (_) { println("t") } }"#,
        r#"enum class E { A }
fun entry(): Unit { val _ = E.A; val x: E = _; println("ok") }"#,
        r#"fun entry(): Unit { val _ = 42; println("${_}") }"#,
        r#"fun entry(): Unit { var _ = 42; println("${_}") }"#,
    ]
    .map(str::to_owned);
    let outcomes = collect_sources(&sources);
    assert_eq!(outcomes.len(), sources.len() * 2);
    for (index, result) in outcomes.into_iter().enumerate() {
        let program = result
            .unwrap_or_else(|error| panic!("case={} unit={}: {error}", index / 2, index % 2 == 1));
        verify_program(&program).unwrap_or_else(|error| {
            panic!(
                "case={} unit={} verify: {error:?}",
                index / 2,
                index % 2 == 1
            )
        });
    }
}

#[test]
fn closure_and_callable_ref_underscore_locals_lower_and_verify() {
    let sources = [
        r#"fun entry(): Unit { val _ = { -> 1 }; println("ok") }"#,
        r#"fun entry(): Unit { val _: () -> Int = { -> 1 }; println("ok") }"#,
        r#"fun entry(): Unit { val _ = { -> 1 }; println("${_()}") }"#,
        r#"fun entry(): Unit { val a = 1; val _ = { -> a }; println("ok") }"#,
        r#"fun f(): Int = 9
fun entry(): Unit { val _ = ::f; println("${_()}") }"#,
    ]
    .map(str::to_owned);
    let outcomes = collect_sources(&sources);
    assert_eq!(outcomes.len(), sources.len() * 2);
    for (index, result) in outcomes.into_iter().enumerate() {
        let program = result
            .unwrap_or_else(|error| panic!("case={} unit={}: {error}", index / 2, index % 2 == 1));
        verify_program(&program).unwrap_or_else(|error| {
            panic!(
                "case={} unit={} verify: {error:?}",
                index / 2,
                index % 2 == 1
            )
        });
    }
}

#[test]
fn underscore_matches_ordinary_name_for_nullable_and_elvis_and_deinit() {
    let pairs = [
        (
            r#"class Holder(val value: Int)
fun entry(): Unit { val x: Holder? = Holder(42); if (x == null) { println("null") } else { println("ok") } }"#,
            r#"class Holder(val value: Int)
fun entry(): Unit { val _: Holder? = Holder(42); if (_ == null) { println("null") } else { println("ok") } }"#,
        ),
        (
            r#"fun entry(): Unit { val x: Int? = 41; val y = x ?: 2; println("${y}") }"#,
            r#"fun entry(): Unit { val _: Int? = 41; val y = _ ?: 2; println("${y}") }"#,
        ),
        (
            r#"class Guard { deinit() { println("d") } }
fun entry(): Unit { val g = Guard(); println("after") }"#,
            r#"class Guard { deinit() { println("d") } }
fun entry(): Unit { val _ = Guard(); println("after") }"#,
        ),
    ];
    for (case_index, (ordinary, underscore)) in pairs.into_iter().enumerate() {
        let outcomes = collect_sources(&[ordinary.to_owned(), underscore.to_owned()]);
        assert_eq!(outcomes.len(), 4);
        for (unit, (ord_res, und_res)) in [
            (false, (&outcomes[0], &outcomes[2])),
            (true, (&outcomes[1], &outcomes[3])),
        ] {
            let ord = ord_res
                .as_ref()
                .unwrap_or_else(|e| panic!("case={case_index} unit={unit} ordinary: {e}"));
            let und = und_res
                .as_ref()
                .unwrap_or_else(|e| panic!("case={case_index} unit={unit} underscore: {e}"));
            verify_program(ord).unwrap();
            verify_program(und).unwrap();
            let ord_llvm = crate::llvm::render_verified_program(ord).unwrap();
            let und_llvm = crate::llvm::render_verified_program(und).unwrap();
            assert_eq!(
                ord_llvm.matches("@koven.").count(),
                und_llvm.matches("@koven.").count(),
                "case={case_index} unit={unit}: koven function/call count mismatch"
            );
            assert_eq!(
                ord_llvm.matches("call ").count(),
                und_llvm.matches("call ").count(),
                "case={case_index} unit={unit}: call instruction count mismatch"
            );
        }
    }
}
