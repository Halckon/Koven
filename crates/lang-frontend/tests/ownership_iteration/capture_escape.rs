use super::checked;

#[test]
fn nested_iteration_capture_cleanup_keeps_the_selected_branch_guard() {
    use lang_frontend::ownership_checking::{
        ClosureCaptureMode, DropPoint, IterationCleanupAction as Action,
    };
    let (sources, parsed, owned) = checked(
        "fun read(n: Int) {}\nfun run(xs: List<Int>, flag: Boolean) { for (n in xs) {\nvar g: () -> Unit = {}\nif (flag) { g = ({ read(n) }) } else { g = ({}) }\nval f: move () -> Unit = move { g() }\nval used = f()\nbreak } }",
    );
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    let source = owned
        .captures()
        .iter()
        .find(|capture| capture.mode() == ClosureCaptureMode::Shared)
        .unwrap()
        .source();
    let call = parsed
        .ast()
        .expressions()
        .iter()
        .find_map(|(id, node)| (sources.slice(node.span()).unwrap() == "f()").then_some(id))
        .unwrap();
    let endings = owned
        .cleanup_steps()
        .iter()
        .filter_map(|(point, action)| match action {
            Action::EndCaptureLoan {
                source: actual,
                condition,
                ..
            } if *point == DropPoint::CallReturn(call) && *actual == source => Some(*condition),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(endings.len(), 1, "{endings:?}");
    assert!(
        endings[0].is_some(),
        "the unselected closure has no element loan"
    );
}
