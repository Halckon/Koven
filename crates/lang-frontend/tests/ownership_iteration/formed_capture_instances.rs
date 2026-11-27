use super::*;

#[test]
fn nested_phi_instance_path_uses_original_capture_position() {
    use lang_frontend::ownership_checking::{
        DropPoint, DropTarget, IterationCleanupAction as Action, IterationPhiBoundary,
        IterationPhiIncomingKind,
    };

    let (sources, parsed, owned) = checked(
        "fun read(xs: List<Int>) {}\nfun run(flags: List<Int>) {
            var f: move () -> Unit = move {}
            for (_ in flags) {
                val marker = 1
                val xs = listOf(1)
                val g: () -> Unit = { read(xs) }
                f = move { val keep = marker\nval ignored = g() }
            }
            val used = f()
        }",
    );
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
    let plan = &owned.iterations()[0];
    let body = plan
        .closure_phi_incomings()
        .iter()
        .find(|incoming| incoming.kind() == IterationPhiIncomingKind::Fallthrough)
        .unwrap();
    let environment = body
        .bindings()
        .iter()
        .flat_map(|binding| binding.origins())
        .flat_map(|origin| origin.environments())
        .find(|environment| {
            environment
                .sources()
                .iter()
                .any(|source| !source.captured().is_empty())
        })
        .unwrap();
    assert!(environment.capture_path().is_empty());
    let nested = environment
        .sources()
        .iter()
        .flat_map(|source| source.captured())
        .flat_map(|origin| origin.environments())
        .next()
        .unwrap();
    assert_eq!(nested.instance_root(), environment.owner());
    assert_eq!(
        nested.capture_path(),
        &[1],
        "marker occupies capture position zero"
    );
    assert_eq!(nested.sources()[0].transport_value(), None);
    let (read_address, read_slot) = nested.sources()[0]
        .transport_read()
        .expect("nested phi source reads a formed environment slot");
    assert_eq!(Some(read_slot), nested.sources()[0].source_capture_slot());
    let read_address = owned
        .cleanup_conditions()
        .instance_address(read_address)
        .unwrap();
    assert_eq!(read_address.root(), nested.instance_root());
    assert_eq!(read_address.capture_path(), nested.capture_path());
    let exit = plan
        .closure_phis()
        .iter()
        .find(|phi| phi.boundary() == IterationPhiBoundary::Exit)
        .unwrap();
    let final_call = parsed
        .ast()
        .expressions()
        .iter()
        .find_map(|(id, node)| (sources.slice(node.span()).unwrap() == "f()").then_some(id))
        .unwrap();
    let addressed_ends = owned
        .cleanup_steps()
        .iter()
        .filter_map(|(point, action)| match action {
            Action::EndCaptureLoan {
                instance_address,
                capture_slot,
                ..
            } if *point == DropPoint::CallReturn(final_call) => {
                Some((*instance_address, *capture_slot))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(addressed_ends.len(), 1);
    let address = owned
        .cleanup_conditions()
        .instance_address(addressed_ends[0].0)
        .unwrap();
    assert_eq!(address.root(), exit.owner());
    assert_eq!(address.capture_path(), &[1]);
    let (last_loan_address, last_loan_slot) = owned
        .cleanup_steps()
        .iter()
        .find_map(|(point, action)| match action {
            Action::TestLastCaptureLoan {
                instance_address,
                capture_slot,
                ..
            } if *point == DropPoint::CallReturn(final_call) => {
                Some((*instance_address, *capture_slot))
            }
            _ => None,
        })
        .unwrap();
    assert_eq!((last_loan_address, Some(last_loan_slot)), addressed_ends[0]);
    assert_eq!(
        owned
            .cleanup_conditions()
            .capture_slot_value(last_loan_slot)
            .unwrap()
            .position(),
        0
    );
    let retained_drop = owned
        .drops()
        .iter()
        .find(|fact| {
            fact.point() == DropPoint::CallReturn(final_call)
                && matches!(fact.target(), DropTarget::RetainedSource(_))
        })
        .unwrap();
    assert_eq!(retained_drop.instance_address(), Some(last_loan_address));
    assert_eq!(retained_drop.capture_slot(), Some(last_loan_slot));
    let captured_drop = owned
        .cleanup_steps()
        .iter()
        .find_map(|(point, action)| match action {
            Action::Drop(fact)
                if *point == DropPoint::CallReturn(final_call)
                    && matches!(fact.target(), DropTarget::Captured { owner, .. } if owner == exit.owner()) =>
            {
                Some(*fact)
            }
            _ => None,
        })
        .unwrap();
    let parent = owned
        .cleanup_conditions()
        .instance_address(captured_drop.instance_address().unwrap())
        .unwrap();
    assert_eq!(parent.root(), exit.owner());
    assert!(parent.capture_path().is_empty());
    assert_eq!(
        owned
            .cleanup_conditions()
            .capture_slot_value(captured_drop.capture_slot().unwrap())
            .unwrap()
            .position(),
        1
    );
}
