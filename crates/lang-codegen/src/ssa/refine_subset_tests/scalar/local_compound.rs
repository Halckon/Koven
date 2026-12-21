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
fn inout_scalar_compound_assignment_routes_through_refine_for_int_and_float() {
    use crate::ssa::model::Operation;

    let int_source = r#"
fun f(inout x: Int, delta: Int): Unit {
    x += delta
    x *= 2
    x -= 3
    x /= 2
    x %= 5
}
"#;
    let (result, routed) = route(int_source);
    let program = result.expect("inout Int compound assignment must lower");
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    assert!(routed, "inout Int compound assignment must route to Refine");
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
        5
    );

    let float_source = r#"
fun f(inout x: Double, factor: Double): Unit {
    x += 1.5
    x *= factor
    x -= 0.5
    x /= 2.0
}
"#;
    let (result, routed) = route(float_source);
    let program = result.expect("inout Double compound assignment must lower");
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    assert!(
        routed,
        "inout Double compound assignment must route to Refine"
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
            .filter(|i| matches!(i.operation, Operation::FloatArithmetic { .. }))
            .count(),
        4
    );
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
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"ok\n");
}

#[test]
fn container_element_compound_assignment_routes_floats_and_inout_arrays() {
    use crate::ssa::model::Operation;

    let cases = [
        (
            r#"
fun f(inout xs: Array<Int>, i: Int): Unit {
    xs[i] += 2
    xs[i] *= 3
}
"#,
            false,
            2,
        ),
        (
            r#"
fun f(inout xs: Array<Double>, i: Int): Unit {
    xs[i] += 1.5
    xs[i] /= 2.0
}
"#,
            true,
            2,
        ),
        (
            r#"
fun f(): Float {
    var xs = mutableListOf<Float>(1.0f, 2.0f)
    xs[1] *= 3.0f
    xs[1] -= 1.0f
    return xs[1]
}
"#,
            true,
            2,
        ),
    ];
    for (source, is_float, expected) in cases {
        let (result, routed) = route(source);
        let program = result.expect("container element compound assignment must lower");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        assert!(routed, "expected Refine routing for:\n{source}");
        let function = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(".f.d"))
            .unwrap();
        let count = function
            .instructions
            .iter()
            .filter(|i| {
                if is_float {
                    matches!(i.operation, Operation::FloatArithmetic { .. })
                } else {
                    matches!(i.operation, Operation::CheckedArithmetic { .. })
                }
            })
            .count();
        assert_eq!(
            count, expected,
            "unexpected arithmetic count for:\n{source}"
        );
    }
}

#[test]
fn field_compound_assignment_routes_class_value_class_and_nested_fields() {
    use crate::ssa::model::Operation;

    let cases = [
        (
            r#"
class Counter(var n: Int, var scale: Double) {
    inout fun step(delta: Int): Unit {
        n += delta
        this.n *= 2
    }
}
fun f(inout c: Counter, delta: Int): Unit {
    c.step(delta)
    c.n -= 1
}
"#,
            "step",
            false,
            2,
        ),
        (
            r#"
class Counter(var n: Int, var scale: Double)
class Holder(var inner: Counter)
fun f(inout h: Holder): Unit {
    h.inner.scale += 1.5
    h.inner.scale /= 2.0
}
"#,
            ".f.d",
            true,
            2,
        ),
        (
            r#"
value class Vec2(var x: Double, var y: Double) {
    inout fun bump(dx: Double): Unit {
        x += dx
        this.y *= 2.0
    }
}
fun f(): Double {
    var v = Vec2(1.0, 2.0)
    v.bump(3.0)
    return v.x + v.y
}
"#,
            "bump",
            true,
            2,
        ),
    ];
    for (source, fn_needle, is_float, expected) in cases {
        let (result, routed) = route(source);
        let program = result.expect("field compound assignment must lower");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        assert!(routed, "expected Refine routing for:\n{source}");
        let function = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(fn_needle))
            .unwrap_or_else(|| panic!("missing function containing `{fn_needle}`"));
        let count = function
            .instructions
            .iter()
            .filter(|i| {
                if is_float {
                    matches!(i.operation, Operation::FloatArithmetic { .. })
                } else {
                    matches!(i.operation, Operation::CheckedArithmetic { .. })
                }
            })
            .count();
        assert_eq!(
            count, expected,
            "unexpected arithmetic count for:\n{source}"
        );
    }
}

#[test]
fn value_class_local_and_inout_parameter_field_compound_assignment() {
    for source in [
        r#"
value class Point(var x: Int)
fun bump(inout p: Point): Unit {
    p.x += 1
}
fun f(): Unit {
    var p = Point(4)
    p.x += 2
    bump(&p)
    if (p.x == 7) { println("ok") }
}
"#,
        r#"
class C(var n: Int)
fun bump(inout c: C): Unit {
    (c.n) += 1
}
fun f(): Unit {
    var c = C(4)
    (c.n) += 2
    bump(&c)
    if (c.n == 7) { println("ok") }
}
"#,
    ] {
        let (result, routed) = route(source);
        let program = result.expect("compound assignment must lower");
        assert!(routed, "expected Refine routing for:\n{source}");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
    }
}

#[test]
fn compound_assignment_with_diverging_rhs_routes_through_refine() {
    for source in [
        "fun f(inout x: Int): Unit { x += error(\"stop\") }\n",
        "class C(var n: Int)\nfun f(inout c: C): Unit { c.n += error(\"stop\") }\n",
        "fun f(inout a: Array<Int>): Unit { a[0] += error(\"stop\") }\n",
    ] {
        let (result, routed) = route(source);
        let program = result.expect("diverging compound RHS must lower");
        assert!(routed, "expected Refine routing for:\n{source}");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
    }
}
