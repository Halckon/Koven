use super::*;

#[test]
fn loop_origin_fixed_point_keeps_while_condition_effects_on_exhaustion() {
    let (sources, parsed, owned) = checked(
        "fun run(flags: List<Boolean>, flag: Boolean) {
            var f: () -> Unit = {}
            while (if (flag) { block { f = ({ val selected = 1 }) }\nfalse } else false) { return }
            for (_ in flags) { val invoked = f() }
            val used = f()
        }",
    );
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    assert_eq!(owned.iterations().len(), 1);
    assert!(
        owned.iterations()[0]
            .closure_flow()
            .header()
            .iter()
            .flat_map(|row| row.origins())
            .any(|&id| sources
                .slice(parsed.ast().expressions().get(id).unwrap().span())
                .unwrap()
                .contains("selected")),
        "while has no backedge; the following loop receives the condition's completed state, not the entry header"
    );
}
