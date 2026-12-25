//! Actual prepublication planner states for the C1 original first deferred shape.
use super::super::super::c1_raw_join_probe::{self, Phase};
use super::*;
use crate::ownership_checking::{OwnershipDeferredReason, UnitDropPoint, UnitDropTarget};

#[test]
fn original_c1_nested_nullable_records_actual_raw_owner_joins() {
    // Exact originally checked source from the existing CLI negative, including
    // the empty main. Keep the independently authenticated ordinary diagnostic.
    const SOURCE: &str = "class R(val n: Int) { deinit() { println(\"drop ${this.n}\") } }\nfun eat(own r: R): Unit { println(\"${r.n}\") }\nfun f(own o: R?, c: Boolean): Unit { if (o != null) { if (c) eat(o); println(\"mid\") } }\nfun main(): Unit {}\n";
    let cli = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-cli/tests/conditional_ownership_cli.rs"
    ));
    let cli = cli
        .split_once("fn asymmetric_consumption_beyond_the_null_edge_stays_deferred() {")
        .unwrap()
        .1;
    let prelude = cli
        .split_once("let prelude = \"")
        .unwrap()
        .1
        .split_once("\";\n    for body in [")
        .unwrap()
        .0
        .replace("\\\n                   ", "")
        .replace("\\n", "\n")
        .replace("\\\"", "\"");
    let first = cli
        .split_once("for body in [\n        \"")
        .unwrap()
        .1
        .split_once("\",\n")
        .unwrap()
        .0
        .replace("\\\"", "\"");
    assert!(cli.contains(r#"format!("{prelude}{body}\nfun main(): Unit {{}}\n")"#));
    assert_eq!(SOURCE, format!("{prelude}{first}\nfun main(): Unit {{}}\n"));
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("c1-nested-nullable.ko", SOURCE, rooted);
        let parts = fixture.prepublication_parts();
        with_fixture_checker(&fixture, &parts, false, |checker| {
            let qualify =
                |text| UnitExpressionId::new(fixture.source(0), fixture.expression(0, text));
            let root = fixture.symbol(0, "o");
            let nested = qualify("if (c) eat(o)");
            let outer = qualify("if (o != null) { if (c) eat(o); println(\"mid\") }");
            let comparison = checker.typed.null_comparison(qualify("o != null")).unwrap();
            assert_eq!(comparison.symbol(), root);
            assert!(comparison.non_null_when_true());
            assert_eq!(
                checker.typed.symbol_type(root),
                Some(comparison.nullable_type())
            );
            let (analyzed, rows) = c1_raw_join_probe::observe(
                checker.parsed.source_id(),
                root,
                [nested, outer],
                || checker.run(),
            );
            let analyzed = analyzed.expect("one real planner traversal");
            for row in &rows {
                println!("c1-raw rooted={rooted} {row:?}");
            }
            let [
                n_before,
                n_merge,
                n_after,
                o_before,
                o_merge,
                o_after,
                final_row,
            ] = rows.as_slice()
            else {
                panic!("exactly two actual joins and completed raw planner");
            };
            for (group, expected) in [
                ([n_before, n_merge, n_after], nested),
                ([o_before, o_merge, o_after], outer),
            ] {
                for (row, phase) in group.into_iter().zip([
                    Phase::BeforeNullSettle,
                    Phase::BeforeMerge,
                    Phase::AfterMerge,
                ]) {
                    assert_eq!(
                        (row.control, row.phase, row.outcomes),
                        (Some(expected), phase, Some((true, true)))
                    );
                }
            }
            assert_eq!(
                (final_row.control, final_row.phase),
                (None, Phase::Finished)
            );
            let [None, Some(retained)] = n_before.owners.as_slice() else {
                panic!("true move, false retained real generation");
            };
            assert_eq!(retained.symbol, root);
            assert!(retained.indexed_generation.is_none());
            assert_eq!(n_merge.owners, n_before.owners);
            assert!(n_before.drops.is_empty() && n_merge.drops.is_empty());
            assert_eq!(n_after.owners, [None]);
            let [None, Some(null_wrapper)] = o_before.owners.as_slice() else {
                panic!(
                    "inner intersection erased retained path; outer null edge still owns wrapper"
                );
            };
            assert_eq!(retained, null_wrapper);
            assert!(o_before.drops.is_empty());
            assert_eq!(o_merge.owners, [None, None]);
            let [drop] = o_merge.drops.as_slice() else {
                panic!("actual null-edge retirement");
            };
            assert_eq!(drop.target(), UnitDropTarget::Named(root));
            assert_eq!(drop.value_origin(), retained.origin);
            assert_eq!(
                drop.point(),
                UnitDropPoint::BranchExit {
                    control: outer,
                    branch: 1
                }
            );
            assert_eq!(o_after.owners, [None]);
            assert_eq!(final_row.drops, o_merge.drops);
            assert!(n_before.deferred.is_empty() && n_merge.deferred.is_empty());
            let [marker] = n_after.deferred.as_slice() else {
                panic!("first resource lifetime gap");
            };
            assert_eq!(
                (marker.expression(), marker.reason()),
                (nested, OwnershipDeferredReason::ResourceLifetime)
            );
            assert_eq!(final_row.deferred, n_after.deferred);
            assert_eq!(analyzed.deferred, final_row.deferred);
            assert!(analyzed.drops.is_empty());
            assert!(analyzed.prepared_partial_resources.is_empty());
        });
    }
}
