//! Exact typed identities for the new narrow R06 proof. Build each lazy
//! index once for this immutable Unit; duplicate descriptor keys fail closed.
use super::{HashMap, RefineDropIndex};
use lang_frontend::type_checking::{
    CompilationUnitTypes, UnitAggregateProjectionDescriptor, UnitConstructionDescriptor,
    UnitContainerConstructionDescriptor, UnitExpressionId, UnitMapRequireValueDescriptor,
};

pub(super) type Rows = HashMap<UnitExpressionId, Option<usize>>;

fn unique_rows(ids: impl Iterator<Item = UnitExpressionId>) -> Rows {
    let mut rows = Rows::new();
    for (ordinal, id) in ids.enumerate() {
        rows.entry(id)
            .and_modify(|prior| *prior = None)
            .or_insert(Some(ordinal));
    }
    rows
}

impl RefineDropIndex {
    pub(in crate::ssa::refine) fn r05_construction<'a>(
        &self,
        typed: &'a CompilationUnitTypes,
        expression: UnitExpressionId,
    ) -> Option<&'a UnitConstructionDescriptor> {
        let records = typed.constructions();
        let rows = self
            .r05_constructions
            .get_or_init(|| unique_rows(records.iter().map(|row| row.expression())));
        let row = records.get((*rows.get(&expression)?)?)?;
        (row.expression() == expression).then_some(row)
    }

    pub(in crate::ssa::refine) fn r06_projection<'a>(
        &self,
        typed: &'a CompilationUnitTypes,
        expression: UnitExpressionId,
    ) -> Option<&'a UnitAggregateProjectionDescriptor> {
        let records = typed.aggregate_projections();
        let rows = self
            .r06_projections
            .get_or_init(|| unique_rows(records.iter().map(|row| row.expression())));
        let row = records.get((*rows.get(&expression)?)?)?;
        (row.expression() == expression).then_some(row)
    }

    /// Absence is a stricter question than unique selection: ambiguous
    /// descriptor keys must also prevent a closed literal proof.
    pub(in crate::ssa::refine) fn r06_projection_present(
        &self,
        typed: &CompilationUnitTypes,
        expression: UnitExpressionId,
    ) -> bool {
        self.r06_projections
            .get_or_init(|| {
                unique_rows(
                    typed
                        .aggregate_projections()
                        .iter()
                        .map(|row| row.expression()),
                )
            })
            .contains_key(&expression)
    }

    /// Exact typed Map descriptor, including duplicate-key refusal, for the
    /// bounded current-receiver fallback. Reuse the immutable Unit index.
    pub(in crate::ssa::refine) fn r06_map_require_value<'a>(
        &self,
        typed: &'a CompilationUnitTypes,
        expression: UnitExpressionId,
    ) -> Option<&'a UnitMapRequireValueDescriptor> {
        let records = typed.map_require_values();
        let rows = self
            .r06_map_requires
            .get_or_init(|| unique_rows(records.iter().map(|row| row.expression())));
        let row = records.get((*rows.get(&expression)?)?)?;
        (row.expression() == expression).then_some(row)
    }

    pub(in crate::ssa::refine) fn r06_container<'a>(
        &self,
        typed: &'a CompilationUnitTypes,
        expression: UnitExpressionId,
    ) -> Option<&'a UnitContainerConstructionDescriptor> {
        let records = typed.container_constructions();
        let rows = self
            .r06_containers
            .get_or_init(|| unique_rows(records.iter().map(|row| row.expression())));
        let row = records.get((*rows.get(&expression)?)?)?;
        (row.expression() == expression).then_some(row)
    }
}

#[test]
fn r06_typed_index_retains_exact_actual_rows_and_refuses_duplicates() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    let unit = UnitSource::analyze(
        "r06-index.ko",
        "class P(val x: Int)\nfun main(): Unit { val p = P(1); val a = arrayOf(1); if (p.x == 1 && a.size == 1) { println(\"ok\") } }",
    ).unwrap();
    unit.assert_frontend_clean();
    let typed = unit.types();
    let index = RefineDropIndex::default();
    let [projection] = typed.aggregate_projections() else {
        panic!("one actual projection")
    };
    let [container] = typed.container_constructions() else {
        panic!("one actual container")
    };
    for _ in 0..3 {
        assert!(index.r06_projection_present(typed, projection.expression()));
        assert!(!index.r06_projection_present(typed, container.expression()));
        assert_eq!(
            index.r06_projection(typed, projection.expression()),
            Some(projection)
        );
        assert_eq!(
            index.r06_container(typed, container.expression()),
            Some(container)
        );
    }
    let ids = [
        projection.expression(),
        container.expression(),
        projection.expression(),
    ];
    let rows = unique_rows(ids.into_iter());
    assert_eq!(rows[&projection.expression()], None);
    assert_eq!(rows[&container.expression()], Some(1));
    // The exact lookup refuses an ambiguous key, but the closed literal
    // guard must not infer absence from that refusal.
    let ambiguous = RefineDropIndex::default();
    let duplicate = unique_rows([projection.expression(), projection.expression()].into_iter());
    ambiguous.r06_projections.set(duplicate).unwrap();
    assert_eq!(
        ambiguous.r06_projection(typed, projection.expression()),
        None
    );
    assert!(ambiguous.r06_projection_present(typed, projection.expression()));
    assert!(!ambiguous.r06_projection_present(typed, container.expression()));
}

#[test]
fn r05_typed_constructors_preserve_actual_distinct_rows_and_refuse_duplicates() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    let unit=UnitSource::analyze("r05-index.ko", "class P(val x: Int)\nclass Q(val x: Int)\nfun sink(own p: P, own q: Q): Unit {}\nfun main(): Unit { val p = P(1); val q = Q(2); sink(p, q); println(\"after\") }").unwrap();
    unit.assert_frontend_clean();
    let typed = unit.types();
    let [p, q] = typed.constructions() else {
        panic!("two actual nominal constructs")
    };
    assert_ne!(p.expression(), q.expression());
    let index = RefineDropIndex::default();
    for _ in 0..3 {
        assert_eq!(index.r05_construction(typed, p.expression()), Some(p));
        assert_eq!(index.r05_construction(typed, q.expression()), Some(q));
        assert_eq!(
            index.r05_construction(typed, p.arguments()[0].argument()),
            None
        );
    }
    let rows = unique_rows([p.expression(), q.expression(), p.expression()].into_iter());
    assert_eq!(rows[&p.expression()], None);
    assert_eq!(rows[&q.expression()], Some(1));
}
