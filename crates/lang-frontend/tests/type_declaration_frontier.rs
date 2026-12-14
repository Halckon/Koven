//! 只完成声明语法时，不授予 borrow-return；Unit 严格链不得推进到 owned 能力。
use lang_frontend::{
    analysis::analyze_basic_unit_ownership,
    diagnostic::{Diagnostic, Severity, codes},
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    parser::parse_file,
    source::{SourceId, SourceMap},
    type_checking::{
        FinalTypeAdmissionError, check_compilation_unit_types, complete_compilation_unit_types,
        standard_environments,
    },
};

// SPEC-0966：用户源码扩展声明以 receiver 类型为 primary 报 L0176。
const CASES: &[(&str, &str)] = &[
    ("fun Int.inspect(source: Int): Int = source", "Int"),
    (
        "borrow fun List<Int>.inspect(source: Int): Int = source",
        "List<Int>",
    ),
    (
        "own fun List<Int>.inspect(source: Int): Int = source",
        "List<Int>",
    ),
    ("fun view(source: Int): Int from source = source", "from"),
];

/// 每个固定标记对应的拒绝码与消息。
fn frontier_rejection(marker: &str) -> (&'static str, &'static str) {
    match marker {
        "from" => ("L0164", "carrier producer source is not authorized"),
        _ => (
            "L0176",
            "extension declarations are only available in trusted standard sources",
        ),
    }
}

fn expected_diagnostics(sources: &SourceMap, source: SourceId, marker: &str) -> Vec<Diagnostic> {
    let text = sources.source_text(source).unwrap();
    let at = text.find(marker).unwrap();
    let (code, message) = frontier_rejection(marker);
    let diagnostic = |code: &str, message: &str, start, length| {
        Diagnostic::new(
            sources,
            Severity::Error,
            codes::catalog().unwrap().resolve(code).unwrap(),
            message,
            sources.span(source, start, start + length).unwrap(),
        )
        .unwrap()
    };
    let mut expected = vec![diagnostic(code, message, at, marker.len())];
    if marker == "from" {
        let source_at = text.find("from source").unwrap() + "from ".len();
        expected.push(diagnostic(
            "L0162",
            "carrier result and its List/View source must have the same element type",
            source_at,
            "source".len(),
        ));
    }
    expected
}

#[test]
fn single_frontier_declarations_have_an_explicit_typed_rejection_at_the_new_marker() {
    for &(text, marker) in CASES {
        let mut sources = SourceMap::new();
        let source = sources.add_source("frontier.ko", text).unwrap();
        let parsed = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
        assert!(parsed.diagnostics().is_empty());
        // Preserve the original single-source cases through an explicit rooted Unit.
        let inputs = [SourceUnitInput::new("root", "frontier.ko", source, &parsed)];
        let (environment, types) = standard_environments();
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names =
            resolve_compilation_unit_names(&sources, &inputs, &index, &environment).unwrap();
        assert!(names.diagnostics().is_empty(), "{:?}", names.diagnostics());
        let names = names.validate().unwrap();
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
        assert_eq!(
            typed.diagnostics(),
            expected_diagnostics(&sources, source, marker)
        );
        let rejection = typed
            .diagnostics()
            .iter()
            .find(|d| d.code().to_string() == frontier_rejection(marker).0)
            .expect("new declaration must not become an ordinary owned callable");
        assert_eq!(sources.slice(rejection.primary_span()).unwrap(), marker);
        assert!(
            typed
                .signatures()
                .declarations()
                .iter()
                .filter_map(|declaration| declaration.callable())
                .all(|c| c.borrow_return().is_none())
        );
    }
}

#[test]
fn unit_frontier_rejects_at_the_marker_without_publishing_borrow_return_or_ownership() {
    for &(text, marker) in CASES {
        let mut sources = SourceMap::new();
        let source = sources.add_source("frontier.ko", text).unwrap();
        let parsed = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
        assert!(parsed.diagnostics().is_empty());
        for rooted in [false, true] {
            let inputs = [if rooted {
                SourceUnitInput::new("root", "frontier.ko", source, &parsed)
            } else {
                SourceUnitInput::memory_document(source, &parsed)
            }];
            let (environment, types) = standard_environments();
            let index = index_compilation_unit(&sources, &inputs).unwrap();
            let [indexed] = index.source_units() else {
                panic!("one original source")
            };
            assert_eq!(indexed.source_id(), source);
            match (rooted, indexed.key()) {
                (false, lang_frontend::name_resolution::SourceUnitKey::MemoryDocument) => {}
                (
                    true,
                    lang_frontend::name_resolution::SourceUnitKey::Rooted { root, logical_path },
                ) => {
                    assert_eq!(root.as_str(), "root");
                    assert_eq!(logical_path.as_str(), "frontier.ko");
                }
                _ => panic!("requested entry identity"),
            }
            let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
                .unwrap()
                .validate()
                .unwrap();
            let typed = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
            assert_eq!(
                typed.diagnostics(),
                expected_diagnostics(&sources, source, marker)
            );
            let rejection = typed
                .diagnostics()
                .iter()
                .find(|d| d.code().to_string() == frontier_rejection(marker).0)
                .expect("new declaration must not become an ordinary owned callable");
            let start = text.find(marker).unwrap();
            assert_eq!(
                rejection.primary_span(),
                sources.span(source, start, start + marker.len()).unwrap()
            );
            assert_eq!(sources.slice(rejection.primary_span()).unwrap(), marker);
            assert!(
                typed
                    .signatures()
                    .declarations()
                    .iter()
                    .filter_map(|declaration| declaration.callable())
                    .all(|callable| callable.borrow_return().is_none())
            );
            let before = typed.clone();
            let mut ownership_started = false;
            let result = (|| {
                complete_compilation_unit_types(&sources, &inputs, &names, &types, &typed)?;
                ownership_started = true;
                let _ =
                    analyze_basic_unit_ownership(&sources, &inputs, &names, &types, typed.clone())
                        .expect("ownership internal failures are not source rejection");
                Ok::<(), FinalTypeAdmissionError>(())
            })();
            let Err(FinalTypeAdmissionError::Diagnostics(diagnostics)) = result else {
                panic!("frontier must fail with real final type diagnostics")
            };
            assert_eq!(diagnostics, before.diagnostics());
            assert!(
                !ownership_started,
                "final admission precedes actual ownership"
            );
            assert_eq!(typed, before, "strict failure cannot rewrite raw facts");
            let rejected = typed
                .validate()
                .expect_err("unsupported syntax must not acquire backend capability");
            assert_eq!(*rejected, before);
        }
    }
}
