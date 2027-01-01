//! One Unit-scoped index for MBC01; duplicate source/receiver/propagation identities fail closed.
use super::{
    BorrowUseKey, HashMap, OnceCell, RefCell, RefineDropIndex, SourceId, SynchronousBorrowUse,
    UnitExpressionId,
};
use lang_frontend::{
    name_resolution::{DeclarationId, SourceUnitId, UnitSymbolId, ValidatedCompilationUnitNames},
    ownership_checking::UnitReceiverOwnershipFact,
    parser::{Expression, Item, NameMarker, ParsedFile, VariableKind},
    source::Span,
    type_checking::{CompilationUnitTypes, UnitMapRequireValueDescriptor, UnitTypeId},
};

#[derive(Default)]
pub(super) struct Rows {
    uses: HashMap<BorrowUseKey, Option<usize>>,
    receivers: HashMap<UnitExpressionId, Option<usize>>,
}
type Propagations = HashMap<UnitExpressionId, Option<UnitExpressionId>>;
type PrimaryFields = HashMap<UnitSymbolId, Option<UnitTypeId>>;

fn primary_field_rows(
    primary: impl IntoIterator<Item = (Span, bool)>,
    typed: impl IntoIterator<Item = (UnitSymbolId, UnitTypeId, Span)>,
    source: SourceId,
    unit: SourceUnitId,
) -> PrimaryFields {
    let key = |span: Span| (span.start(), span.end());
    let mut primary_spans = HashMap::new();
    for (span, immutable) in primary {
        if span.source_id() == source {
            primary_spans
                .entry(key(span))
                .and_modify(|prior| *prior = None)
                .or_insert(Some(immutable));
        }
    }
    let fields: Vec<_> = typed.into_iter().collect();
    let mut counts = HashMap::new();
    for &(_, _, span) in &fields {
        if span.source_id() == source {
            *counts.entry(key(span)).or_insert(0usize) += 1;
        }
    }
    let mut rows = PrimaryFields::new();
    for (symbol, ty, span) in fields {
        let candidate = (symbol.source_unit() == unit
            && span.source_id() == source
            && primary_spans.get(&key(span)) == Some(&Some(true))
            && counts.get(&key(span)) == Some(&1))
        .then_some(ty);
        rows.entry(symbol)
            .and_modify(|prior| *prior = None)
            .or_insert(candidate);
    }
    rows
}
#[derive(Default)]
pub(super) struct Index {
    rows: OnceCell<Rows>,
    requires: OnceCell<HashMap<UnitExpressionId, Option<UnitMapRequireValueDescriptor>>>,
    with_actions: OnceCell<HashMap<UnitExpressionId, Option<usize>>>,
    with_receivers: OnceCell<HashMap<UnitExpressionId, Option<usize>>>,
    with_origins: OnceCell<HashMap<UnitExpressionId, Option<usize>>>,
    with_primary_fields: RefCell<HashMap<(SourceUnitId, SourceId, DeclarationId), PrimaryFields>>,
    propagations: RefCell<HashMap<(SourceUnitId, SourceId), Propagations>>,
}

