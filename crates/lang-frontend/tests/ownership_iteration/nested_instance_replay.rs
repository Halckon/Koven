use super::*;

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
