//! The historical alias RHS overwrite, only at the ordinary frontend boundary.
use super::*;
use crate::{
    ownership_checking::{
        BorrowBindingStorage, UnitDropPoint, UnitPreflightFacts, UnitValueDeliveryKind,
    },
    parser::Statement,
    type_checking::{UnitExpressionId, UnitStatementId},
};

const APP: &str = r#"fun id(xs: List<String>): borrow List<String> from xs = xs
fun observe(v: View<String>): Unit { for (item in v) { println(item) } }
fun inspect(xs: List<String>): Unit { for (item in xs) { println(item) } }
fun consume(own xs: List<String>): Unit {}
fun refreshed(v: View<String>, word: String): List<String> { for (item in v) { println(item) }; return listOf(word.clone()) }
fun run(flag: Boolean): Unit {
    val backing = listOf("backing".clone())
    var spare = listOf("old".clone())
    borrow val part = take(backing, 1); borrow val alias = part
    if (flag) { spare = refreshed(alias, "then") } else { spare = refreshed(alias, "else") }
    observe(alias)
    inspect(spare)
    consume(backing)
    consume(spare)
}
fun main(): Unit { run(true); run(false) }"#;

fn fixture(rooted: bool, source: &str) -> (Fixture, usize) {
    const STD: &str = include_str!("../../../../../lang-std/koven/algorithms/ranges.ko");
    if rooted {
        (
            Fixture::with_range_setup(
                &[
                    ("koven/algorithms/ranges.ko", STD),
                    (
                        "app/main.ko",
                        &format!("package app\nimport koven.algorithms.take\n{source}"),
                    ),
                ],
                &[0],
                &[0],
                Some("root"),
                standard_environments(),
            ),
            1,
        )
    } else {
        let std = STD.strip_prefix("package koven.algorithms\n").unwrap();
        (
            Fixture::with_range_setup(
                &[("trusted.ko", &format!("{std}\n{source}"))],
                &[0],
                &[0],
                None,
                standard_environments(),
            ),
            0,
        )
    }
}

#[test]
fn ordinary_range_alias_replacement_keeps_both_rhs_borrows_and_ends_at_common_observe() {
    for rooted in [false, true] {
        let (app, index) = fixture(rooted, APP);
        let owned = app.shared().validate().unwrap();
        let owned = owned.ownership();
        let source = app.source(index);
        let symbol = |name| app.local(index, name);
        let (parent, alias, backing) = (symbol("part"), symbol("alias"), symbol("backing"));
        let id = |text| UnitExpressionId::new(source, app.expression(index, text));
        let common = id("observe(alias)");
        let point = app.parsed[index].ast().statements().iter().find_map(|(stmt, row)|
            matches!(row.payload(), Statement::Expression { expression } if *expression == common.expression()).then_some(stmt)
        ).unwrap();
        let point = UnitDropPoint::AfterStatement(UnitStatementId::new(source, point));
        let results = owned.borrow_results();
        let fact = |symbol| {
            results
                .bindings()
                .iter()
                .find(|row| row.binding() == symbol)
                .unwrap()
        };
        assert_eq!(
            fact(parent).storage(),
            BorrowBindingStorage::NewRangeDescriptor
        );
        assert_eq!(
            fact(alias).storage(),
            BorrowBindingStorage::BorrowedCarrierMetadata
        );
        assert_eq!(fact(alias).parent(), Some(parent));
        assert_eq!(fact(alias).origin(), fact(parent).origin());
        let ends = results
            .ends()
            .iter()
            .filter(|row| [alias, parent].contains(&row.binding()))
            .map(|row| (row.binding(), row.point()))
            .collect::<Vec<_>>();
        assert_eq!(ends, [(alias, point), (parent, point)]);
        let authorities = owned.alias_range_replacement_controls();
        let branch = id(
            r#"if (flag) { spare = refreshed(alias, "then") } else { spare = refreshed(alias, "else") }"#,
        );
        assert_eq!(authorities.len(), 2);
        assert_eq!(authorities.get(&parent), Some(&branch));
        assert_eq!(authorities.get(&alias), Some(&branch));

        for rhs in [r#"refreshed(alias, "then")"#, r#"refreshed(alias, "else")"#] {
            assert_eq!(owned.call_may_dispatch(id(rhs)), Some(true));
        }
        let calls = [id("consume(backing)"), id("consume(spare)")];
        let moves = owned
            .value_deliveries()
            .iter()
            .filter(|row| calls.contains(&row.call()))
            .map(|row| (row.call(), row.kind(), row.place().unwrap().root()))
            .collect::<Vec<_>>();
        assert_eq!(
            moves,
            [
                (calls[0], UnitValueDeliveryKind::Move, backing),
                (calls[1], UnitValueDeliveryKind::Move, symbol("spare"))
            ]
        );
        for nearby in [
            APP.replace(
                "consume(backing)\n",
                "consume(backing)\n    observe(alias)\n",
            ),
            APP.replace("val backing", "var backing")
                .replace("spare = refreshed", "backing = refreshed"),
        ] {
            let (negative, _) = fixture(rooted, &nearby);
            let negative = negative.shared();
            assert!(
                negative
                    .diagnostics()
                    .iter()
                    .any(|row| row.code().to_string() == "L0135"),
                "{:?}",
                negative.diagnostics()
            );
            assert!(negative.borrow_results().ends().is_empty());
            assert!(negative.validate().is_err());
        }
    }
}
