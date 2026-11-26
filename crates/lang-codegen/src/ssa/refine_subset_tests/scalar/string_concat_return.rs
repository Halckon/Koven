use crate::ssa::refine_subset_tests::route;

#[test]
fn ordinary_literal_string_concat_refines_without_a_route_anchor() {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations, unit_source::UnitSource,
        },
        ssa::model::Operation,
    };
    use lang_frontend::name_resolution::SymbolKind;

    const EXPRESSION: &str = r#""前\0" + "后""#;
    let plain = format!("fun f(): String = {EXPRESSION}");
    let anchored = format!("fun f(): String {{ val anchor: Int? = null; return {EXPRESSION} }}");
    for source in [&anchored, &plain] {
        let (result, routed) = route(source);
        let program = result.expect("ordinary Unit lowers");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        assert!(
            routed,
            "literal String concatenation must not require an anchor: {source}"
        );
        let f = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(".f.d"))
            .unwrap();
        assert_eq!(
            f.instructions
                .iter()
                .filter(|i| matches!(i.operation, Operation::StringConcat { .. }))
                .count(),
            1
        );
    }
    let source = format!("{plain}\nfun entry(): Unit {{ println(f()) }}");
    let unit = UnitSource::analyze("literal-concat-native.ko", &source).unwrap();
    let (program, entry) = unit
        .lower_entry(unit.declaration("entry", SymbolKind::Function))
        .unwrap();
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    assert_success(&run_counted_allocations(&llvm, 1), "前\0后\n".as_bytes());

    let (result, routed) =
        route(r#"fun f(text: String, own suffix: String): String = text + suffix"#);
    assert!(
        !routed,
        "mixed borrowed/owned operand stays outside this migration"
    );
    crate::ssa::verify::verify_program(&result.unwrap()).unwrap();
}
