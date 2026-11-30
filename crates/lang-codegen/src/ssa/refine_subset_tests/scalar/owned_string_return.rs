use crate::ssa::refine_subset_tests::route;

#[test]
fn ordinary_owned_string_identity_does_not_need_a_route_anchor() {
    use crate::ssa::model::{EntityId, Operation, TerminatorKind};

    for source in [
        "fun f(own text: String): String { val anchor: Int? = null; return text }",
        "fun f(own text: String): String = text",
    ] {
        let (result, routed) = route(source);
        let program = result.expect("ordinary Unit lowers");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        assert!(
            routed,
            "own String return must refine without an unrelated trigger: {source}"
        );
        let function = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(".f.d"))
            .unwrap();
        let [EntityId::Value(owner)] = function
            .block(function.entry_block().unwrap())
            .unwrap()
            .parameters
            .as_slice()
        else {
            panic!("one original String owner")
        };
        assert!(function.blocks.iter().any(|block| matches!(
            block.terminator.as_ref().map(|term| &term.kind),
            Some(TerminatorKind::Return { values }) if values.as_slice() == [*owner]
        )));
        assert!(function.instructions.iter().all(|inst| !matches!(
            inst.operation,
            Operation::Drop { .. } | Operation::StringClone { .. }
        )));
    }

    let (result, routed) = route("fun f(own text: String): Int = 7");
    assert!(!routed, "ignoring an owned String is not forwarding it");
    crate::ssa::verify::verify_program(&result.unwrap()).unwrap();
}
