use super::*;

#[test]
fn concrete_capture_uses_a_mutable_name_only_with_unique_proven_initializer() {
    let text = RECURSIVE_OWNED_CAPTURE.replace("val base:", "var base:");
    for rooted in [false, true] {
        assert_recursive_owned_capture(&text, rooted);
        for independent_use in ["val beforehand = base()", "base = move {}"] {
            let negative =
                text.replace("val outer:", &format!("{independent_use}\n    val outer:"));
            let unit = if rooted {
                UnitSource::analyze_rooted("recursive-capture-boundary.ko", &negative)
            } else {
                UnitSource::analyze("recursive-capture-boundary.ko", &negative)
            }
            .unwrap();
            unit.assert_frontend_clean();
            let error = unit
                .lower_entry(unit.declaration("run", SymbolKind::Function))
                .err()
                .expect("a second use must not certify a unique reaching initializer");
            assert_eq!(error.kind, crate::ssa::LoweringErrorKind::UnsupportedNode);
            assert_eq!(
                error.span.and_then(|span| unit.sources().slice(span).ok()),
                Some("base")
            );
        }
    }
}
