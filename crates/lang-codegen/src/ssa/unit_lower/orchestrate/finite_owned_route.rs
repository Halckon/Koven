//! Exact ordinary finite-loop acceptance; no feature-only route.
use super::*;
use lang_frontend::{
    name_resolution::{index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::{check_compilation_unit_ownership, owned_compilation_unit_view},
    type_checking::{UnitItemId, check_compilation_unit_types, standard_environments},
};

mod native;

const ORIGINAL: &str = "fun read(xs: List<Int>) {}
fun run(own xs: List<Int>, own ys: List<Int>, flags: List<Boolean>) {
            var f: () -> Unit = {}
            for (flag in flags) { f = if (flag) ({ read(xs) }) else ({ read(ys) }) }
            val used = f()
        }";

#[test]
fn finite_checked_unit_reaches_actual_refine() {
    exact_route(ORIGINAL, |_, _, _| {});
}

fn exact_route(text: &str, mut check: impl FnMut(Program, FunctionId, bool)) {
    let mut failed = Vec::new();
    for rooted in [false, true] {
        let mut sources = SourceMap::new();
        let (id, parsed) =
            crate::ssa::unit_lower_test_support::parsed(&mut sources, "finite.ko", text);
        let inputs = [if rooted {
            SourceUnitInput::new("src", "finite.ko", id, &parsed)
        } else {
            SourceUnitInput::memory_document(id, &parsed)
        }];
        let (names_env, types) = standard_environments();
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &names_env)
            .unwrap()
            .validate()
            .unwrap();
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &types)
            .unwrap()
            .validate()
            .unwrap();
        let ownership = check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed)
            .unwrap()
            .validate()
            .unwrap_or_else(|error| {
                panic!(
                    "ordinary selected loop rooted={rooted}: {:?}",
                    error.diagnostics()
                )
            });
        let foreign = check_compilation_unit_types(&sources, &inputs, &names, &types)
            .unwrap()
            .validate()
            .unwrap();
        assert!(
            owned_compilation_unit_view(&sources, &inputs, &names, &types, &foreign, &ownership)
                .is_err()
        );
        let view =
            owned_compilation_unit_view(&sources, &inputs, &names, &types, &typed, &ownership)
                .unwrap();
        let facts = view.ownership();
        let run = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|d| d.name() == "run")
            .unwrap();
        let item = UnitItemId::new(run.source_unit(), run.root());
        let sealed = facts
            .selected_owned_function(item)
            .expect("authenticated selected site");
        assert!(sealed.provider_template().unwrap().exits().is_empty());
        assert!(facts.iteration(sealed.provider()).is_none());
        let (body, _, _) = sealed.provider_binding();
        let points = [
            sealed.retire_first().point(),
            lang_frontend::ownership_checking::UnitDropPoint::AfterStatement(body),
            lang_frontend::ownership_checking::UnitDropPoint::LoopExit(sealed.provider()),
            lang_frontend::ownership_checking::UnitDropPoint::CallReturn(
                sealed.terminal_inputs().2,
            ),
        ];
        assert!(
            points
                .iter()
                .all(|point| facts.iteration_cleanup_at(*point).is_none())
        );
        assert!(
            facts
                .drops()
                .iter()
                .all(|row| !points.contains(&row.point()))
        );
        let result = crate::ssa::unit_lower::lower_owned_unit_with_entry(&view, run.id());
        match result {
            Ok((program, function)) => {
                crate::ssa::verify::verify_program(&program).unwrap();
                check(program, function, rooted);
            }
            Err(error) => failed.push((rooted, error)),
        }
    }
    assert!(
        failed.is_empty(),
        "finite actual lowering failures: {failed:?}"
    );
}

fn near_shapes_keep_frontend_refusal() {
    // Each moved/extra shape still has a real owned shared closure in the loop.
    // These are not just arbitrary typed failures; all reach ownership checking.
    for (shape, text) in [
        (
            "extra-terminal",
            ORIGINAL.replace(
                "val used = f()",
                "val used = f()
            val again = f()",
            ),
        ),
        (
            "arity",
            ORIGINAL.replace("flags: List<Boolean>", "flags: List<Boolean>, extra: Int"),
        ),
        (
            "extra-control",
            ORIGINAL.replace(
                "f = if (flag)",
                "if (flag) {}
                f = if (flag)",
            ),
        ),
        (
            "early-move",
            ORIGINAL.replace(
                "for (flag in flags)",
                "val parked = xs
            for (flag in flags)",
            ),
        ),
        (
            "swapped-origin",
            ORIGINAL.replace(
                "read(xs) }) else ({ read(ys)",
                "read(ys) }) else ({ read(xs)",
            ),
        ),
    ] {
        for rooted in [false, true] {
            let mut sources = SourceMap::new();
            let (id, parsed) =
                crate::ssa::unit_lower_test_support::parsed(&mut sources, "finite-near.ko", &text);
            let inputs = [if rooted {
                SourceUnitInput::new("src", "finite-near.ko", id, &parsed)
            } else {
                SourceUnitInput::memory_document(id, &parsed)
            }];
            let (names_env, types) = standard_environments();
            let index = index_compilation_unit(&sources, &inputs).unwrap();
            let names = resolve_compilation_unit_names(&sources, &inputs, &index, &names_env)
                .unwrap()
                .validate()
                .unwrap();
            let typed = check_compilation_unit_types(&sources, &inputs, &names, &types)
                .unwrap()
                .validate()
                .unwrap();
            let ownership =
                check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed)
                    .unwrap();
            let run = names
                .names()
                .index()
                .declarations()
                .iter()
                .find(|d| d.name() == "run")
                .unwrap();
            let item = UnitItemId::new(run.source_unit(), run.root());
            assert!(ownership.selected_owned_function(item).is_none());
            assert!(
                !ownership.diagnostics().is_empty(),
                "{shape} rooted={rooted}"
            );
            if shape != "early-move" {
                assert!(
                    ownership
                        .diagnostics()
                        .iter()
                        .any(|diagnostic| diagnostic.code().to_string() == "L0164"),
                    "{shape} rooted={rooted} {:?}",
                    ownership.diagnostics()
                );
            }
            assert!(ownership.validate().is_err(), "rooted={rooted} {text}");
        }
    }
}
