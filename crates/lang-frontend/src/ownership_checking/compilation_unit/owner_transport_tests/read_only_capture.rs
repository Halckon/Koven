//! Keep old direct move-out rejection separate from legal observation equality.
use super::Fixture;
use crate::diagnostic::DiagnosticDetail;

pub(in crate::ownership_checking::compilation_unit) fn clone_capture_return(
    original: &str,
) -> String {
    let mut expected = Vec::new();
    for symbol in [
        "a",
        "b",
        "seed",
        "text",
        "first",
        "second",
        "input",
        "sibling_text",
    ] {
        let fragment = format!("move {{ {symbol} }}");
        expected.extend(
            original
                .match_indices(&fragment)
                .map(|(offset, _)| (offset + "move { ".len(), symbol)),
        );
    }
    expected.extend(
        original
            .match_indices("move { n; a }")
            .map(|(offset, _)| (offset + "move { n; ".len(), "a")),
    );
    expected.sort_unstable();
    if expected.is_empty() {
        return original.to_owned();
    }

    assert_capture_move_out(original, &expected);

    // Keep the same capture, result type, closure framing, and surrounding
    // branch sequencing; copy through a real shared String receiver instead.
    let mut legal = original.to_owned();
    for (start, symbol) in expected.into_iter().rev() {
        legal.insert_str(start + symbol.len(), ".clone()");
    }
    legal
}

pub(super) fn assert_capture_move_out(original: &str, expected: &[(usize, &str)]) {
    // Exact original source must be rejected before an observation comparison.
    let fixture = Fixture::new(&[("root.ko", original)]);
    let refused = fixture.shared();
    let mut actual = Vec::new();
    for diagnostic in refused.diagnostics() {
        let span = diagnostic.primary_span();
        assert_eq!(diagnostic.code().to_string(), "L0133", "{original}");
        assert_eq!(
            diagnostic.message(),
            "cannot move a value out of a read-only closure environment",
        );
        assert_eq!(span.source_id(), fixture.parsed[0].source_id());
        actual.push((span.start(), fixture.sources.slice(span).unwrap()));
        assert!(diagnostic.details().iter().any(|detail| matches!(
            detail,
            DiagnosticDetail::Label(label)
                if label.message() == "this binding is owned by the closure, not by this invocation"
                    && label.span().source_id() == span.source_id()
                    && label.span().start() < span.start()
        )));
    }
    actual.sort_unstable();
    assert_eq!(
        actual.as_slice(),
        expected,
        "exact old move-out occurrences: {original}"
    );
    assert!(refused.value_deliveries().is_empty());
    assert!(refused.drops().is_empty());
    assert!(refused.validate().is_err());
}