impl RefineDropIndex {
    pub(in crate::ssa::refine) fn mbc02_primary_val_type(
        &self,
        typed: &CompilationUnitTypes,
        names: &ValidatedCompilationUnitNames,
        parsed: &ParsedFile,
        unit: SourceUnitId,
        declaration: DeclarationId,
        field: UnitSymbolId,
    ) -> Option<UnitTypeId> {
        let source = parsed.source_id();
        let row = names
            .names()
            .index()
            .declarations()
            .get(declaration.index())?;
        if row.id() != declaration
            || row.source_unit() != unit
            || row.name_span().source_id() != source
            || field.source_unit() != unit
        {
            return None;
        }
        let mut cache = self.map_receiver.with_primary_fields.borrow_mut();
        let fields = cache.entry((unit, source, declaration)).or_insert_with(|| {
            let Some(nominal) = typed
                .signatures()
                .declaration(declaration)
                .and_then(|row| row.nominal())
            else {
                return PrimaryFields::new();
            };
            let Ok(node) = parsed.ast().items().get(row.root()) else {
                return PrimaryFields::new();
            };
            let Item::Classifier(classifier) = node.payload() else {
                return PrimaryFields::new();
            };
            let Some(primary) = &classifier.primary_constructor else {
                return PrimaryFields::new();
            };
            primary_field_rows(
                primary.fields.iter().filter_map(|field| {
                    let NameMarker::Present(span) = field.name else {
                        return None;
                    };
                    Some((span, field.kind == VariableKind::Val))
                }),
                nominal
                    .fields()
                    .iter()
                    .map(|signature| (signature.symbol(), signature.ty(), signature.span())),
                source,
                unit,
            )
        });
        fields.get(&field).copied().flatten()
    }
    pub(in crate::ssa::refine) fn mbc02_action<'a>(
        &self,
        typed: &'a CompilationUnitTypes,
        action: UnitExpressionId,
    ) -> Option<
        &'a lang_frontend::type_checking::MapWithValueDescriptor<
            UnitExpressionId,
            lang_frontend::type_checking::UnitTypeId,
        >,
    > {
        let records = typed.map_with_values();
        let rows = self.map_receiver.with_actions.get_or_init(|| {
            let mut rows = HashMap::new();
            let mut queries = HashMap::new();
            for (index, row) in records.iter().enumerate() {
                rows.entry(row.action())
                    .and_modify(|old| *old = None)
                    .or_insert(Some(index));
                queries
                    .entry(row.expression())
                    .and_modify(|old| *old = None)
                    .or_insert(Some(index));
            }
            for row in records {
                if queries.get(&row.expression()).is_none_or(Option::is_none) {
                    rows.insert(row.action(), None);
                }
            }
            rows
        });
        let row = records.get((*rows.get(&action)?)?)?;
        (row.action() == action).then_some(row)
    }
    pub(in crate::ssa::refine) fn mbc02_origin<'a>(
        &self,
        records: &'a [lang_frontend::ownership_checking::UnitCallableOriginFact],
        action: UnitExpressionId,
    ) -> Option<&'a lang_frontend::ownership_checking::UnitCallableOriginFact> {
        let rows = self.map_receiver.with_origins.get_or_init(|| {
            let mut rows = HashMap::new();
            for (index, row) in records.iter().enumerate() {
                rows.entry(row.expression())
                    .and_modify(|old| *old = None)
                    .or_insert(Some(index));
            }
            rows
        });
        let row = records.get((*rows.get(&action)?)?)?;
        (row.expression() == action).then_some(row)
    }
    pub(in crate::ssa::refine) fn mbc02_receiver<'a>(
        &self,
        records: &'a [UnitReceiverOwnershipFact],
        call: UnitExpressionId,
    ) -> Option<&'a UnitReceiverOwnershipFact> {
        let rows = self.map_receiver.with_receivers.get_or_init(|| {
            let mut rows = HashMap::new();
            for (index, row) in records.iter().enumerate() {
                rows.entry(row.call())
                    .and_modify(|old| *old = None)
                    .or_insert(Some(index));
            }
            rows
        });
        let row = records.get((*rows.get(&call)?)?)?;
        (row.call() == call).then_some(row)
    }
    fn map_receiver_requires(
        &self,
        typed: &CompilationUnitTypes,
    ) -> &HashMap<UnitExpressionId, Option<UnitMapRequireValueDescriptor>> {
        self.map_receiver.requires.get_or_init(|| {
            let mut rows = HashMap::new();
            for row in typed.map_require_values() {
                rows.entry(row.expression())
                    .and_modify(|old| *old = None)
                    .or_insert(Some(*row));
            }
            rows
        })
    }
    pub(in crate::ssa::refine) fn map_receiver_require(
        &self,
        inner: UnitExpressionId,
        typed: &CompilationUnitTypes,
    ) -> Option<UnitMapRequireValueDescriptor> {
        *self.map_receiver_requires(typed).get(&inner)?
    }
    pub(in crate::ssa::refine) fn map_receiver_require_present(
        &self,
        inner: UnitExpressionId,
        typed: &CompilationUnitTypes,
    ) -> bool {
        self.map_receiver_requires(typed).contains_key(&inner)
    }
    pub(in crate::ssa::refine) fn map_receiver_rows<'a>(
        &self,
        call: UnitExpressionId,
        inner: UnitExpressionId,
        uses: &'a [SynchronousBorrowUse],
        receivers: &'a [UnitReceiverOwnershipFact],
    ) -> Option<(&'a SynchronousBorrowUse, &'a UnitReceiverOwnershipFact)> {
        if uses.is_empty() {
            return None;
        }
        let rows = self.map_receiver.rows.get_or_init(|| {
            let mut rows = Rows::default();
            for (i, row) in uses.iter().enumerate() {
                rows.uses
                    .entry((row.call(), row.argument()))
                    .and_modify(|old| *old = None)
                    .or_insert(Some(i));
            }
            for (i, row) in receivers.iter().enumerate() {
                rows.receivers
                    .entry(row.call())
                    .and_modify(|old| *old = None)
                    .or_insert(Some(i));
            }
            rows
        });
        Some((
            uses.get((*rows.uses.get(&(call, inner))?)?)?,
            receivers.get((*rows.receivers.get(&call)?)?)?,
        ))
    }
    pub(in crate::ssa::refine) fn map_receiver_propagation(
        &self,
        call: UnitExpressionId,
        parsed: &ParsedFile,
        unit: SourceUnitId,
        typed: &CompilationUnitTypes,
    ) -> Option<UnitExpressionId> {
        if call.source_unit() != unit {
            return None;
        }
        let mut sources = self.map_receiver.propagations.borrow_mut();
        let rows = sources
            .entry((unit, parsed.source_id()))
            .or_insert_with(|| {
                let mut rows = Propagations::new();
                for (expression, node) in parsed.ast().expressions().iter() {
                    let Expression::Propagate { value, .. } = node.payload() else {
                        continue;
                    };
                    let id = UnitExpressionId::new(unit, expression);
                    let Some(proof) = typed.result_propagation(id) else {
                        continue;
                    };
                    let operand = UnitExpressionId::new(unit, *value);
                    if proof.operand() != operand {
                        continue;
                    }
                    rows.entry(operand)
                        .and_modify(|old| *old = None)
                        .or_insert(Some(id));
                }
                rows
            });
        *rows.get(&call)?
    }
}

