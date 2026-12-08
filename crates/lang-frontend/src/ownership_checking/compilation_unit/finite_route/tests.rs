//! A real missing planner mirror must produce the ordinary rejected product.
use super::*;
use crate::{
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    parser::parse_file,
    source::SourceMap,
    type_checking::{check_compilation_unit_types, standard_environments},
};

#[test]
fn rejected_finite_partition_is_exactly_the_ordinary_diagnostic_only_product() {
    let text = "fun read(xs: List<Int>) {}
fun run(own xs: List<Int>, own ys: List<Int>, flags: List<Boolean>) {
            var f: () -> Unit = {}
            for (flag in flags) { f = if (flag) ({ read(xs) }) else ({ read(ys) }) }
            val used = f()
        }";
    assert_eq!(text.len(), 253);
    for rooted in [false, true] {
        let mut sources = SourceMap::new();
        let file = sources.add_source("finite-rejected.ko", text).unwrap();
        let parsed = parse_file(&sources, &lex(&sources, file).unwrap()).unwrap();
        let inputs = [if rooted {
            SourceUnitInput::new("src", "finite-rejected.ko", file, &parsed)
        } else {
            SourceUnitInput::memory_document(file, &parsed)
        }];
        let (name_env, environment) = standard_environments();
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &name_env)
            .unwrap()
            .validate()
            .unwrap();
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &environment)
            .unwrap()
            .validate()
            .unwrap();
        let read = |policy| {
            let out = analysis::analyze_inner_with_policy(
                &sources,
                &inputs,
                names.names(),
                &environment,
                typed.types(),
                analysis::AnalysisPolicy {
                    constant_control: false,
                    finite_route: policy,
                    select_nested: false,
                    stage_indexed_local: false,
                    publish_indexed_local: false,
                },
                None,
            )
            .unwrap();
            #[cfg(not(feature = "d10-catalog-experiment"))]
            {
                out
            }
            #[cfg(feature = "d10-catalog-experiment")]
            {
                out.0
            }
        };
        let normal = read(TestPolicy::Normal);
        assert_eq!(normal.selected_owned_loops.len(), 1, "rooted={rooted}");
        let rejected = read(TestPolicy::DisableCandidate);
        let interrupted = read(TestPolicy::RemoveMirrorDrop);
        assert_eq!(interrupted.diagnostics().len(), 1);
        assert_eq!(interrupted.diagnostics()[0].code().to_string(), "L0164");
        assert!(interrupted.selected_owned_loops.is_empty());
        assert!(interrupted.drops().is_empty());
        assert!(interrupted.loans().is_empty());
        assert_eq!(
            interrupted, rejected,
            "full untouched raw product, rooted={rooted}"
        );
        assert!(interrupted.validate().is_err());
    }
}
