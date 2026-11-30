//! Original constant String prefix cleanup contracts across control transfers.
use lang_frontend::ownership_checking::{UnitDropPoint, UnitDropTarget};

pub(super) fn binary(source: &str, left: &str, transfers: usize, normal: usize) {
    for rooted in [false, true] {
        let (sources, _, owned) = super::unit_materialization::checked(source, rooted);
        let drops = owned
            .ownership()
            .drops()
            .iter()
            .filter(|drop| {
                matches!(drop.target(), UnitDropTarget::Temporary(_))
                    && sources.slice(drop.value_origin()).unwrap() == left
            })
            .collect::<Vec<_>>();
        assert_eq!(
            drops
                .iter()
                .filter(|drop| matches!(drop.point(), UnitDropPoint::ControlTransfer(_)))
                .count(),
            transfers,
            "{source}: {drops:?}"
        );
        assert_eq!(
            drops
                .iter()
                .filter(|drop| matches!(drop.point(), UnitDropPoint::AfterBinaryOperands(_)))
                .count(),
            normal,
            "{source}: {drops:?}"
        );
        assert_eq!(
            drops.len(),
            transfers + normal,
            "{source}: no extra cleanup"
        );
    }
}

pub(super) fn interpolation(source: &str, transfers: usize, normal: usize) {
    for rooted in [false, true] {
        let (sources, _, owned) = super::unit_materialization::checked(source, rooted);
        let drops = owned
            .ownership()
            .drops()
            .iter()
            .filter(|drop| sources.slice(drop.value_origin()).unwrap() == "TEXT")
            .collect::<Vec<_>>();
        assert_eq!(
            drops
                .iter()
                .filter(|drop| matches!(drop.point(), UnitDropPoint::ControlTransfer(_)))
                .count(),
            transfers,
            "{source}: {drops:?}"
        );
        assert_eq!(
            drops
                .iter()
                .filter(|drop| matches!(drop.point(), UnitDropPoint::AfterExpression(_)))
                .count(),
            normal,
            "{source}: {drops:?}"
        );
        assert_eq!(drops.len(), transfers + normal);
    }
}

pub(super) fn compare_constant_and_literal(body: &str, control_exit: bool, borrow: bool) {
    use lang_frontend::ownership_checking::ConstEnabledOwnedUnit;
    use lang_frontend::source::SourceMap;
    use std::mem::discriminant;

    let source = format!(
        "const val TEXT = \"hi\"\nfun stop(): Nothing = stop()\nfun view(text: String, number: Int): Unit {{}}\nfun take(own text: String, number: Int): Unit {{}}\nfun use(flag: Boolean): Unit {{ {body} }}"
    );
    let snapshot = |sources: &SourceMap, owned: &ConstEnabledOwnedUnit| {
        let normalize = |span| sources.slice(span).unwrap().replace("TEXT", "\"hi\"");
        let owned = owned.ownership();
        let drops = owned
            .drops()
            .iter()
            .map(|drop| {
                (
                    discriminant(&drop.point()),
                    discriminant(&drop.target()),
                    normalize(drop.value_origin()),
                    drop.is_conditional_temporary(),
                )
            })
            .collect::<Vec<_>>();
        let loans = owned
            .loans()
            .iter()
            .map(|loan| {
                (
                    loan.kind(),
                    discriminant(loan.target()),
                    normalize(loan.begin_span()),
                    normalize(loan.end_span()),
                )
            })
            .collect::<Vec<_>>();
        // Direct-call loan-end observations are a bounded operand slice:
        // a constant Name is not classified as a literal String. The actual
        // temporary cleanup boundary and synchronous loan are checked above.
        (drops, loans)
    };
    for rooted in [false, true] {
        let (constant_sources, _, constant) =
            super::unit_materialization::checked(&source.replace("VALUE", "TEXT"), rooted);
        let (literal_sources, _, literal) =
            super::unit_materialization::checked(&source.replace("VALUE", "\"hi\""), rooted);
        assert_eq!(
            snapshot(&constant_sources, &constant),
            snapshot(&literal_sources, &literal),
            "{body}"
        );
        assert!(!constant.materializations().is_empty());
        assert!(literal.materializations().is_empty());
        let owned = constant.ownership();
        assert_eq!(
            owned
                .loans()
                .iter()
                .filter(|loan| loan
                    .parameter_span()
                    .is_some_and(|span| constant_sources.slice(span) == Ok("text: String")))
                .count(),
            usize::from(borrow),
        );
        let normal = owned
            .drops()
            .iter()
            .filter(|drop| {
                matches!(drop.point(), UnitDropPoint::CallReturn(_))
                    && matches!(drop.target(), UnitDropTarget::Temporary(_))
            })
            .count();
        assert_eq!(normal, usize::from(borrow), "{body}: {:?}", owned.drops());
        let exits = owned
            .drops()
            .iter()
            .filter(|drop| matches!(drop.point(), UnitDropPoint::ControlTransfer(_)))
            .count();
        assert_eq!(
            exits,
            usize::from(control_exit),
            "{body}: {:?}",
            owned.drops()
        );
    }
}