#[test]
fn mbc02_primary_field_index_refuses_duplicate_typed_and_authored_rows() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    let unit = UnitSource::analyze(
        "mbc02-field-index.ko",
        "value class V(val first: String, var second: String)
fun entry(): Unit {}",
    )
    .unwrap();
    unit.assert_frontend_clean();
    let names = unit.names();
    let decl = names
        .names()
        .index()
        .declarations()
        .iter()
        .find(|row| row.name() == "V")
        .unwrap();
    let nominal = unit
        .types()
        .signatures()
        .declaration(decl.id())
        .unwrap()
        .nominal()
        .unwrap();
    let [first, second] = nominal.fields() else {
        panic!("two actual fields");
    };
    let parsed = unit.parsed();
    let source = parsed.source_id();
    let a = (first.symbol(), first.ty(), first.span());
    let b = (second.symbol(), second.ty(), second.span());
    let primary = [(first.span(), true), (second.span(), false)];
    let index = RefineDropIndex::default();
    for _ in 0..12 {
        assert_eq!(
            index.mbc02_primary_val_type(
                unit.types(),
                names,
                parsed,
                decl.source_unit(),
                decl.id(),
                a.0
            ),
            Some(a.1)
        );
        assert_eq!(
            index.mbc02_primary_val_type(
                unit.types(),
                names,
                parsed,
                decl.source_unit(),
                decl.id(),
                b.0
            ),
            None
        );
    }
    assert_eq!(index.map_receiver.with_primary_fields.borrow().len(), 1);
    assert_eq!(
        primary_field_rows(
            [primary[0], primary[0], primary[1]],
            [a, b],
            source,
            decl.source_unit()
        )[&a.0],
        None
    );
    assert_eq!(
        primary_field_rows(primary, [a, a, b], source, decl.source_unit())[&a.0],
        None
    );
    assert_eq!(
        primary_field_rows(primary, [a, (b.0, b.1, a.2)], source, decl.source_unit())[&a.0],
        None
    );
}
