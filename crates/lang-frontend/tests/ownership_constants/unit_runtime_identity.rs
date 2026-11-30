//! Constant declarations do not become runtime loan or capture identities.
use lang_frontend::ownership_checking::{UnitDropPoint, UnitDropTarget, UnitLoanTarget};

pub(super) fn repeated(text: &str) {
    for rooted in [false, true] {
        let (_, _, owned) = super::unit_materialization::checked(text, rooted);
        // Dependency reads have no runtime effects; each executed read has its own owner.
        assert_eq!(owned.ownership().loans().len(), 3);
        let mut owners = Vec::new();
        for loan in owned.ownership().loans() {
            let UnitLoanTarget::Temporary(owner) = loan.target() else {
                panic!("constant declaration must not be borrowed: {loan:?}");
            };
            if !owners.contains(owner) {
                owners.push(*owner);
            }
            assert_eq!(
                owned
                    .ownership()
                    .drops()
                    .iter()
                    .filter(|drop| {
                        drop.target() == UnitDropTarget::Temporary(*owner)
                            && drop.point() == UnitDropPoint::CallReturn(loan.call())
                    })
                    .count(),
                1
            );
        }
        assert_eq!(owners.len(), 3);
        assert_eq!(owned.ownership().drops().len(), 3);
        assert!(owned.ownership().captures().is_empty());
    }
}

pub(super) fn delivery(text: &str) {
    for rooted in [false, true] {
        let (_, _, owned) = super::unit_materialization::checked(text, rooted);
        assert!(owned.ownership().loans().is_empty());
        assert!(owned.ownership().drops().is_empty());
        assert!(owned.ownership().captures().is_empty());
    }
}

pub(super) fn closure(text: &str) {
    for rooted in [false, true] {
        let (_, _, owned) = super::unit_materialization::checked(text, rooted);
        assert!(owned.ownership().captures().is_empty());
        assert!(owned.ownership().loans().is_empty());
    }
}

#[test]
fn constant_temporary_normalization_preserves_source_owner_identity() {
    use lang_frontend::{
        ownership_checking::ConstantMaterializationKind, type_checking::UnitExpressionId,
    };
    for (text, normal) in [
        (
            "const val TEXT = \"hi\"\nfun view(text: String): Unit {}\nfun run(): Unit { val used = view((TEXT)) }",
            true,
        ),
        (
            "const val TEXT = \"hi\"\nfun consume(own text: String, done: Unit): Unit {}\nfun run(): Unit { consume((TEXT), return) }",
            false,
        ),
    ] {
        for rooted in [false, true] {
            let (sources, _, owned) = super::unit_materialization::checked(text, rooted);
            let [materialization] = owned.materializations() else {
                panic!("nested groups must not materialize a second value");
            };
            assert_eq!(
                materialization.kind(),
                ConstantMaterializationKind::StringTemporary
            );
            let value = materialization.descriptor().expression();
            let inner = owned.ownership();
            let [drop] = inner
                .drops()
                .iter()
                .filter(|drop| matches!(drop.target(), UnitDropTarget::Temporary(_)))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one temporary cleanup for the materialized value");
            };
            assert_eq!(drop.target(), UnitDropTarget::Temporary(value));
            assert!(!drop.is_conditional_temporary());
            let physical = drop.value_origin().source_id();
            let parsed = super::parser_test_assertions::parse_file_twice(
                &sources,
                physical,
                "grouped constant normalization",
            );
            let expression = |expected| {
                let mut matches = parsed
                    .ast()
                    .expressions()
                    .iter()
                    .filter(|(_, node)| sources.slice(node.span()) == Ok(expected));
                let (id, _) = matches.next().expect("original expression");
                assert!(matches.next().is_none());
                UnitExpressionId::new(value.source_unit(), id)
            };
            if normal {
                let call = expression("view((TEXT))");
                assert_eq!(drop.point(), UnitDropPoint::CallReturn(call));
                let [loan] = inner.loans() else {
                    panic!("one actual shared String argument loan");
                };
                assert_eq!(loan.call(), call);
                assert_eq!(loan.target(), &UnitLoanTarget::Temporary(value));
            } else {
                assert_eq!(
                    drop.point(),
                    UnitDropPoint::ControlTransfer(expression("return"))
                );
                assert!(inner.loans().is_empty());
            }
        }
    }
}
