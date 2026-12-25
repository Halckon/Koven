//! Merge the live proof slots supplied by continuing predecessor blocks.
use lang_frontend::source::Span;

use super::PredecessorBranch;
use crate::ssa::{
    lowering_support::LoweringError,
    refine::{
        body::{BlockRef, ROp},
        build::{Builder, frames::View},
    },
};

impl Builder<'_, '_> {
    /// Joins active views from reached branch predecessors at `join`.
    /// Non-common views in any predecessor end on that predecessor's edge before jumping.
    pub(in crate::ssa::refine::build) fn join_views(
        &mut self,
        predecessors: Vec<PredecessorBranch>,
        join: BlockRef,
        span: Span,
    ) -> Result<bool, LoweringError> {
        if predecessors.is_empty() {
            self.block = None;
            return Ok(false);
        }
        let mut common = Vec::new();
        if let Some(first) = predecessors.first() {
            for v in &first.views {
                if predecessors[1..]
                    .iter()
                    .all(|other| other.views.iter().any(|ov| ov.slot == v.slot))
                {
                    common.push(*v);
                }
            }
        }
        for pred in predecessors {
            self.block = Some(pred.block);
            self.dead = pred.dead;
            self.this_dead = pred.this_dead;
            self.dead_block = Some(pred.block);
            for v in pred.views.iter().rev() {
                if !common.iter().any(|cv| cv.slot == v.slot) {
                    self.push(ROp::BorrowEnd { loan: v.slot }, Vec::new(), span)?;
                }
            }
            self.goto(join, span)?;
        }
        self.block = Some(join);
        self.active_views = common;
        Ok(true)
    }

    /// 只在一条边上求值的表达式可能重新取得判空视图；另一条边没有这个视图，
    /// 因此在离开本边之前归还 `outer` 以外的视图。
    pub(in crate::ssa::refine::build) fn end_new_views(
        &mut self,
        outer: &[View],
        span: Span,
    ) -> Result<(), LoweringError> {
        let (kept, ended): (Vec<_>, Vec<_>) = std::mem::take(&mut self.active_views)
            .into_iter()
            .partition(|view| outer.iter().any(|held| held.slot == view.slot));
        self.active_views = kept;
        for view in ended.into_iter().rev() {
            self.push(ROp::BorrowEnd { loan: view.slot }, Vec::new(), span)?;
        }
        Ok(())
    }
}

pub(super) fn intersect_temporaries(
    merged: &mut Option<
        std::collections::BTreeMap<
            lang_frontend::type_checking::UnitExpressionId,
            super::super::Slot,
        >,
    >,
    edge: &std::collections::BTreeMap<
        lang_frontend::type_checking::UnitExpressionId,
        super::super::Slot,
    >,
) {
    merged
        .get_or_insert_with(|| edge.clone())
        .retain(|id, slot| edge.get(id) == Some(slot));
}
