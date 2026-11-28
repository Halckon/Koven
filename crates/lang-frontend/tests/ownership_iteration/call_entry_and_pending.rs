use super::*;

#[test]
fn call_entry_transports_owned_opaque_function_without_guessing_a_lambda() {
    use lang_frontend::ownership_checking::{DropPoint, IterationCleanupAction};
    // The Borrow counterpart now uses the original source through ordinary Unit
    // and checks its real view ABI in codegen. Keep the owned cleanup oracle here:
    // ADR-0034 does not support an opaque Value callable parameter in Unit SSA.
    let (sources, parsed, owned) = checked("fun run(own cb: move () -> Unit) { val used = cb() }");
    assert!(owned.diagnostics().is_empty());
    assert!(owned.deferred().is_empty());
    let call = parsed
        .ast()
        .expressions()
        .iter()
        .find_map(|(id, node)| (sources.slice(node.span()) == Ok("cb()")).then_some(id))
        .unwrap();
    let passes = owned
        .cleanup_steps()
        .iter()
        .filter_map(|(point, action)| match action {
            IterationCleanupAction::PassClosureEnvironment { callee, closure }
                if *point == DropPoint::CallEntry(call) =>
            {
                Some((*callee, *closure))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let [(callee, closure)] = passes.as_slice() else {
        panic!("one owned callee environment");
    };
    assert!(
        closure.is_none(),
        "an opaque function is not a known file lambda"
    );
    assert!(
        owned.drops().iter().any(
            |fact| fact.owner() == Some(*callee) && fact.point() == DropPoint::CallReturn(call)
        )
    );
}
