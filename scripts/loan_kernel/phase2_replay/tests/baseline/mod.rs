//! 只对整份文件的预期诊断都已知的样例，独立调用本次检出的前端。
use crate::host;
use koven_offline_kernel::input::Span;
use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_basic_unit_ownership, analyze_unit_names},
    diagnostic::{DiagnosticDetail, Severity},
    source::{SourceMap, Span as SourceSpan},
    type_checking::{check_compilation_unit_types, standard_environments},
};

pub(super) fn assert_diagnostics(
    text: &str,
    expected: impl ExactSizeIterator<Item = (&'static str, Span, Span, Span)>,
) {
    // 单独建立快照，避免把对照侧的所有权事实用作离线输入。
    let mut sources = SourceMap::new();
    let id = sources.add_source("baseline.ko", text).unwrap();
    let (names, types) = standard_environments();
    let snapshot = analyze_unit_names(
        sources,
        vec![UnitSourceDescriptor::memory_document(id)],
        names,
    )
    .unwrap();
    assert!(snapshot.parsed_files()[0].diagnostics().is_empty());
    assert!(snapshot.names().diagnostics().is_empty());
    let names = snapshot.validated_names().unwrap();
    let inputs = snapshot.inputs();
    let typed = check_compilation_unit_types(snapshot.sources(), &inputs, names, &types).unwrap();
    assert!(typed.diagnostics().is_empty());
    let (_, owned) =
        analyze_basic_unit_ownership(snapshot.sources(), &inputs, names, &types, typed)
            .unwrap()
            .into_result()
            .unwrap();

    let bytes = |span: SourceSpan| {
        assert_eq!(span.source_id(), id);
        host::bytes(span)
    };
    let actual = owned.diagnostics();
    assert_eq!(actual.len(), expected.len(), "{text}\n{actual:?}");
    for (diagnostic, (code, primary, origin, parameter)) in actual.iter().zip(expected) {
        assert_eq!(diagnostic.severity(), Severity::Error);
        assert_eq!(diagnostic.code().to_string(), code);
        assert_eq!(bytes(diagnostic.primary_span()), primary);
        let message = match code {
            "L0131" => "value was moved here",
            "L0132" => "non-Copyable component declared here",
            "L0135" => "conflicting loan starts here",
            code => panic!("unexpected ownership diagnostic {code}"),
        };
        let labels: Vec<_> = diagnostic
            .details()
            .iter()
            .filter_map(|detail| match detail {
                DiagnosticDetail::Label(label) => Some((label.message(), bytes(label.span()))),
                _ => None,
            })
            .collect();
        assert_eq!(
            labels,
            [
                (message, origin),
                ("selected parameter declared here", parameter)
            ]
        );
    }
    if actual.is_empty() {
        owned
            .validate()
            .expect("无诊断的正例还须具备完整的所有权事实");
    }
}
