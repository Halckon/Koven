//! Actual ordinary same-backing producer and cleanup. No experiment feature.
use super::*;

const APP: &str = r#"package app
import koven.algorithms.take
fun id(xs: List<Int>): borrow List<Int> from xs = xs
fun paired(a: List<Int>, b: View<Int>, own flag: Int): Unit {
    if (flag == 1) {
        if (a.size == 2) { println("whole-two") }
        for (item in b) { if (item == 7) { println("prefix-seven") } }
    }
}
fun consume(own xs: List<Int>): Unit { if (xs.size == 2) { println("moved") } }
fun run(stop: Boolean): Unit {
    val xs = listOf(7, 9)
    val n: Int = 1
    paired(id(xs), take(id(xs), n), if (stop) { return } else 1)
    consume(xs)
}
fun main(): Unit {
    run(true); println("early returned")
    run(false); println("normal returned")
}"#;

#[test]
fn ordinary_mixed_single_backing_early_return_moves_or_frees_the_one_list() {
    use crate::ssa::unit_lower_test_support::parsed;
    use lang_frontend::{
        name_resolution::{index_compilation_unit, resolve_compilation_unit_names},
        ownership_checking::{
            UnitDropPoint, UnitPreflightFacts, check_compilation_unit_ownership,
            owned_compilation_unit_view,
        },
        parser::Expression,
        type_checking::{
            UnitExpressionId, UnitItemId, check_compilation_unit_types,
            complete_compilation_unit_types, standard_environments,
        },
    };
    let std = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-std/koven/algorithms/ranges.ko"
    ));
    for (reverse, variant) in [
        (false, "exact"),
        (true, "exact"),
        (false, "wrong-control"),
        (false, "wrong-provider"),
        (false, "wrong-tail"),
        (false, "unrelated"),
        (false, "coexist"),
        (true, "coexist"),
    ] {
        let source = match variant {
            "wrong-control" => APP.replace("if (stop) { return }", "if (!stop) { return }"),
            "wrong-provider" => APP
                .replace(
                    "import koven.algorithms.take",
                    "import koven.algorithms.drop",
                )
                .replace("take(id(xs), n)", "drop(id(xs), n)"),
            "wrong-tail" => APP.replace("    consume(xs)", "    consume(listOf(0))"),
            "coexist" => {
                APP.replace(
                    "import koven.algorithms.take",
                    "import koven.algorithms.take\nimport koven.algorithms.drop",
                ) + r#"

fun pairedHomogeneous(a: View<Int>, b: View<Int>, own flag: Int): Unit {}
fun runHomogeneous(stop: Boolean): Unit {
    val ys = listOf(7, 9)
    val m: Int = 1
    pairedHomogeneous(take(id(ys), m), drop(id(ys), m), if (stop) { return } else 1)
    consume(ys)
}
"#
            }
            _ => APP.to_owned(),
        };
        let mut sources = SourceMap::new();
        let (p, provider) = parsed(&mut sources, "ranges.ko", std);
        let (a, app) = parsed(&mut sources, "main.ko", &source);
        let (z, broken) = parsed(
            &mut sources,
            "bad.ko",
            "package zzz\nfun sink(own xs: List<Int>): Unit {}\nfun fail(own xs: List<Int>): Unit { sink(xs); sink(xs) }",
        );
        let mut inputs = vec![
            SourceUnitInput::new("std", "koven/algorithms/ranges.ko", p, &provider),
            SourceUnitInput::new("app", "app/main.ko", a, &app),
        ];
        if reverse {
            inputs.reverse();
        }
        if variant == "unrelated" {
            inputs.push(SourceUnitInput::new("app", "zzz/bad.ko", z, &broken));
        }
        let (ne, mut env) = standard_environments();
        env.authorize_range_source(&sources, p).unwrap();
        env.authorize_range_extension_source(&sources, p).unwrap();
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let unit = index
            .source_units()
            .iter()
            .find(|unit| unit.source_id() == a)
            .unwrap()
            .id();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &ne)
            .unwrap()
            .validate()
            .unwrap();
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &env).unwrap();
        complete_compilation_unit_types(&sources, &inputs, &names, &env, &typed).unwrap();
        let typed = typed.validate().unwrap();
        let lookup = |text| {
            app.ast()
                .expressions()
                .iter()
                .find(|(_, node)| sources.slice(node.span()).ok() == Some(text))
                .map(|(expr, _)| expr)
                .unwrap()
        };
        let run = index
            .declarations()
            .iter()
            .find(|decl| decl.source_unit() == unit && decl.name() == "run")
            .unwrap();
        let run = UnitItemId::new(unit, run.root());
        let owned =
            check_compilation_unit_ownership(&sources, &inputs, &names, &env, &typed).unwrap();
        if variant != "exact" {
            assert!(owned.same_backing_range(run).is_none());
            let code = if variant == "unrelated" {
                "L0131"
            } else {
                "L0164"
            };
            assert!(
                owned
                    .diagnostics()
                    .iter()
                    .any(|d| d.code().to_string() == code),
                "{variant}: {:?}",
                owned.diagnostics()
            );
            if variant == "coexist" {
                // Both lexically exact and fully typed sites compete. At this
                // checkpoint independent whole-Unit validation is still
                // rejected for the mixed site, not the old homogeneous site.
                let boundary = source.find("fun pairedHomogeneous").unwrap();
                assert!(
                    owned.diagnostics().iter().all(|diag| {
                        let primary = diag.primary_span();
                        primary.source_id() != a || primary.start() < boundary
                    }),
                    "the previously supported homogeneous candidate lost priority: {:?}",
                    owned.diagnostics()
                );
            }
            assert!(owned.validate().is_err());
            continue;
        }
        let owned = owned.validate().unwrap();
        let pair = owned
            .ownership()
            .same_backing_range(run)
            .expect("selected actual ordinary receipt");
        let move_call = app.ast().expressions().get(lookup("consume(xs)")).unwrap();
        let Expression::Call { arguments, .. } = move_call.payload() else {
            panic!("actual owning argument");
        };
        assert_eq!(
            pair.owner_move(),
            UnitExpressionId::new(unit, arguments[0].value)
        );
        let unit_view =
            owned_compilation_unit_view(&sources, &inputs, &names, &env, &typed, &owned).unwrap();
        let entry = index
            .declarations()
            .iter()
            .find(|decl| decl.source_unit() == unit && decl.name() == "main")
            .unwrap()
            .id();
        let (program, entry) =
            crate::ssa::unit_lower::lower_owned_unit_with_entry(&unit_view, entry)
                .expect("actual ordinary Refine builder with qualified carrier controls");
        crate::ssa::verify::verify_program(&program).unwrap();
        let span =
            |id: UnitExpressionId| app.ast().expressions().get(id.expression()).unwrap().span();
        let UnitDropPoint::ControlTransfer(exit) = pair.early_point() else {
            unreachable!()
        };
        let ([list_source, list_child], [upstream, range_source, range_child]) =
            pair.mixed_chains().expect("typed mixed topology");
        assert!(pair.chains().is_none());
        let ids = [list_source, list_child, upstream, range_source, range_child]
            .map(|fact| (fact.call(), fact.argument()));
        assert_eq!(
            ids.into_iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            5
        );
        assert!(pair.mixed_owner_delivery().is_some());
        super::mixed_cleanup::assert_cleanup(
            &program,
            entry,
            span(list_child.argument()),
            span(range_child.argument()),
            span(exit),
            true,
        );
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        use crate::native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order,
        };
        assert_success(
            &run_counted_allocations_in_order(&llvm, &[0, 1]),
            b"early returned\nwhole-two\nprefix-seven\nmoved\nnormal returned\n",
        );
    }
}
