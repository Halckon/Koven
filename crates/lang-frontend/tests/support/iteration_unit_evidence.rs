use super::unit_ownership_evidence;
use lang_frontend::type_checking::standard_environments;

pub(super) fn with_iteration_unit_evidence(
    text: &str,
    mut check: impl FnMut(
        &lang_frontend::source::SourceMap,
        &lang_frontend::parser::ParsedFile,
        lang_frontend::name_resolution::SourceUnitId,
        &lang_frontend::ownership_checking::CompilationUnitOwnership,
    ),
) {
    for rooted in [false, true] {
        let (sources, parsed, owned, names, _) = unit_ownership_evidence::checked_with_evidence(
            text,
            "iteration.ko",
            rooted,
            standard_environments(),
        );
        let [source] = names.names().index().source_units() else {
            panic!("one source");
        };
        assert_eq!(source.source_id(), parsed.source_id());
        check(&sources, &parsed, source.id(), &owned);
    }
}
