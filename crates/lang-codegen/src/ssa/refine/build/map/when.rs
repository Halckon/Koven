//! The actual Map selector, saved value or shared-formal operand.
use super::*;
use lang_frontend::type_checking::UnitMapWhenMembershipDescriptor;

impl Builder<'_, '_> {
    pub(in crate::ssa::refine::build) fn map_when_contains(
        &mut self,
        fact: UnitMapWhenMembershipDescriptor,
        subject: Slot,
        subject_expression: ExpressionId,
        (matched, next): (BlockRef, BlockRef),
        span: Span,
    ) -> Result<(), LoweringError> {
        let receiver = fact.receiver().expression();
        let key_ty = self.ssa_type(self.c(fact.key_type()), span)?;
        let map_ty = self.ssa_type(self.c(fact.map_type()), span)?;
        let borrowed = fact.borrowed_formals();
        let receiver_key = self.c(fact.key_type());
        // Copyable 主体按值查询；借用形参沿用传入的 loan；其余 String 主体在求值 Map 之后才出借。
        let lent = borrowed.is_none() && self.move_only(receiver_key);
        let mut key = if borrowed.is_some() || lent {
            subject
        } else {
            self.adapt(subject, subject_expression, receiver_key)?
        };
        let key_valid = if let Some((formal, _)) = borrowed {
            self.borrowed.get(&formal) == Some(&key)
                && self.borrowed_string_loan(fact.subject().expression())? == Some(key)
                && self.body.slots.get(key.0)
                    == Some(&EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: key_ty,
                    })
        } else {
            lent || self.body.slots.get(key.0) == Some(&EntityType::Value(key_ty))
        };
        if !key_valid
            || !matches!(self.types.ssa_types.get(map_ty.index()),
                Some(SsaTypeKind::MapContainer { key: actual, .. }) if *actual == key_ty)
        {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        self.reject_early_map_selector_drops(receiver, span)?;
        let mut field_loans = Vec::new();
        let mut field_reads = Vec::new();
        let (owner, temporary) = if self.inputs.is_field_projection(receiver) {
            let (loan, created, mut reads) =
                self.field_projection_loan(receiver, self.span(receiver))?;
            field_loans = created;
            reads.push(receiver);
            field_reads = reads;
            (loan, false)
        } else {
            let Some(result) = self.map_contains_owner(receiver, span)? else {
                return Ok(());
            };
            result
        };
        let point = UnitDropPoint::WhenComparisonCompleted {
            control: fact.control(),
            entry: fact.entry(),
            alternative: fact.alternative(),
        };
        let owner_type = self.body.slots.get(owner.0);
        // 判空后的 Map 以借用视图到达，不是由本条件析构的临时值。
        let temporary = temporary && !matches!(owner_type, Some(EntityType::Loan { .. }));
        if let Some((key_formal, map_formal)) = borrowed {
            if temporary
                || self.borrowed.get(&map_formal) != Some(&owner)
                || owner_type
                    != Some(&EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: map_ty,
                    })
                || self.collect_drops(point).iter().any(|(_, target, _)| {
                    *target == UnitDropTarget::Named(key_formal)
                        || *target == UnitDropTarget::Named(map_formal)
                        || *target == UnitDropTarget::Temporary(fact.subject())
                        || *target == UnitDropTarget::Temporary(fact.receiver())
                })
            {
                return Err(error(LoweringErrorKind::InvalidModel, span));
            }
        } else if temporary {
            let expected_target = UnitDropTarget::Temporary(fact.receiver());
            let expected_span = self.span(receiver);
            let drops = self.collect_drops(point);
            let mut receiver_rows = drops.iter().filter(|(_, target, _)| {
                *target == expected_target
                    || matches!(target, UnitDropTarget::Temporary(id) if self.temporaries.get(id) == Some(&owner))
            });
            if owner_type != Some(&EntityType::Value(map_ty))
                || self.temporaries.get(&fact.receiver()) != Some(&owner)
                || !receiver_rows.next().is_some_and(|(_, target, origin)| {
                    *target == expected_target && *origin == expected_span
                })
                || receiver_rows.next().is_some()
            {
                return Err(error(LoweringErrorKind::MissingFact, span));
            }
        } else if owner_type != Some(&EntityType::Value(map_ty))
            && !matches!(
                owner_type,
                Some(EntityType::Loan {
                    kind: LoanKind::Shared | LoanKind::Exclusive,
                    target,
                }) if *target == map_ty
            )
        {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        let mut loans = Vec::new();
        if lent {
            (key, loans) =
                self.when_subject_element(subject, subject_expression, receiver_key, span)?;
        }
        let boolean = self.boolean_type(span)?;
        let condition = self.value(
            ROp::MapContains { owner, key },
            EntityType::Value(boolean),
            span,
        )?;
        for loan in loans.into_iter().rev() {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        for loan in field_loans.into_iter().rev() {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        for read in field_reads {
            self.drops(UnitDropPoint::AfterExpression(self.unit(read)))?;
        }
        self.drops(point)?;
        let (when_true, when_false) = if fact.negated() {
            (next, matched)
        } else {
            (matched, next)
        };
        self.terminate(
            RTerm::Branch {
                condition,
                when_true,
                when_false,
            },
            span,
        )
    }
}
