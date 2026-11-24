use super::*;

#[test]
fn loop_origin_fixed_point_preserves_elvis_value_and_non_null_continuation() {
    {
        let (sources, parsed, owned) = checked(
            "fun run(flags: List<Boolean>) {
                var f: () -> Unit = {}
                val none: Nothing? = null
                for (_ in flags) { block { f = (none ?: ({ val selected = 1 })) }\nbreak }
                val used = f()
            }",
        );
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert!(
            owned.iterations()[0]
                .closure_flow()
                .exit()
                .iter()
                .flat_map(|row| row.origins())
                .any(|&id| sources
                    .slice(parsed.ast().expressions().get(id).unwrap().span())
                    .unwrap()
                    .contains("selected")),
            "Elvis delivers its selected lambda to the binding"
        );
    }
    for (operand, continues) in [("maybe", true), ("none", false)] {
        let (sources, parsed, owned) = checked(&format!(
            "fun run(flags: List<Boolean>, maybe: Int?) {{
                var f: () -> Unit = {{}}
                val none: Nothing? = null
                for (_ in flags) {{
                    val observed = {operand} ?: return
                    block {{ f = ({{ val selected = 1 }}) }}
                }}
                val used = f()
            }}"
        ));
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        let flow = owned.iterations()[0].closure_flow();
        for rows in [flow.header(), flow.exit()] {
            assert_eq!(
                rows.iter().flat_map(|row| row.origins()).any(|&id| sources
                    .slice(parsed.ast().expressions().get(id).unwrap().span())
                    .unwrap()
                    .contains("selected")),
                continues,
                "only the nullable non-null path bypasses the returning RHS"
            );
        }
    }
}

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
