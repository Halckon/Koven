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

#[test]
fn pending_owned_closure_drops_slots_only_before_value_delivery() {
    use lang_frontend::ownership_checking::{DropPoint, DropTarget};
    let (sources, parsed, owned) = checked(
        "fun read(xs: List<Int>) {}\nfun invoke(own f: move () -> Unit, n: Int) { val used = f() }\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean, early: Boolean) { val used = invoke(if (flag) (move { read(xs) }) else (move { read(ys) }), if (early) return else 0) }",
    );
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    let transfer = parsed
        .ast()
        .expressions()
        .iter()
        .find_map(|(id, node)| (sources.slice(node.span()).unwrap() == "return").then_some(id))
        .unwrap();
    let slots = owned
        .drops()
        .iter()
        .filter(|fact| matches!(fact.target(), DropTarget::Captured { .. }))
        .collect::<Vec<_>>();
    assert_eq!(
        slots.len(),
        2,
        "callee owns slots after successful delivery: {slots:?}"
    );
    for slot in slots {
        assert_eq!(slot.point(), DropPoint::ControlTransfer(transfer));
        assert!(
            slot.condition().is_some(),
            "only the selected environment has this slot"
        );
        let at_exit = owned
            .drops()
            .iter()
            .filter(|fact| fact.point() == slot.point())
            .collect::<Vec<_>>();
        let slot_index = at_exit.iter().position(|fact| *fact == slot).unwrap();
        assert!(
            at_exit[slot_index + 1..]
                .iter()
                .any(|fact| matches!(fact.target(), DropTarget::Temporary(_))),
            "environment must outlive its slots"
        );
    }
}
