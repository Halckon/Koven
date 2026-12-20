//! 独立构建前端快照。取得完整观测后的差异与无法取得观测的错误分开返回。
use crate::host;
use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_basic_unit_ownership, analyze_unit_names},
    diagnostic::{DiagnosticDetail, Severity},
    source::{SourceId, SourceMap, Span as SourceSpan},
    type_checking::{check_compilation_unit_types, standard_environments},
};
use lang_frontend_kernel::input::Span;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Comparison {
    Match,
    Different(String),
}

pub(crate) fn compare_diagnostics<P: Into<Option<Span>>>(
    text: &str,
    expected: impl ExactSizeIterator<Item = (&'static str, Span, Span, P)>,
) -> Result<Comparison, String> {
    let mut sources = SourceMap::new();
    let id = sources
        .add_source("baseline.ko", text)
        .map_err(host::message)?;
    compare_unit_diagnostics(
        sources,
        vec![UnitSourceDescriptor::memory_document(id)],
        id,
        expected,
    )
}

pub(crate) fn compare_unit_diagnostics<P: Into<Option<Span>>>(
    sources: SourceMap,
    descriptors: Vec<UnitSourceDescriptor>,
    id: SourceId,
    expected: impl ExactSizeIterator<Item = (&'static str, Span, Span, P)>,
) -> Result<Comparison, String> {
    let (names, types) = standard_environments();
    let snapshot = analyze_unit_names(sources, descriptors, names).map_err(host::message)?;
    for file in snapshot.parsed_files() {
        if !file.diagnostics().is_empty() {
            return Err(format!("syntax diagnostics: {:?}", file.diagnostics()));
        }
    }
    if !snapshot.names().diagnostics().is_empty() {
        return Err(format!(
            "name diagnostics: {:?}",
            snapshot.names().diagnostics()
        ));
    }
    let names = snapshot.validated_names().ok_or("names did not validate")?;
    let inputs = snapshot.inputs();
    let typed = check_compilation_unit_types(snapshot.sources(), &inputs, names, &types)
        .map_err(host::message)?;
    if !typed.diagnostics().is_empty() {
        return Err(format!("type diagnostics: {:?}", typed.diagnostics()));
    }
    let (_, owned) =
        analyze_basic_unit_ownership(snapshot.sources(), &inputs, names, &types, typed)
            .map_err(host::message)?
            .into_result()
            .map_err(|_| "incomplete basic Phase 2 facts")?;

    compare_observed(owned, id, expected)
}

/// 调用方已经取得同轮所有权结果时，保留其诊断原序和全部标签。
pub(crate) fn compare_observed<P: Into<Option<Span>>>(
    owned: lang_frontend::ownership_checking::CompilationUnitOwnership,
    id: SourceId,
    expected: impl ExactSizeIterator<Item = (&'static str, Span, Span, P)>,
) -> Result<Comparison, String> {
    let location = |span: SourceSpan| (span.source_id(), host::bytes(span));
    let actual = owned.diagnostics();
    let count = actual.len();
    if count == 0 {
        owned
            .validate()
            .map_err(|_| "incomplete ownership facts without diagnostics")?;
        return Ok(if expected.len() == 0 {
            Comparison::Match
        } else {
            Comparison::Different(format!(
                "frontend accepted, kernel reported {} errors",
                expected.len()
            ))
        });
    }
    if count != expected.len() {
        return Ok(Comparison::Different(format!(
            "frontend reported {count} diagnostics, kernel reported {}",
            expected.len()
        )));
    }
    for (index, (diagnostic, (code, primary, origin, parameter))) in
        actual.iter().zip(expected).enumerate()
    {
        let message = match code {
            "L0131" => "value was moved here",
            "L0132" => "non-Copyable component declared here",
            "L0134" => "immutable binding declared here",
            "L0135" => "conflicting loan starts here",
            _ => return Err(format!("unexpected kernel diagnostic {code}")),
        };
        let labels: Vec<_> = diagnostic
            .details()
            .iter()
            .filter_map(|detail| match detail {
                DiagnosticDetail::Label(label) => Some((label.message(), location(label.span()))),
                _ => None,
            })
            .collect();
        let mut wanted = vec![(message, (id, origin))];
        if let Some(span) = parameter.into() {
            wanted.push(("selected parameter declared here", (id, span)));
        }
        if diagnostic.severity() != Severity::Error
            || diagnostic.code().to_string() != code
            || location(diagnostic.primary_span()) != (id, primary)
            || labels != wanted
        {
            return Ok(Comparison::Different(format!(
                "diagnostic {}: frontend {diagnostic:?}, kernel {code} {:?} {wanted:?}",
                index + 1,
                (id, primary)
            )));
        }
    }
    Ok(Comparison::Match)
}
