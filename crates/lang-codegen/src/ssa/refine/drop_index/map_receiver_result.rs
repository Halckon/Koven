//! One Unit-scoped index for MBC01; duplicate source/receiver/propagation identities fail closed.
use super::{
    BorrowUseKey, HashMap, OnceCell, RefCell, RefineDropIndex, SourceId, SynchronousBorrowUse,
    UnitExpressionId,
};
use lang_frontend::{
    name_resolution::SourceUnitId,
    ownership_checking::UnitReceiverOwnershipFact,
    parser::{Expression, ParsedFile},
    type_checking::{CompilationUnitTypes, UnitMapRequireValueDescriptor},
};

#[derive(Default)]
pub(super) struct Rows {
    uses: HashMap<BorrowUseKey, Option<usize>>,
    receivers: HashMap<UnitExpressionId, Option<usize>>,
}
type Propagations = HashMap<UnitExpressionId, Option<UnitExpressionId>>;
#[derive(Default)]
pub(super) struct Index {
    rows: OnceCell<Rows>,
    requires: OnceCell<HashMap<UnitExpressionId, Option<UnitMapRequireValueDescriptor>>>,
    with_actions: OnceCell<HashMap<UnitExpressionId, Option<usize>>>,
    with_receivers: OnceCell<HashMap<UnitExpressionId, Option<usize>>>,
    with_origins: OnceCell<HashMap<UnitExpressionId, Option<usize>>>,
    propagations: RefCell<HashMap<(SourceUnitId, SourceId), Propagations>>,
}

impl RefineDropIndex {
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
