//! Shared membership of forbidden typed construction/ownership-primitive
//! sites for the narrow R05 inspect proof. One immutable Unit, one index.
use super::{HashSet, RefineDropIndex};
use lang_frontend::type_checking::{CompilationUnitTypes, UnitExpressionId};

fn effect_sites(
    constructions: impl Iterator<Item = UnitExpressionId>,
    primitives: impl Iterator<Item = UnitExpressionId>,
) -> HashSet<UnitExpressionId> {
    // The proof needs *absence*, not a selected descriptor. Any row at the
    // exact source-qualified key, including duplicated rows, rejects it.
    constructions.chain(primitives).collect()
}

impl RefineDropIndex {
    pub(in crate::ssa::refine) fn r05_typed_effect_present(
        &self,
        typed: &CompilationUnitTypes,
        expression: UnitExpressionId,
    ) -> bool {
        self.r05_typed_effects
            .get_or_init(|| {
                effect_sites(
                    typed.constructions().iter().map(|row| row.expression()),
                    typed
                        .ownership_primitives()
                        .iter()
                        .map(|row| row.expression()),
                )
            })
            .contains(&expression)
    }
}

#[test]
fn r05_typed_effect_membership_preserves_any_row_and_absence() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    let unit = UnitSource::analyze(
        "r05-typed-index.ko",
        "class P(val x: Int)\nfun main(): Unit { val p = P(1); var n = 7; val old = replace(&n, 2); if (p.x == old) { println(\"ok\") } }",
    ).unwrap();
    unit.assert_frontend_clean();
    let typed = unit.types();
    let [construction] = typed.constructions() else {
        panic!("one actual construction");
    };
    let [primitive] = typed.ownership_primitives() else {
        panic!("one actual primitive");
    };
    let [projection] = typed.aggregate_projections() else {
        panic!("one actual projection");
    };
    let c = construction.expression();
    let p = primitive.expression();
    let absent = projection.expression();
    assert_ne!(c, p);
    assert_ne!(c, absent);
    assert_ne!(p, absent);
    let index = RefineDropIndex::default();
    for _ in 0..3 {
        for id in [c, p, absent] {
            assert_eq!(
                index.r05_typed_effect_present(typed, id),
                typed.construction(id).is_some() || typed.ownership_primitive(id).is_some()
            );
        }
    }
    assert!(index.r05_typed_effect_present(typed, c));
    assert!(index.r05_typed_effect_present(typed, p));
    assert!(!index.r05_typed_effect_present(typed, absent));
    let duplicated = effect_sites([c, c, p].into_iter(), [p, p].into_iter());
    assert!(duplicated.contains(&c) && duplicated.contains(&p));
    assert!(!duplicated.contains(&absent));
}
