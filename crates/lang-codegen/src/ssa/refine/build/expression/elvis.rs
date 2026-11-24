//! Do not repurpose null assertion lowering: a returning null edge must clean up.
use super::*;

impl Builder<'_, '_> {
    pub(super) fn returning_scalar_elvis(
        &mut self,
        expression: ExpressionId,
        left: ExpressionId,
        right: ExpressionId,
        payload: UnitTypeId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let owner = self.required(left)?.ok_or_else(invalid)?;
        let inner = self.ssa_type(payload, span)?;
        let EntityType::Value(wrapper) = self.body.slots[owner.0] else {
            return Err(invalid());
        };
        if !matches!(self.types.ssa_types.get(wrapper.index()),
            Some(crate::ssa::model::SsaTypeKind::InlineNullable { inner: actual, .. }) if *actual == inner)
        {
            return Err(invalid());
        }

        let null = self.body.block();
        let present = self.body.block();
        let proof = self.body.slot(EntityType::Loan {
            kind: crate::ssa::model::LoanKind::Shared,
            target: inner,
        });
        self.body.blocks[present.0].view = Some(proof);
        self.terminate(
            RTerm::NullBranch {
                owner,
                when_null: null,
                when_non_null: present,
            },
            span,
        )?;

        // A return emits control-transfer cleanup from the existing loop frame.
        // Those drops and loan ends belong only to the null successor.
        let views = self.active_views.clone();
        let loop_views: Vec<_> = self.loops.iter().map(|frame| frame.views).collect();
        let call_loans = self.pending_call_loans.clone();
        let ranges = self.short_ranges.clone();
        let temporaries = self.temporaries.clone();
        self.block = Some(null);
        if self.expression(right)? != Lowered::Diverged {
            return Err(invalid());
        }
        self.active_views = views;
        for (frame, views) in self.loops.iter_mut().zip(loop_views) {
            frame.views = views;
        }
        self.pending_call_loans = call_loans;
        self.short_ranges = ranges;
        self.temporaries = temporaries;

        self.block = Some(present);
        let value = self.value(
            ROp::NullableTake { owner, proof },
            EntityType::Value(inner),
            span,
        )?;
        self.drops(UnitDropPoint::BranchExit {
            control: self.unit(expression),
            branch: 0,
        })?;
        Ok(Lowered::Value(value))
    }

    pub(super) fn returning_owned_elvis(
        &mut self,
        expression: ExpressionId,
        left: ExpressionId,
        right: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let reject = || error(LoweringErrorKind::MissingFact, span);
        let (source, payload) =
            crate::ssa::refine::elvis::returning_call_operand(self.inputs, expression, left, right)
                .ok_or_else(reject)?;
        let owner = self.required(left)?.ok_or_else(reject)?;
        let id = self.unit(source);
        if self.temporaries.get(&id) != Some(&owner)
            || !self.pending_call_loans.is_empty()
            || !self.active_views.is_empty()
            || !self.pending_views.is_empty()
            || !self.index_receiver_loans.is_empty()
            || !self.loops.is_empty()
            || !self.short_ranges.is_empty()
        {
            return Err(reject());
        }

        let inner = self.ssa_type(payload, span)?;
        let null = self.body.block();
        let present = self.body.block();
        let proof = self.body.slot(EntityType::Loan {
            kind: crate::ssa::model::LoanKind::Shared,
            target: inner,
        });
        self.body.blocks[present.0].view = Some(proof);
        self.terminate(
            RTerm::NullBranch {
                owner,
                when_null: null,
                when_non_null: present,
            },
            span,
        )?;

        let remaining = self.temporaries.clone();
        self.block = Some(null);
        if self.expression(right)? != Lowered::Diverged {
            return Err(reject());
        }

        self.temporaries = remaining;
        self.block = Some(present);
        let value = self.value(
            ROp::NullableTake { owner, proof },
            EntityType::Value(inner),
            span,
        )?;
        self.deliver(source);
        self.drops(UnitDropPoint::BranchExit {
            control: self.unit(expression),
            branch: 0,
        })?;
        Ok(Lowered::Value(value))
    }
}
