use super::*;

#[test]
fn loop_phi_defers_known_or_opaque_leaf_enclosing_capture() {
    use lang_frontend::ownership_checking::OwnershipDeferredReason;

    let (_, _, owned) = checked(
        "fun make(): move () -> Unit = move {}\nfun run(flag: Boolean) {\nval base: move () -> Unit = if (flag) (move {}) else (make())\nval outer: move () -> Unit = move { var f: move () -> Unit = move { base() }\nfor (_ in listOf(1)) {}\nval used = f() }\nval used = outer() }",
    );
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    assert_eq!(owned.deferred().len(), 1, "{:?}", owned.deferred());
    assert_eq!(
        owned.deferred()[0].reason(),
        OwnershipDeferredReason::AmbiguousClosureInstanceTransport
    );
    assert!(owned.iterations().is_empty());
    assert!(owned.cleanup_steps().is_empty());
    assert!(owned.drops().is_empty());
    assert!(owned.loan_ends().is_empty());
}
