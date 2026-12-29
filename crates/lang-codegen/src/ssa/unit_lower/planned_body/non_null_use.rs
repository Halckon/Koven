use super::*;

/// Index original typed narrowed uses for both ordinary and experimental body routes.
pub(in crate::ssa::unit_lower) fn non_null_use_spans(
    typed: &CompilationUnitTypes,
    parsed_by_source: &[&ParsedFile],
) -> Result<BTreeMap<(UnitSymbolId, usize), Span>, LoweringError> {
    let mut non_null_use_spans = BTreeMap::new();
    for fact in typed.non_null_uses() {
        let expression = fact.expression();
        let root = fact.symbol();
        if expression.source_unit() == root.source_unit() {
            let span = parsed_by_source
                .get(expression.source_unit().index())
                .and_then(|parsed| parsed.ast().expressions().get(expression.expression()).ok())
                .ok_or(LoweringError {
                    kind: LoweringErrorKind::MissingFact,
                    span: None,
                })?
                .span();
            non_null_use_spans.insert((root, span.start()), span);
        }
    }

    Ok(non_null_use_spans)
}
