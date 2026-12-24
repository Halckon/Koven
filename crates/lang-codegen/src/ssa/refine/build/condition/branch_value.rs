//! Branch-body values and the narrowing views that survive into the join.
use super::*;

impl Builder<'_, '_> {
    /// Keep proofs needed after this control until the join compares its actual predecessors.
    pub(in crate::ssa::refine::build) fn leave_continuing_branch(
        &mut self,
        inherited: &[crate::ssa::refine::build::View],
        span: Span,
        keep_owned: bool,
    ) -> Result<(), LoweringError> {
        let mut views = std::mem::take(&mut self.active_views);
        let mut ending = Vec::new();
        views.retain(|view| {
            if inherited.iter().any(|outer| outer.slot == view.slot)
                || (self.shared_nullable_proof(view)
                    && self.inputs.nullable_handle_narrowing_used_after(view.symbol, span))
                || (keep_owned
                    && view.when_scope.is_none()
                    && self.bindings.contains_key(&view.symbol)
                    && matches!(
                        self.body.slots[view.slot.0],
                        EntityType::Loan { kind: LoanKind::Shared, target }
                            if matches!(self.types.ssa_types.get(target.index()),
                                Some(crate::ssa::model::SsaTypeKind::StringOwner | crate::ssa::model::SsaTypeKind::SharedOwner { .. } | crate::ssa::model::SsaTypeKind::HeapOwner { .. }))
                    )
                    && self.inputs.nullable_handle_narrowing_used_after(view.symbol, span))
            {
                true
            } else {
                ending.push(view.slot);
                false
            }
        });
        self.active_views = views;
        for loan in ending.into_iter().rev() {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        Ok(())
    }

    /// Lowers a branch body; `None` when it diverges, else its tail value and expression.
    pub(in crate::ssa::refine::build) fn branch_value(
        &mut self,
        branch: StatementId,
        expected: UnitTypeId,
    ) -> Result<Option<Option<(Slot, ExpressionId)>>, LoweringError> {
        let node = self
            .inputs
            .parsed
            .ast()
            .statements()
            .get(branch)
            .map_err(|_| error(LoweringErrorKind::MissingFact, self.inputs.span))?;
        let tail =
            match node.payload() {
                Statement::Expression { expression } => Some(*expression),
                Statement::ControlBody { elements } => elements.last().and_then(|last| match self
                    .inputs
                    .parsed
                    .ast()
                    .statements()
                    .get(*last)
                    .map(|n| n.payload())
                {
                    Ok(Statement::Expression { expression }) => Some(*expression),
                    _ => None,
                }),
                _ => None,
            };
        let span = node.span();
        let value = self.branch_statement(branch, node.payload(), span)?;
        match (value, tail) {
            (Lowered::Diverged, _) => Ok(None),
            // A nested statement block's last value is not the control arm's tail expression.
            (_, None) if self.is_nullable_unit(expected) => {
                Err(error(LoweringErrorKind::UnsupportedNode, span))
            }
            (Lowered::Value(slot), Some(tail)) => Ok(Some(Some((slot, tail)))),
            (Lowered::Unit, Some(tail)) if self.is_nullable_unit(expected) => {
                if !self.is_unit(self.expression_type(tail)?) {
                    return Err(error(LoweringErrorKind::MissingFact, self.span(tail)));
                }
                let slot = self.typed_value(ROp::Constant(ScalarConstant::Unit), tail)?;
                Ok(Some(Some((slot, tail))))
            }
            _ => Ok(Some(None)),
        }
    }
}
