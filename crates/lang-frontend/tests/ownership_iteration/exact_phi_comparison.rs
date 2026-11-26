//! Capture-input coverage for older phi fixtures. The Single slot/edge oracles remain.
use super::*;
use lang_frontend::ownership_checking::{
    ClosureCaptureEffect, ClosureCaptureMode, UnitClosureCaptureSource, UnitDropTarget,
};

#[test]
fn original_phi_cases_keep_their_actual_capture_inputs() {
    let cases = [
("choice-held-through-loop", "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean, flags: List<Boolean>) {
            var f: () -> Unit = if (flag) ({ read(xs) }) else ({ read(ys) })
            for (_ in flags) { val invoked = f() }
            val used = f()
        }", &[("xs", ClosureCaptureMode::Shared, ClosureCaptureEffect::Borrow), ("ys", ClosureCaptureMode::Shared, ClosureCaptureEffect::Borrow)][..]),
("borrowed-outer-element", "fun read(xs: List<Int>) {}\nfun run(xs: List<List<Int>>, flags: List<Boolean>) {
            for (n in xs) {
                var f: () -> Unit = {}
                for (_ in flags) { f = ({ read(n) }) }
                val used = f()
            }
        }", &[("n", ClosureCaptureMode::Shared, ClosureCaptureEffect::Borrow)][..]),
("distinct-concrete-slots", "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, flag: Boolean, flags: List<Boolean>) {
            var f: move () -> Unit = if (flag) (move { read(xs) }) else (move { read(xs) })
            for (_ in flags) { val marker = 1 }
            val used = f()
        }", &[("xs", ClosureCaptureMode::Owned, ClosureCaptureEffect::Move), ("xs", ClosureCaptureMode::Owned, ClosureCaptureEffect::Move)][..])
    ];
    for (label, original, expected) in cases {
        with_iteration_unit_evidence(original, |sources, _parsed, unit, owned| {
            assert!(
                owned.diagnostics().is_empty(),
                "{label}: {:?}",
                owned.diagnostics()
            );
            assert!(
                owned.deferred().is_empty(),
                "{label}: {:?}",
                owned.deferred()
            );
            assert!(owned.clone().validate().is_ok(), "{label}");
            let captures = owned.captures();
            assert_eq!(captures.len(), expected.len(), "{label}");
            for (capture, &(spelling, mode, effect)) in captures.iter().zip(expected) {
                assert_eq!(sources.slice(capture.reference_span()), Ok(spelling));
                assert_eq!(capture.mode(), mode);
                assert_eq!(capture.effect(), effect);
                assert!(
                    matches!(capture.source(), UnitClosureCaptureSource::Symbol(root) if root.source_unit() == unit)
                );
            }
            if let [first, second] = captures {
                assert_ne!(
                    first.lambda(),
                    second.lambda(),
                    "distinct formations must not collapse"
                );
                if label == "distinct-concrete-slots" {
                    assert_eq!(first.source(), second.source());
                } else {
                    assert_ne!(first.source(), second.source());
                }
            } else if label == "borrowed-outer-element" {
                let UnitClosureCaptureSource::Symbol(root) = captures[0].source() else {
                    unreachable!("checked above");
                };
                assert!(
                    !owned
                        .drops()
                        .iter()
                        .any(|row| row.target() == UnitDropTarget::Named(root)),
                    "a borrowed outer element must not acquire its own drop"
                );
            }
        });
    }
}
