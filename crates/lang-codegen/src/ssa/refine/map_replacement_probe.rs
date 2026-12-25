//! Private, source-bound diagnostics of the original dynamic Map replacement.
//! Never forces a route, re-runs a predicate, builds a model, or changes a decision.
use super::RefineInputs;

pub(in crate::ssa) fn original(inputs: &RefineInputs<'_>) -> bool {
    inputs.scope_span().is_some_and(|span| {
        span.source_id() == inputs.parsed.source_id()
            && inputs.sources.slice(span).is_ok_and(|source| {
                source.contains("fun run(source: Map<String,String>, flag: Boolean)")
                    && source.contains("for ((key,value) in source)")
                    && source.contains("var saved: () -> Unit = { read(key) }; saved = ({ read(value) }); if (flag) { break }; saved()")
            })
    })
}
