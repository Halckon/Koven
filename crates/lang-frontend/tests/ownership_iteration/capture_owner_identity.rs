use super::*;

#[test]
fn loop_carried_hidden_sources_keep_separate_cleanup_for_prior_and_current_environments() {
    use lang_frontend::ownership_checking::DropPoint;
    let (sources, parsed, owned) = checked(
        "fun read(xs: List<Int>) {}\nfun run(flags: List<Boolean>) {
            var f: () -> Unit = {}
            var g: () -> Unit = {}
            for (_ in flags) {
                val prior = f
                val xs = listOf(1)
                block { g = prior }
                block { f = ({ read(xs) }) }
            }
            val first = g()
            val second = f()
        }",
    );
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    let mut owners = Vec::new();
    for call in ["g()", "f()"] {
        let released = owned.drops().iter().filter(|fact|
            sources.slice(fact.value_origin()).unwrap() == "xs"
            && matches!(fact.point(), DropPoint::CallReturn(id)
                if sources.slice(parsed.ast().expressions().get(id).unwrap().span()).unwrap() == call))
            .collect::<Vec<_>>();
        assert!(
            !released.is_empty(),
            "{call}: hidden source must survive its lexical scope until the corresponding environment is released"
        );
        assert!(
            released.iter().all(|fact| fact.condition().is_some()),
            "zero iterations have no hidden source"
        );
        owners.push(
            released
                .iter()
                .map(|fact| fact.owner().expect("transported source owner"))
                .collect::<std::collections::BTreeSet<_>>(),
        );
    }
    assert!(
        owners[0].is_disjoint(&owners[1]),
        "the same local definition creates different live source instances in prior and current environments"
    );
}
