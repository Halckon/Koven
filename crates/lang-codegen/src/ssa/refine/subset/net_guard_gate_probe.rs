//! Test-only observation of actual short-circuit gates; never rerun admission.
use super::Checker;

pub(super) fn observe(
    checker: &Checker<'_, '_>,
    (signature, body_ok, accepted): (bool, bool, bool),
    [loop_ok, temporary_ok, drops_ok, family_ok]: [Option<bool>; 4],
) {
    let inputs = checker.inputs;
    if inputs.scope_span().is_some_and(|scope| {
        inputs
            .sources
            .source_text(inputs.parsed.source_id())
            .ok()
            .and_then(|text| text.get(scope.start()..scope.end()))
            .is_some_and(|text| {
                text.starts_with("private fun netUnscopedRejection(s0: UShort): String {")
                    || text.starts_with(
                        "private fun netScopedRejection(s0: UShort, scope: UInt): String {",
                    )
            })
    }) {
        eprintln!(
            "net-scalar-guard-admission scope={:?} span={:?} signature={signature} body={body_ok} loop={loop_ok:?} temporary={temporary_ok:?} drops={drops_ok:?} family={family_ok:?} nullable={} migrated={} accepted={accepted} params={:?} modes={:?} return={:?}",
            inputs.scope_span(),
            inputs.span,
            checker.nullable,
            checker.migrated,
            inputs
                .parameters
                .iter()
                .map(|&symbol| {
                    (
                        symbol,
                        checker.symbol_type(symbol),
                        inputs.owned.binding_kind(symbol),
                    )
                })
                .collect::<Vec<_>>(),
            inputs.modes,
            inputs.return_type,
        );
    }
}
