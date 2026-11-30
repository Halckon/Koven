use super::lower_project;

#[test]
fn concrete_owned_generic_identity_refines_without_nullable_anchor() {
    use crate::ssa::model::{EntityId, Operation, TerminatorKind};

    let body = "class Node {}
fun <T> pass(own value: T): T = value";
    let anchored = "class Node {}
fun <T> pass(own value: T): T { val anchor: Int? = null; return value }";
    let caller = "fun main(): Unit { val result = pass<Node>(Node()); println(\"done\") }";
    for (source, reverse) in [(anchored, false), (body, false), (body, true)] {
        let (program, entry, routes) = lower_project(source, caller, reverse);
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        let pass = program.modules[0]
            .functions
            .iter()
            .find(|function| function.name.contains(".pass."))
            .expect("reachable concrete instance");
        assert!(routes.contains(&pass.name), "{source}: {routes:?}");
        let block = pass.block(pass.entry_block().unwrap()).unwrap();
        let [EntityId::Value(param)] = block.parameters.as_slice() else {
            panic!("one actual owned input");
        };
        assert!(pass.blocks.iter().any(|block| matches!(
            block.terminator.as_ref().map(|term| &term.kind),
            Some(TerminatorKind::Return { values }) if values.as_slice() == [*param]
        )));
        assert!(
            !pass
                .instructions
                .iter()
                .any(|instruction| matches!(instruction.operation, Operation::Drop { .. }))
        );
    }
    let source = format!("{body}\n{caller}");
    let output = crate::native_tests::emit_link_and_run("owned-generic-direct.ko", &source, "main");
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"done\n");
}
