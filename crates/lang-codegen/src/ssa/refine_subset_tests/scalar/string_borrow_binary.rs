use crate::ssa::refine_subset_tests::route;

#[test]
fn ordinary_borrow_string_binary_returns_do_not_need_an_anchor() {
    use crate::ssa::model::{EntityId, Operation};

    for (parameters, binary, result, expected_borrows) in [
        ("a: String, b: String", "((a)) == (b)", "Boolean", 2),
        ("a: String, b: String", "(a) != ((b))", "Boolean", 2),
        ("text: String", r#"(text) + "!""#, "String", 1),
        ("text: String", r#"">" + (text)"#, "String", 1),
    ] {
        let plain = format!("fun f({parameters}): {result} = {binary}");
        let anchored =
            format!("fun f({parameters}): {result} {{ val anchor: Int? = null; return {binary} }}");
        for source in [&anchored, &plain] {
            let (lowered, routed) = route(source);
            let program = lowered.expect("ordinary Unit lowers");
            crate::ssa::verify::verify_program(&program).unwrap();
            crate::llvm::render_verified_program(&program).unwrap();
            assert!(
                routed,
                "closed borrowed String binary must refine: {source}"
            );
            let f = program.modules[0]
                .functions
                .iter()
                .find(|f| f.name.contains(".f.d"))
                .unwrap();
            let parameters = &f.block(f.entry_block().unwrap()).unwrap().parameters;
            let operations: Vec<_> = f
                .instructions
                .iter()
                .filter_map(|i| match i.operation {
                    Operation::StringConcat { left, right }
                    | Operation::StringEqual { left, right } => Some([left, right]),
                    _ => None,
                })
                .collect();
            let [operands] = operations.as_slice() else {
                panic!("one actual String operation")
            };
            assert_eq!(parameters.len(), expected_borrows);
            assert!(
                parameters
                    .iter()
                    .all(|p| matches!(p, EntityId::Loan(_)) && operands.contains(p))
            );
            assert!(!f.instructions.iter().any(|i| matches!(
                i.operation,
                Operation::BorrowBegin { .. }
                    | Operation::BorrowEnd { .. }
                    | Operation::StringClone { .. }
            )));
        }
    }
}
