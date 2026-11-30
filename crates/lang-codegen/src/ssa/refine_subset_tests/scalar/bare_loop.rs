use crate::ssa::refine_subset_tests::route;

#[test]
fn ordinary_scalar_bare_loop_routes_without_nullable_anchor() {
    use crate::ssa::model::{Operation, TerminatorKind};

    const BODY: &str = "var i = 0; loop { i = i + 1; if (i >= limit) { break } }; return i";
    let plain = format!("fun f(limit: Int): Int {{ {BODY} }}");
    let anchored = format!("fun f(limit: Int): Int {{ val anchor: Int? = null; {BODY} }}");
    for source in [&anchored, &plain] {
        let (result, routed) = route(source);
        let program = result.expect("ordinary Unit must lower");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        assert!(
            routed,
            "the scalar-only loop does not require an unrelated anchor: {source}"
        );
        let function = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(".f.d"))
            .unwrap();
        assert!(
            function
                .instructions
                .iter()
                .any(|i| matches!(i.operation, Operation::CheckedArithmetic { .. }))
        );
        assert!(function.blocks.iter().any(|block| matches!(
            block.terminator.as_ref().map(|term| &term.kind),
            Some(TerminatorKind::Conditional { .. })
        )));
    }
    let source = format!(
        "{plain}\nfun main(): Unit {{ if (f(5) == 5 && f(0) == 1) {{ println(\"ok\") }} }}"
    );
    let output = crate::native_tests::emit_link_and_run("scalar-bare-loop.ko", &source, "main");
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"ok\n");

    let non_scalar = format!("fun f(limit: Int, text: String): Int {{ {BODY} }}");
    let (result, routed) = route(&non_scalar);
    assert!(!routed, "non-scalar signature retains Compatibility");
    crate::ssa::verify::verify_program(&result.unwrap()).unwrap();
}
