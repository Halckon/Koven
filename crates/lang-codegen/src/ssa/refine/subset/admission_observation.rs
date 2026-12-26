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
