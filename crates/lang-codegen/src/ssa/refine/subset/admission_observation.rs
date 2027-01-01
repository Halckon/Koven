//! Private test-only forwarding of the already visited ordinary admission gates.
use super::Checker;

pub(super) fn report(
    checker: &Checker<'_, '_>,
    (signature, body_ok, accepted): (bool, bool, bool),
    gates: [Option<bool>; 4],
) {
    super::trim_gate_probe::report(checker, signature, body_ok, gates, accepted);
    super::net_guard_gate_probe::observe(checker, (signature, body_ok, accepted), gates);
    super::super::route_gate_trace::subset(
        checker.inputs.span,
        (signature, body_ok, accepted),
        gates,
    );
    super::super::n09_scalar_probe::subset(checker.inputs, (signature, body_ok, accepted), gates);
}

pub(super) fn x03_statement(
    checker: &Checker<'_, '_>,
    statement: lang_frontend::ast::StatementId,
    admitted: bool,
) {
    let point = checker
        .inputs
        .parsed
        .ast()
        .statements()
        .get(statement)
        .ok()
        .map(|node| node.span());
    super::super::route_gate_trace::x03_stage(
        checker.inputs.span,
        point,
        "block-statement",
        admitted,
    );
}
