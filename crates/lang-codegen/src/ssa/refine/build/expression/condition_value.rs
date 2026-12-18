//! Branch-form condition value materialization for Refine expression lowering.

use lang_frontend::{ast::ExpressionId, source::Span};

use super::super::{Builder, Lowered, when::PredecessorBranch};
use super::ConditionValue;
use crate::ssa::{
    lowering_support::LoweringError,
    model::{EntityType, ScalarConstant},
    refine::body::ROp,
};

impl Builder<'_, '_> {
    /// Evaluates a branch-form condition into a Boolean slot.
    pub(super) fn condition_value(
        &mut self,
        expression: ExpressionId,
    ) -> Result<Lowered, LoweringError> {
        let span = self.span(expression);
        if let Some(lowered) = self.named_null_comparison_value(expression, span)? {
            return Ok(lowered);
        }
        let value = self.prepare_condition_value(expression, span)?;
        self.condition_with_views(expression, value.when_true, value.when_false, false)?;
        self.finish_condition_value(value)
    }

    pub(in crate::ssa::refine::build) fn prepare_condition_value(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<ConditionValue, LoweringError> {
        let ty = self.ssa_type(self.expression_type(expression)?, span)?;
        Ok(ConditionValue {
            result: self.body.slot(EntityType::Value(ty)),
            when_true: self.body.block(),
            when_false: self.body.block(),
            join: self.body.block(),
            pending: std::mem::take(&mut self.pending_views),
            span,
        })
    }

    pub(in crate::ssa::refine::build) fn finish_condition_value(
        &mut self,
        value: ConditionValue,
    ) -> Result<Lowered, LoweringError> {
        let ConditionValue {
            when_true,
            when_false,
            join,
            result,
            pending,
            span,
        } = value;
        let inherited = self.active_views.clone();
        let mut predecessors = Vec::new();
        for (block, value) in [(when_true, true), (when_false, false)] {
            if !self.body.blocks[block.0].has_predecessor {
                continue;
            }
            self.active_views.clone_from(&inherited);
            self.enter(block);
            self.push(
                ROp::Constant(ScalarConstant::Boolean(value)),
                vec![result],
                span,
            )?;
            predecessors.push(PredecessorBranch {
                block,
                views: self.active_views.clone(),
                dead: self.dead.clone(),
                this_dead: self.this_dead,
            });
        }
        self.pending_views = pending;
        if !self.join_views(predecessors, join, span)? {
            return Ok(Lowered::Diverged);
        }
        self.sync_dead();
        Ok(Lowered::Value(result))
    }
}
