//! Shared control-flow frames and outcomes used by structured lowering.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) enum Lowered {
    Value(Slot),
    Unit,
    Diverged,
}

/// Jump targets of one loop; views above `views` belong to its iteration.
#[derive(Clone, Copy, Debug)]
pub(super) struct LoopFrame {
    pub(super) statement: UnitStatementId,
    pub(super) continue_target: BlockRef,
    pub(super) exit: BlockRef,
    pub(super) loans: usize,
    pub(super) index_loans: usize,
    pub(super) broken: bool,
    pub(super) seq_for: Option<SeqForFrame>,
    pub(super) map_for: Option<MapForFrame>,
}

/// Active sequential-container or `RangeView` `for` provider loans and cursor slots.
#[derive(Clone, Copy, Debug)]
pub(super) struct SeqForFrame {
    pub(super) source_loan: Slot,
    /// A local field owner is borrowed until the provider has returned its field loan.
    pub(super) field_parent: Option<Slot>,
    /// 来源借自判空视图时的那个视图；须在 `source_loan` 之后归还。
    pub(super) source_view: Option<Slot>,
    pub(super) elem_loan: Slot,
    pub(super) cursor: Slot,
    pub(super) step: Slot,
    pub(super) int_ty: SsaTypeId,
    pub(super) range_source: Option<ExpressionId>,
}

/// Active `Map` / `MutableMap` `for` provider loans and cursor slots.
#[derive(Clone, Copy, Debug)]
pub(super) struct MapForFrame {
    pub(super) source_loan: Slot,
    /// 同 [`SeqForFrame::source_view`]。
    pub(super) source_view: Option<Slot>,
    pub(super) key_binding: UnitSymbolId,
    pub(super) value_binding: UnitSymbolId,
    pub(super) key_loan: Slot,
    pub(super) value_loan: Slot,
    pub(super) cursor: Slot,
    pub(super) cursor_ty: SsaTypeId,
}

/// A shared proof view of a MoveOnly nullable binding's inner value.
#[derive(Clone, Copy, Debug)]
pub(super) struct View {
    pub(super) symbol: UnitSymbolId,
    pub(super) slot: Slot,
    pub(super) target: BlockRef,
    /// Exact backing loan for a nullable If proof from borrowed storage.
    pub(super) borrowed_source: Option<Slot>,
    /// A nullable When proof retains its actual control and owner, never just a name.
    pub(super) when_scope: Option<(UnitExpressionId, Slot)>,
    /// 视图激活时外围的循环层数；跳出循环时据此只归还循环内的视图。
    pub(super) loop_depth: usize,
}

// Untagged historical paths retain their symbol-based cleanup contract.
// Tagged proofs are tied to the actual source even if a symbol has another generation.
pub(super) fn matches_view_backing(ending: Option<Slot>, proof: Option<Slot>) -> bool {
    match (ending, proof) {
        (Some(expected), Some(actual)) => actual == expected,
        _ => true,
    }
}

#[cfg(test)]
#[test]
fn borrowed_if_proof_only_matches_its_ending_backing_generation() {
    assert!(matches_view_backing(Some(Slot(7)), Some(Slot(7))));
    assert!(!matches_view_backing(Some(Slot(7)), Some(Slot(8))));
    assert!(matches_view_backing(Some(Slot(7)), None));
    assert!(matches_view_backing(None, Some(Slot(8))));
}
