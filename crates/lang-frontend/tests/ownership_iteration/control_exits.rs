use super::*;

#[test]
fn iteration_ownership_facts_are_deterministic_across_analyses() {
    let text = "fun read(xs: List<Int>) {}\nfun run(flags: List<Boolean>, gate: Boolean) {
        var f: () -> Unit = {}
        for (_ in flags) {
            val xs = listOf(1)
            if (gate) {
                f = ({ read(xs) })
                continue
            }
            f = ({ read(xs) })
            break
        }
        val used = f()
    }";
    let mut sources = SourceMap::new();
    let source = sources.add_source("iteration.ko", text).unwrap();
    let parsed = parser_test_assertions::parse_file_twice(&sources, source, "iteration ownership");
    assert!(
        parsed.diagnostics().is_empty(),
        "{:?}",
        parsed.diagnostics()
    );
    let (names, types) = standard_environments();
    let names = resolve_names(&sources, &parsed, &names).unwrap();
    let typed = check_types(&sources, &parsed, &names, &types).unwrap();
    assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    let first = check_ownership(&sources, &parsed, &names, &typed).unwrap();
    let second = check_ownership(&sources, &parsed, &names, &typed).unwrap();
    assert!(first.diagnostics().is_empty(), "{:?}", first.diagnostics());
    assert_eq!(first.iterations().len(), 1);
    assert!(!first.iterations()[0].closure_phi_incomings().is_empty());
    assert_eq!(first.iterations(), second.iterations());
    assert_eq!(first.cleanup_conditions(), second.cleanup_conditions());
    assert_eq!(first.cleanup_steps(), second.cleanup_steps());
    assert_eq!(first.drops(), second.drops());
    assert_eq!(first.loan_ends(), second.loan_ends());
    assert_eq!(first.loans(), second.loans());
    assert_eq!(first.captures(), second.captures());
}
