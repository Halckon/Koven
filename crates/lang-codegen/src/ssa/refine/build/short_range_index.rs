//! Keep the qualified-expression and protecting-loan lookups in one snapshot.
use super::{BTreeMap, BTreeSet, Slot, UnitExpressionId};

type RangeSlots = (Slot, Slot, Vec<Slot>);

#[derive(Clone, Default)]
pub(super) struct ShortRanges {
    by_expression: BTreeMap<UnitExpressionId, RangeSlots>,
    by_protector: BTreeMap<Slot, BTreeSet<UnitExpressionId>>,
}

impl ShortRanges {
    pub(super) fn insert(&mut self, expression: UnitExpressionId, slots: RangeSlots) {
        let protector = slots.1;
        if let Some((_, previous, _)) = self.by_expression.insert(expression, slots)
            && previous != protector
        {
            let expressions = self.by_protector.get_mut(&previous).unwrap();
            expressions.remove(&expression);
            if expressions.is_empty() {
                self.by_protector.remove(&previous);
            }
        }
        self.by_protector
            .entry(protector)
            .or_default()
            .insert(expression);
    }

    pub(super) fn get(&self, expression: &UnitExpressionId) -> Option<&RangeSlots> {
        self.by_expression.get(expression)
    }

    pub(super) fn contains_key(&self, expression: &UnitExpressionId) -> bool {
        self.by_expression.contains_key(expression)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.by_expression.is_empty()
    }

    pub(super) fn len(&self) -> usize {
        self.by_expression.len()
    }

    pub(super) fn view_protected_by(&self, protector: Slot) -> Option<Slot> {
        // Preserve the prior expression-order tie-break if a protector ever
        // names multiple descriptors. Missing ordinary loans do not scan history.
        let expression = self.by_protector.get(&protector)?.first()?;
        Some(self.by_expression.get(expression)?.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;

    #[test]
    fn protecting_slot_index_preserves_replacement_order_and_branch_snapshot() {
        let unit = UnitSource::analyze(
            "short-range-index.ko",
            "fun main(): Unit { val a = 1; val b = 2 }",
        )
        .unwrap();
        let [source] = unit.names().names().source_units() else {
            panic!("one source");
        };
        let mut expressions = unit
            .parsed()
            .ast()
            .expressions()
            .iter()
            .map(|(id, _)| UnitExpressionId::new(source.source_unit(), id))
            .collect::<Vec<_>>();
        expressions.sort_unstable();
        let [first, second] = expressions[..2] else {
            unreachable!();
        };
        let mut ranges = ShortRanges::default();
        ranges.insert(second, (Slot(20), Slot(30), vec![Slot(40)]));
        ranges.insert(first, (Slot(10), Slot(30), vec![]));
        assert_eq!(ranges.view_protected_by(Slot(30)), Some(Slot(10)));
        let snapshot = ranges.clone();
        ranges.insert(first, (Slot(11), Slot(31), vec![]));
        assert_eq!(ranges.view_protected_by(Slot(30)), Some(Slot(20)));
        assert_eq!(ranges.view_protected_by(Slot(31)), Some(Slot(11)));
        ranges.insert(second, (Slot(21), Slot(32), vec![]));
        assert_eq!(ranges.view_protected_by(Slot(30)), None);
        assert_eq!(snapshot.view_protected_by(Slot(30)), Some(Slot(10)));
        assert_eq!(snapshot.view_protected_by(Slot(31)), None);
        assert_eq!(
            snapshot.get(&second),
            Some(&(Slot(20), Slot(30), vec![Slot(40)]))
        );
    }
}
