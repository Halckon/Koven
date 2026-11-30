//! Actual complementary named Range controls with one backing owner.
use super::{SOURCE, named_range_pair_owned_entry::mixed_source, probe_products};
use lang_frontend::{
    ownership_checking::{
        LoanKind, UnitDropPoint, UnitDropTarget, UnitLoanTarget, UnitPreflightFacts,
        UnitValueDeliveryKind,
    },
    type_checking::{UnitCallTarget, UnitExpressionId},
};

pub(super) fn common_source() -> String {
    SOURCE
        .replace(
            "import koven.algorithms.take",
            "import koven.algorithms.take\n    import koven.algorithms.drop",
        )
        .replace("value == 17", "value == 9")
        .replace("seventeen", "nine")
        .replace("val ys = listOf(17, 19)", "val n: Int = 1")
        .replace("left = take(xs, 1)", "left = take(xs, n)")
        .replace("right = take(ys, 1)", "right = drop(xs, n)")
        .replace("        consume(ys)\n", "")
}

#[test]
fn ordinary_common_backing_named_range_pair_keeps_actual_second_loan_live() {
    let source = common_source();
    let mixed = mixed_source();
    for reverse in [false, true] {
        for known in [SOURCE, &mixed] {
            let (_, _, _, owned, _, _) = probe_products(known, reverse);
            assert_eq!(owned.closed_range_join_authorities().len(), 2);
            assert!(owned.validate().is_ok());
        }
        for bad in [
            source.replace("right = drop(xs, n)", "right = take(xs, n)"),
            source.replace("right = drop(xs, n)", "right = drop(xs, 1)"),
            source.replace(
                "        observe(right)\n        consume(xs)",
                "        consume(xs)\n        observe(right)",
            ),
        ] {
            let (_, _, _, owned, _, _) = probe_products(&bad, reverse);
            assert!(owned.closed_range_join_authorities().is_empty());
            assert!(
                owned
                    .diagnostics()
                    .iter()
                    .any(|d| d.code().to_string() == "L0135")
            );
            assert!(owned.validate().is_err());
        }
        let (sources, app, q, owned, names, types) = probe_products(&source, reverse);
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        let [left, right] = owned.borrow_results().bindings() else {
            panic!("two actual bindings")
        };
        let UnitLoanTarget::Place(root) = left.origin() else {
            panic!("actual common root");
        };
        assert!(root.is_root() && root.root().source_unit() == q);
        assert_eq!(left.origin(), right.origin());
        assert_ne!(left.binding(), right.binding());
        let span_of = |id: UnitExpressionId| {
            assert_eq!(id.source_unit(), q);
            sources
                .slice(app.ast().expressions().get(id.expression()).unwrap().span())
                .unwrap()
        };
        let mut leases = Vec::new();
        let mut provider = None;
        for (label, row) in [("take", left), ("drop", right)] {
            assert_eq!(row.binding().source_unit(), q);
            let lease = row.source_loan().unwrap();
            assert_eq!(lease.call(), row.initializer());
            assert_eq!(span_of(lease.argument()), "xs");
            let UnitCallTarget::Declaration(target) =
                types.types().call(lease.call()).unwrap().target()
            else {
                panic!("actual complementary declared provider");
            };
            let declaration = names
                .names()
                .index()
                .declarations()
                .iter()
                .find(|decl| decl.id() == target)
                .unwrap();
            assert_eq!(declaration.name(), label);
            assert_ne!(declaration.source_unit(), q);
            if let Some(other) = provider {
                assert_eq!(declaration.source_unit(), other);
            } else {
                provider = Some(declaration.source_unit());
            }
            let exact_loans: Vec<_> = owned
                .loans()
                .iter()
                .filter(|row| row.call() == lease.call() && row.argument() == lease.argument())
                .collect();
            let [active] = exact_loans.as_slice() else {
                panic!("one exact backing loan per descriptor");
            };
            assert_eq!(active.target(), row.origin());
            assert_eq!(active.kind(), LoanKind::Shared);
            leases.push(lease);
        }
        assert_ne!(leases[0].call(), leases[1].call());
        assert_ne!(leases[0].argument(), leases[1].argument());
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
            .filter(|row| row.target() == UnitDropTarget::Named(root.root()))
            .map(|row| row.point())
            .collect();
        assert_eq!(ends, [right.binding(), left.binding()]);
        assert_eq!(drops, [point]);
        for (binding, observer) in [
            (left.binding(), "observe(left)"),
            (right.binding(), "observe(right)"),
        ] {
            let normal: Vec<_> = owned
                .borrow_results()
                .ends()
                .iter()
                .filter(|row| row.binding() == binding && row.point() != point)
                .map(|row| row.point())
                .collect();
            let [UnitDropPoint::AfterStatement(statement)] = normal.as_slice() else {
                panic!("one actual observer-specific End");
            };
            let lang_frontend::parser::Statement::Expression { expression } = app
                .ast()
                .statements()
                .get(statement.statement())
                .unwrap()
                .payload()
            else {
                panic!("actual observer");
            };
            assert_eq!(
                span_of(UnitExpressionId::new(statement.source_unit(), *expression)),
                observer
            );
        }
        let moves: Vec<_> = owned
            .value_deliveries()
            .iter()
            .filter(|row| {
                row.call().source_unit() == q
                    && row.kind() == UnitValueDeliveryKind::Move
                    && row.place().is_some_and(|place| place.is_root())
            })
            .map(|row| (span_of(row.call()), row.place().unwrap().root()))
            .collect();
        assert_eq!(moves, [("consume(xs)", root.root())]);
        assert!(owned.validate().is_ok());
    }
}
