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
    check_cases(&[
        (false, "exact"),
        (true, "exact"),
        (false, "exact-comparison"),
        (true, "exact-comparison"),
        (false, "wrong-control"),
        (false, "unsealed-comparison"),
        (true, "effectful-guard"),
        (false, "wrong-provider"),
        (false, "wrong-tail"),
        (false, "unrelated"),
    ]);
}

#[test]
fn ordinary_distinct_same_source_backing_receipts_stay_item_local() {
    check_cases(&[
        (false, "coexist"),
        (true, "coexist"),
        (false, "coexist-wrong-tail"),
        (true, "coexist-unrelated"),
    ]);
}

fn check_cases(cases: &[(bool, &str)]) {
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
    for &(reverse, variant) in cases {
        let coexist = variant.starts_with("coexist");
        let unrelated = matches!(variant, "unrelated" | "coexist-unrelated");
        let source = match variant {
            "wrong-control" => APP.replace("if (stop) { return }", "if (!stop) { return }"),
            "wrong-provider" => APP
                .replace(
                    "import koven.algorithms.take",
                    "import koven.algorithms.drop",
                )
                .replace("take(id(xs), n)", "drop(id(xs), n)"),
            "wrong-tail" => APP.replace("    consume(xs)", "    consume(listOf(0))"),
            "exact-comparison" => APP.replace("if (stop)", "if (stop == true)"),
            "unsealed-comparison" => APP.replace("if (stop)", "if (stop != true)"),
            "effectful-guard" => {
                APP.replace("if (stop)", "if (guardEffect(stop))")
                    + "\nfun guardEffect(flag: Boolean): Boolean { println(\"guard\"); return flag }"
            }
            _ => APP.to_owned(),
        };
        let source = if coexist {
            let source = source
                .replace(
                    "import koven.algorithms.take",
                    "import koven.algorithms.take\nimport koven.algorithms.drop",
                )
                .replace(
                    r#"run(false); println("normal returned")"#,
                    r#"run(false); println("normal returned"); scanHomogeneous(true); println("pair early"); scanHomogeneous(false); println("pair normal")"#,
                ) + r#"

fun pairedHomogeneous(a: View<Int>, b: View<Int>, own flag: Int): Unit {
    for (item in a) { if (item == 17) { println("pair-left") } }
    for (item in b) { if (item == 19) { println("pair-right") } }
}
fun scanHomogeneous(stop: Boolean): Unit {
    val ys = listOf(17, 19)
    val m: Int = 1
    pairedHomogeneous(take(id(ys), m), drop(id(ys), m), if (stop) { return } else 1)
    consume(ys)
}
"#;
            if variant == "coexist-wrong-tail" {
                source.replace("    consume(xs)", "    consume(listOf(0))")
            } else {
                source
            }
        } else {
            source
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
        if unrelated {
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
        let item = |name| {
            index
                .declarations()
                .iter()
                .find(|decl| decl.source_unit() == unit && decl.name() == name)
                .map(|decl| UnitItemId::new(unit, decl.root()))
                .unwrap()
        };
        let run = item("run");
        let owned =
            check_compilation_unit_ownership(&sources, &inputs, &names, &env, &typed).unwrap();
        if !matches!(variant, "exact" | "exact-comparison" | "coexist") {
            assert!(owned.same_backing_range(run).is_none());
            if matches!(variant, "unsealed-comparison" | "effectful-guard") {
                assert_unsealed_pair_guard(&owned, &sources, &app, unit, variant);
            }
            let code = if unrelated { "L0131" } else { "L0164" };
            assert!(
                owned
                    .diagnostics()
                    .iter()
                    .any(|d| d.code().to_string() == code),
                "{variant}: {:?}",
                owned.diagnostics()
            );
            if coexist {
                assert!(
                    owned.same_backing_range(item("scanHomogeneous")).is_none(),
                    "one rejected function must veto all ordinary receipts"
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
        let guard = (variant == "exact-comparison")
            .then(|| UnitExpressionId::new(unit, lookup("stop == true")));
        assert_eq!(pair.guard(), guard);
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
        let facts = owned.ownership().borrow_results();
        let mut right = facts
            .range_uses()
            .iter()
            .filter(|fact| fact.expression() == range_child.argument());
        let row = right
            .next()
            .expect("right carrier published after acquiring its real child");
        assert!(right.next().is_none());
        assert_eq!(
            row.site(),
            lang_frontend::ownership_checking::RangeUseSite::Call(pair.consumer())
        );
        let edge =
            |fact: &lang_frontend::ownership_checking::UnitLoanFact| (fact.call(), fact.argument());
        let source = row.source_loan();
        let parent = row
            .upstream_source_loan()
            .expect("actual right upstream loan");
        assert_eq!((source.call(), source.argument()), edge(range_source));
        assert_eq!((parent.call(), parent.argument()), edge(upstream));
        assert_eq!(row.origin(), range_child.target());
        assert!(
            facts
                .range_uses()
                .iter()
                .all(|fact| fact.expression() != list_child.argument())
        );
        let left = facts
            .call_uses()
            .iter()
            .find(|fact| fact.call() == pair.consumer() && fact.argument() == list_child.argument())
            .expect("left returned List retains its separate use");
        assert_ne!(left.source_loan(), parent);
        assert_eq!(
            (left.source_loan().call(), left.source_loan().argument()),
            edge(list_source)
        );
        assert_eq!(
            left.origin(),
            row.origin(),
            "distinct chains share the actual backing"
        );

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
        if guard.is_some() {
            use crate::ssa::model::{
                ComparisonOperator, EntityId, Operation, ScalarConstant, TerminatorKind,
            };
            let module = program.module(entry.module()).unwrap();
            let main = module.function(entry).unwrap();
            let runs: Vec<_> = main
                .instructions
                .iter()
                .filter_map(|inst| {
                    let Operation::DirectCall { callee, .. } = inst.operation else {
                        return None;
                    };
                    let body = module.function(callee)?;
                    body.instructions
                        .iter()
                        .any(|instruction| {
                            instruction.origin.span() == span(range_child.argument())
                                && matches!(instruction.operation, Operation::RangeCall { .. })
                        })
                        .then_some(callee)
                })
                .collect();
            let [early, normal] = runs.as_slice() else {
                panic!("two calls reach the actual mixed body");
            };
            assert_eq!(early, normal);
            let run = module.function(*early).unwrap();
            let comparisons: Vec<_> = run.instructions.iter().filter(|inst| {
                matches!(inst.operation, Operation::Compare { operator: ComparisonOperator::Equal, right, .. }
                    if run.instructions.iter().any(|c| c.results.as_slice() == [EntityId::Value(right)]
                        && c.operation == Operation::Constant(ScalarConstant::Boolean(true))))
            }).collect();
            let [compare] = comparisons.as_slice() else {
                panic!("one equality at the authored guard");
            };
            let [EntityId::Value(condition)] = compare.results.as_slice() else {
                panic!("guard result");
            };
            assert!(run.blocks.iter().filter_map(|block| block.terminator.as_ref()).any(|term|
                matches!(term.kind, TerminatorKind::Conditional { condition: actual, .. } if actual == *condition)));
        }
        if coexist {
            let other_id = item("scanHomogeneous");
            let other = owned
                .ownership()
                .same_backing_range(other_id)
                .expect("independent homogeneous receipt in same source");
            assert_eq!(other.item(), other_id);
            assert_eq!(pair.item(), run);
            assert_ne!(pair.consumer(), other.consumer());
            assert_ne!(pair.early_point(), other.early_point());
            assert_ne!(pair.normal_point(), other.normal_point());
            assert_ne!(pair.control(), other.control());
            assert_ne!(pair.owner_move(), other.owner_move());
            assert_ne!(pair.owner_drop().target(), other.owner_drop().target());
            let chains = other.chains().expect("homogeneous authority");
            assert!(other.mixed_chains().is_none());
            assert_eq!(span(other.consumer()), app.ast().expressions().get(
                lookup("pairedHomogeneous(take(id(ys), m), drop(id(ys), m), if (stop) { return } else 1)")
            ).unwrap().span());
            let UnitDropPoint::ControlTransfer(exit) = other.early_point() else {
                panic!("actual other exit");
            };
            super::assert_carrier_pair_cleanup_for(
                &program,
                entry,
                chains.each_ref().map(|chain| span(chain[2].argument())),
                span(exit),
                true,
                "scanHomogeneous",
            );
        }
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        use crate::native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order,
        };
        let (frees, stdout): (&[usize], &[u8]) = if coexist {
            (&[0, 1, 2, 3], b"early returned\nwhole-two\nprefix-seven\nmoved\nnormal returned\npair early\npair-left\npair-right\nmoved\npair normal\n")
        } else {
            (
                &[0, 1],
                b"early returned\nwhole-two\nprefix-seven\nmoved\nnormal returned\n",
            )
        };
        assert_success(&run_counted_allocations_in_order(&llvm, frees), stdout);
    }
}
