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
