//! One ordinary preflight index for actual call prefixes. Preserve the entire
//! origin selector and consumption source; do not use storage-root overlap.
use super::*;
use lang_frontend::ownership_checking::{RangeUseFact, RangeUseSite, UnitOwnershipPlace};
use std::collections::BTreeMap;

type Row = RangeUseFact<UnitExpressionId, UnitLoanTarget>;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Selector<'a> {
    Place(&'a UnitOwnershipPlace),
    Receiver(DeclarationId),
    Temporary(UnitExpressionId),
}

impl<'a> From<&'a UnitLoanTarget> for Selector<'a> {
    fn from(target: &'a UnitLoanTarget) -> Self {
        match target {
            UnitLoanTarget::Place(place) => Self::Place(place),
            UnitLoanTarget::This(receiver) => Self::Receiver(*receiver),
            UnitLoanTarget::Temporary(temporary) => Self::Temporary(*temporary),
        }
    }
}

#[derive(Default)]
pub(super) struct CallPrefixes<'a>(BTreeMap<(SourceUnitId, Selector<'a>), Vec<UnitExpressionId>>);

impl<'a> CallPrefixes<'a> {
    pub(super) fn build(rows: &'a [Row]) -> Self {
        let mut result = Self::default();
        for row in rows {
            #[cfg(test)]
            super::prefix_scan_work::visit(1);
            if let RangeUseSite::Call(call) = row.site() {
                result
                    .0
                    .entry((call.source_unit(), row.origin().into()))
                    .or_default()
                    .push(call);
            }
        }
        result
    }

    pub(super) fn matching<'key>(
        &'key self,
        source: SourceUnitId,
        origin: &'key UnitLoanTarget,
    ) -> &'key [UnitExpressionId] {
        self.0
            .get(&(source, origin.into()))
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
}

/// Preserve the old one-off walk when Compatibility asks only for its
/// legacy diagnostic outside ordinary preflight.
pub(super) fn walk_matching(
    rows: &[Row],
    source: SourceUnitId,
    origin: &UnitLoanTarget,
) -> Vec<UnitExpressionId> {
    rows.iter()
        .filter_map(|row| {
            #[cfg(test)]
            super::prefix_scan_work::visit(1);
            match row.site() {
                RangeUseSite::Call(call)
                    if call.source_unit() == source && row.origin() == origin =>
                {
                    Some(call)
                }
                _ => None,
            }
        })
        .collect()
}
