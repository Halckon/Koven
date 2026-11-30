//! Checked owned-entry route remains distinct from the two-local owner route.
use super::{SOURCE, probe_products};
use lang_frontend::{
    ownership_checking::{
        OwnershipBindingKind, UnitDropPoint, UnitDropTarget, UnitLoanTarget, UnitPreflightFacts,
        UnitValueDeliveryKind,
    },
    type_checking::{ParameterMode, UnitExpressionId},
};

pub(super) fn mixed_source() -> String {
    SOURCE
        .replace(
            "fun run(stop: Boolean)",
            "fun run(own ys: List<Int>, stop: Boolean)",
        )
        .replace("        val ys = listOf(17, 19)\n", "")
        .replace(
            "run(true); run(false)",
            "run(listOf(17, 19), true); run(listOf(17, 19), false)",
        )
}

#[test]
fn ordinary_mixed_named_range_pair_frontend_preserves_distinct_orders() {
    let source = mixed_source();
    for reverse in [false, true] {
        for (bad, expected) in [
            (
                source.replace("own ys: List<Int>", "ys: List<Int>"),
                "L0133",
            ),
            (
                source.replace("right = take(ys, 1)", "right = take(xs, 1)"),
                "L0135",
            ),
            (
                source.replace("stop: Boolean)", "own stop: Boolean)"),
                "L0135",
            ),
        ] {
            let (_, _, _, owned, _, _) = probe_products(&bad, reverse);
            assert!(owned.closed_range_join_authorities().is_empty());
            assert!(
                owned
                    .diagnostics()
                    .iter()
                    .any(|diag| diag.code().to_string() == expected)
            );
            assert!(owned.validate().is_err());
        }
        let (sources, app, source_unit, owned, names, types) = probe_products(&source, reverse);
        let signature = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|decl| decl.source_unit() == source_unit && decl.name() == "run")
            .and_then(|decl| types.types().signatures().declaration(decl.id()))
            .and_then(|decl| decl.callable())
            .expect("actual qualified own ABI");
        let [formal, _] = signature.parameters() else {
            panic!("own List parameter and Boolean");
        };
        let ys = formal.symbol().unwrap();
        assert_eq!(formal.mode(), ParameterMode::Value);
        assert_eq!(owned.binding_kind(ys), Some(OwnershipBindingKind::Owned));
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        let [left, right] = owned.borrow_results().bindings() else {
            panic!("two sealed actual bindings");
        };
        let UnitLoanTarget::Place(xs) = left.origin() else {
            panic!("left actual local root")
        };
        let UnitLoanTarget::Place(ys_origin) = right.origin() else {
            panic!("right actual entry root")
        };
        assert!(xs.is_root() && ys_origin.is_root());
        assert_ne!(xs.root(), ys);
        assert_eq!(ys_origin.root(), ys);
        assert_eq!(left.binding().source_unit(), source_unit);
        assert_eq!(right.binding().source_unit(), source_unit);
        let span_of = |id: UnitExpressionId| {
            assert_eq!(id.source_unit(), source_unit);
            sources
                .slice(app.ast().expressions().get(id.expression()).unwrap().span())
                .unwrap()
        };
        let authorities = owned.closed_range_join_authorities();
        assert_eq!(authorities.len(), 2);
        let returned = authorities[&left.binding()].terminal().unwrap();
        assert_eq!(authorities[&right.binding()].terminal(), Some(returned));
        assert_eq!(span_of(returned), "return");
        let point = UnitDropPoint::ControlTransfer(returned);
        let ends: Vec<_> = owned
            .borrow_results()
            .ends()
            .iter()
            .filter(|row| row.point() == point)
            .map(|row| row.binding())
            .collect();
        let drops: Vec<_> = owned
            .drops()
            .iter()
            .filter_map(|row| (row.point() == point).then_some(row.target()))
            .collect();
        assert_eq!(ends, [right.binding(), left.binding()]);
        assert_eq!(
            drops,
            [UnitDropTarget::Named(xs.root()), UnitDropTarget::Named(ys)]
        );
        let moves: Vec<_> = owned
            .value_deliveries()
            .iter()
            .filter(|row| {
                row.call().source_unit() == source_unit
                    && row.kind() == UnitValueDeliveryKind::Move
                    && row.place().is_some_and(|place| place.is_root())
            })
            .map(|row| (span_of(row.call()), row.place().unwrap().root()))
            .collect();
        assert_eq!(moves, [("consume(xs)", xs.root()), ("consume(ys)", ys)]);
        assert!(owned.validate().is_ok());
    }
}
