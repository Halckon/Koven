use super::*;

#[test]
fn nested_known_and_opaque_capture_defers_until_full_origin_is_saved() {
    use lang_frontend::ownership_checking::OwnershipDeferredReason;

    let (_, _, owned) = checked(
        "fun read(xs: List<Int>) {}\nfun run(own cb: move () -> Unit, flags: List<Boolean>) {
            var f: move () -> Unit = move {}
            for (flag in flags) {
                val xs = listOf(1)
                var g: move () -> Unit = cb
                if (flag) { g = move { read(xs) } }
                f = move { val used = g() }
                break
            }
            val used = f()
        }",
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

#[test]
fn nested_known_and_call_result_capture_defers_until_full_origin_is_saved() {
    use lang_frontend::ownership_checking::OwnershipDeferredReason;

    let (_, _, owned) = checked(
        "fun read(xs: List<Int>) {}\nfun make(): move () -> Unit = move {}\nfun run(flags: List<Boolean>) {
            var f: move () -> Unit = move {}
            for (flag in flags) {
                val xs = listOf(1)
                val g: move () -> Unit = if (flag) (move { read(xs) }) else (make())
                val next: move () -> Unit = move { val used = g() }
                f = next
                break
            }
            val used = f()
        }",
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

#[test]
fn original_nested_replay_rejects_iteration_local_borrow_escape() {
    use lang_frontend::diagnostic::DiagnosticDetail;
    for (transfer, bytes) in [("", 199), ("continue", 207), ("break", 204)] {
        let original = "fun read(xs: List<Int>) {}\nfun run(flags: List<Boolean>) {\nvar f: move () -> Unit = move {}\nfor (_ in flags) { val xs = listOf(1)\nval g: () -> Unit = { read(xs) }\nf = move { g() }\n__TRANSFER__ }\nval used = f() }".replace("__TRANSFER__", transfer);
        assert_eq!(original.len(), bytes);
        with_iteration_unit_evidence(&original, |sources, _, _, owned| {
            let [diagnostic] = owned.diagnostics() else {
                panic!(
                    "{transfer:?}: expected only the escape: {:?}",
                    owned.diagnostics()
                );
            };
            assert_eq!(diagnostic.code().to_string(), "L0135");
            let primary = diagnostic.primary_span();
            assert_eq!((primary.start(), primary.end()), (157, 159));
            assert_eq!(sources.slice(primary), Ok("xs"));
            let [DiagnosticDetail::Label(label)] = diagnostic.details() else {
                panic!(
                    "expected the actual source declaration: {:?}",
                    diagnostic.details()
                );
            };
            assert_eq!(label.span().start(), original.find("val xs").unwrap() + 4);
            assert_eq!(sources.slice(label.span()), Ok("xs"));
            assert!(owned.deferred().is_empty());
            assert!(owned.iterations().is_empty());
            assert!(owned.drops().is_empty());
            assert!(owned.clone().validate().is_err());
        });
    }
}
