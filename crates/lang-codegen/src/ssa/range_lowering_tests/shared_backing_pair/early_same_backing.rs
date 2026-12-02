//! Actual ordinary same-backing producer and cleanup. No experiment feature.
use super::*;

const APP: &str = r#"package app
import koven.algorithms.take
import koven.algorithms.drop
fun id(xs: List<Int>): borrow List<Int> from xs = xs
fun paired(a: View<Int>, b: View<Int>, own flag: Int): Unit {
    if (flag == 1) {
        for (item in a) { if (item == 7) { println("left-seven") } }
        for (item in b) { if (item == 9) { println("right-nine") } }
    }
}
fun consume(own xs: List<Int>): Unit { if (xs.size == 2) { println("moved") } }
fun run(stop: Boolean): Unit {
    val xs = listOf(7, 9)
    val n: Int = 1
    paired(take(id(xs), n), drop(id(xs), n), if (stop) { return } else 1)
    consume(xs)
}
fun main(): Unit {
    run(true); println("early returned")
    run(false); println("normal returned")
}"#;

#[test]
fn ordinary_same_backing_pair_early_return_moves_or_frees_the_one_list() {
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
        (false, "same-provider"),
        (false, "wrong-count"),
        (false, "exact-comparison"),
        (true, "exact-comparison"),
        (false, "grouped-comparison"),
        (true, "wrong-comparison"),
        (false, "comparison-wrong-count"),
        (false, "comparison-extra"),
        (false, "effectful-guard"),
        (false, "unrelated"),
    ] {
        let comparison = APP.replace("if (stop)", "if (stop == true)");
        let source = match variant {
            "same-provider" => APP.replace("drop(id(xs), n)", "take(id(xs), n)"),
            "wrong-count" => APP.replace("drop(id(xs), n)", "drop(id(xs), 1)"),
            "exact-comparison" => comparison,
            "grouped-comparison" => APP.replace("if (stop)", "if ((stop == true))"),
            "wrong-comparison" => APP.replace("if (stop)", "if (stop != false)"),
            "comparison-wrong-count" => comparison.replace("drop(id(xs), n)", "drop(id(xs), 1)"),
            "comparison-extra" => comparison
                .replace("own flag: Int)", "own flag: Int, own excess: Int)")
                .replace("{ return } else 1)", "{ return } else 1, 2)"),
            "effectful-guard" => {
                APP.replace("if (stop)", "if (guardEffect(stop))")
                    + "\nfun guardEffect(flag: Boolean): Boolean { println(\"guard\"); return flag }"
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
        if !matches!(variant, "exact" | "exact-comparison") {
            assert!(owned.same_backing_range(run).is_none());
            if matches!(
                variant,
                "grouped-comparison"
                    | "wrong-comparison"
                    | "effectful-guard"
                    | "comparison-extra"
                    | "comparison-wrong-count"
            ) {
                assert_unsealed_pair_guard(&owned, &sources, &app, unit, variant);
            }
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
            assert!(owned.validate().is_err());
            continue;
        }
        let owned = owned.validate().unwrap();
        let pair = owned
            .ownership()
            .same_backing_range(run)
            .expect("selected actual ordinary receipt");
        let expected_guard = (variant == "exact-comparison")
            .then(|| UnitExpressionId::new(unit, lookup("stop == true")));
        assert_eq!(pair.guard(), expected_guard);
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
        assert_carrier_pair_cleanup(
            &program,
            entry,
            pair.chains()
                .expect("homogeneous receipt")
                .each_ref()
                .map(|chain| span(chain[2].argument())),
            span(exit),
            true,
        );
        if expected_guard.is_some() {
            use crate::ssa::model::{ComparisonOperator, EntityId, Operation, ScalarConstant};
            let module = program.module(entry.module()).unwrap();
            let main = module.function(entry).unwrap();
            let carrier_spans = pair
                .chains()
                .unwrap()
                .each_ref()
                .map(|chain| span(chain[2].argument()));
            let runs = main
                .instructions
                .iter()
                .filter_map(|inst| {
                    let Operation::DirectCall { callee, .. } = inst.operation else {
                        return None;
                    };
                    let body = module.function(callee)?;
                    carrier_spans
                        .iter()
                        .all(|&source| {
                            body.instructions.iter().any(|instruction| {
                                instruction.origin.span() == source
                                    && matches!(instruction.operation, Operation::RangeCall { .. })
                            })
                        })
                        .then_some(callee)
                })
                .collect::<Vec<_>>();
            let [early_run, normal_run] = runs.as_slice() else {
                panic!("both authored run calls reach the actual two Range carriers");
            };
            assert_eq!(early_run, normal_run);
            let run = module.function(*early_run).unwrap();
            let [compare] = run.instructions.iter().filter(|inst| {
                matches!(inst.operation, Operation::Compare { operator: ComparisonOperator::Equal, right, .. }
                    if run.instructions.iter().any(|c| c.results.as_slice() == [EntityId::Value(right)]
                        && c.operation == Operation::Constant(ScalarConstant::Boolean(true))))
            }).collect::<Vec<_>>()[..] else { panic!("one actual checked Boolean equality") };
            let [EntityId::Value(condition)] = compare.results.as_slice() else {
                panic!("actual Boolean guard");
            };
            assert!(run.blocks.iter().filter_map(|block| block.terminator.as_ref()).any(|term|
                matches!(term.kind, crate::ssa::model::TerminatorKind::Conditional { condition: actual, .. } if actual == *condition)));
        }
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        use crate::native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order,
        };
        assert_success(
            &run_counted_allocations_in_order(&llvm, &[0, 1]),
            b"early returned\nleft-seven\nright-nine\nmoved\nnormal returned\n",
        );
    }
}
