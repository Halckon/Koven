use crate::ssa::refine_subset_tests::route;

#[test]
fn ordinary_local_compound_assignment_does_not_require_a_refine_anchor() {
    use crate::ssa::model::Operation;

    const BODY: &str = "var i = initial; i += 1; return i";
    let plain = format!("fun f(initial: Int): Int {{ {BODY} }}");
    let anchored = format!("fun f(initial: Int): Int {{ val anchor: Int? = null; {BODY} }}");
    for source in [&anchored, &plain] {
        let (result, routed) = route(source);
        let program = result.expect("ordinary Unit must lower");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        assert!(
            routed,
            "local compound assignment must not require an anchor: {source}"
        );
        let function = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(".f.d"))
            .unwrap();
        assert_eq!(
            function
                .instructions
                .iter()
                .filter(|i| matches!(i.operation, Operation::CheckedArithmetic { .. }))
                .count(),
            1
        );
    }
    let source = format!(
        "{plain}\nfun main(): Unit {{ if (f(4) == 5 && f(-1) == 0) {{ println(\"ok\") }} }}"
    );
    let output =
        crate::native_tests::emit_link_and_run("local-compound-refine.ko", &source, "main");
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"ok\n");

    let non_scalar = format!("fun f(initial: Int, text: String): Int {{ {BODY} }}");
    let (result, routed) = route(&non_scalar);
    assert!(!routed, "non-scalar signature retains Compatibility");
    crate::ssa::verify::verify_program(&result.unwrap()).unwrap();
}

#[test]
fn inout_integer_compound_assignment_reads_computes_and_mutates_the_loan() {
    use crate::ssa::model::Operation;

    let source = r#"
fun f(inout x: Int, delta: Int): Unit {
    x += delta
    x *= 2
    x -= 3
    x /= 2
    x %= 5
}
fun bumpLong(inout y: Long, delta: Long): Unit {
    y += delta
    y *= 2L
}
fun main(): Unit {
    var a = 4
    f(&a, 3)
    var b = 3L
    bumpLong(&b, 2L)
    if (a == 0 && b == 10L) {
        println("ok")
    }
}
"#;
    let (result, routed) = route(source);
    let program = result.expect("inout compound assignment must lower");
    assert!(
        routed,
        "inout compound assignment must route through refine"
    );
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let f = program.modules[0]
        .functions
        .iter()
        .find(|f| f.name.contains(".f.d"))
        .unwrap();
    assert_eq!(
        f.instructions
            .iter()
            .filter(|i| matches!(i.operation, Operation::LoanMutate { .. }))
            .count(),
        5
    );
    let output = crate::native_tests::emit_link_and_run("inout-compound-refine.ko", source, "main");
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"ok\n");
}

#[test]
fn inout_floating_compound_assignment_reads_computes_and_mutates_the_loan() {
    use crate::ssa::model::Operation;

    let source = r#"
fun f(inout x: Double, delta: Double): Unit {
    x += delta
    x *= 2.0
    x -= 1.0
    x /= 2.0
    x %= 3.0
}
fun bumpFloat(inout y: Float, delta: Float): Unit {
    y += delta
    y *= 2.0f
}
fun main(): Unit {
    var a = 2.0
    f(&a, 1.5)
    var b = 1.5f
    bumpFloat(&b, 0.5f)
    if (a == 0.0 && b == 4.0f) {
        println("ok")
    }
}
"#;
    let (result, routed) = route(source);
    let program = result.expect("inout floating compound assignment must lower");
    assert!(
        routed,
        "inout floating compound assignment must route through refine"
    );
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let f = program.modules[0]
        .functions
        .iter()
        .find(|f| f.name.contains(".f.d"))
        .unwrap();
    assert_eq!(
        f.instructions
            .iter()
            .filter(|i| matches!(i.operation, Operation::LoanMutate { .. }))
            .count(),
        5
    );
    let output =
        crate::native_tests::emit_link_and_run("inout-float-compound-refine.ko", source, "main");
    crate::native_tests::boxed_enum_tests::assert_success(
        &output, b"ok
",
    );
}
