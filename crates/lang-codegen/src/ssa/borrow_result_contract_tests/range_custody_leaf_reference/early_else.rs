use super::{EARLY_LIST_HANDOFF, assert_early_handoff_ssa};

#[test]
fn ordinary_list_borrow_handoff_retires_on_the_else_edge() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;

    let source =
        EARLY_LIST_HANDOFF.replace("if (stop) { return } else 1", "if (stop) 1 else { return }");
    let unit = UnitSource::analyze("list-borrow-early-else.ko", &source)
        .expect("the mirrored early-return handoff passes frontend analysis");
    unit.assert_frontend_clean();
    let declaration = unit.declaration(
        "entry",
        lang_frontend::name_resolution::SymbolKind::Function,
    );
    let (program, entry) = unit.lower_entry(declaration).unwrap();
    crate::ssa::verify::verify_program(&program).unwrap();
    assert_early_handoff_ssa(&program, entry, false);
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let output =
        crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(&llvm, &[0, 1]);
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"borrowed\nmoved\n");
}
