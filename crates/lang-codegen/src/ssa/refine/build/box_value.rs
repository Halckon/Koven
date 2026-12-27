//! Read, lend and transfer authorized payloads of unique Box owners.
use lang_frontend::{
    ownership_checking::UnitDropPoint,
    source::Span,
    type_checking::{Copyability, UnitExpressionId},
};

use super::{Builder, Lowered, callable::ProjectionLoan};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind, SsaTypeId},
    refine::{
        body::{ROp, Slot},
        box_value::{BoxValueAccess, BoxValueOwner},
    },
};

impl Builder<'_, '_> {
    pub(super) fn box_unbox(
        &mut self,
        call: UnitExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let access = self
            .inputs
            .box_unbox_access(call)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let declared_box = self.ssa_type(access.box_type, span)?;
        let payload = self.ssa_type(access.payload, span)?;
        let owner = self
            .required(access.receiver)?
            .ok_or_else(|| error(LoweringErrorKind::InvalidModel, span))?;
        if self.body.slots[owner.0] != EntityType::Value(declared_box)
            || self.types.heap_payloads.get(&declared_box) != Some(&payload)
        {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        self.deliver(access.receiver);
        let value = self.value(ROp::BoxUnbox { owner }, EntityType::Value(payload), span)?;
        self.drops(UnitDropPoint::CallReturn(call))?;
        Ok(Lowered::Value(value))
    }

    /// A shared formal already has a handle-slot loan. Only an owned Box creates a place.
    fn box_value_projection(
        &mut self,
        access: BoxValueAccess,
        span: Span,
    ) -> Result<(Slot, SsaTypeId), LoweringError> {
        let target = self.ssa_type(access.payload, span)?;
        let owner_type = self.ssa_type(access.box_type, span)?;
        if self.types.heap_payloads.get(&owner_type) != Some(&target) {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        let owner = match access.owner {
            BoxValueOwner::Lent => return Err(error(LoweringErrorKind::InvalidModel, span)),
            BoxValueOwner::SharedParameter(symbol) => {
                let source = *self
                    .borrowed
                    .get(&symbol)
                    .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                let shared = |target| EntityType::Loan {
                    kind: LoanKind::Shared,
                    target,
                };
                if self.body.slots[source.0] != shared(owner_type) {
                    return Err(error(LoweringErrorKind::InvalidModel, span));
                }
                let loan = self.value(
                    ROp::SharedPayloadLoan {
                        source,
                        boxed: true,
                    },
                    shared(target),
                    span,
                )?;
                return Ok((loan, target));
            }
            BoxValueOwner::Owned(symbol) => *self
                .bindings
                .get(&symbol)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?,
            BoxValueOwner::Temporary => {
                let Lowered::Value(slot) = self.expression_inner(access.receiver)? else {
                    return Err(error(LoweringErrorKind::InvalidModel, span));
                };
                self.register_temporary(access.receiver, slot)?;
                slot
            }
        };
        if self.body.slots[owner.0] != EntityType::Value(owner_type) {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        let place = self.value(
            ROp::HeapPayloadPlace { owner },
            EntityType::Place(target),
            span,
        )?;
        Ok((place, target))
    }

    pub(super) fn box_value_copy(
        &mut self,
        access: BoxValueAccess,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        if self.copyability_of(access.payload) != Copyability::Copyable {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        if matches!(access.owner, BoxValueOwner::Lent) {
            let payload = self.ssa_type(access.payload, span)?;
            let (loan, created, reads) = self.box_value_call_loan(access, span)?;
            let value = self.value(ROp::ReadLoan { loan }, EntityType::Value(payload), span)?;
            for loan in created.into_iter().rev() {
                self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
            }
            for read in reads {
                self.drops(UnitDropPoint::AfterExpression(self.unit(read)))?;
            }
            return Ok(Lowered::Value(value));
        }
        let receiver = self.unit(access.receiver);
        let borrowed = access.borrowed();
        let (source, target) = self.box_value_projection(access, span)?;
        let read = if borrowed {
            ROp::ReadLoan { loan: source }
        } else {
            ROp::ReadPlace { place: source }
        };
        let value = self.value(read, EntityType::Value(target), span)?;
        if borrowed {
            self.push(ROp::BorrowEnd { loan: source }, Vec::new(), span)?;
        }
        self.drops(UnitDropPoint::AfterExpression(receiver))?;
        Ok(Lowered::Value(value))
    }

    /// 载荷的共享借用、为它建立的全部借用，以及借用归还后要处理的读取。
    pub(super) fn box_value_call_loan(
        &mut self,
        access: BoxValueAccess,
        span: Span,
    ) -> Result<ProjectionLoan, LoweringError> {
        let receiver = access.receiver;
        if matches!(access.owner, BoxValueOwner::Lent) {
            let shared = |target| EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            };
            let target = self.ssa_type(access.payload, span)?;
            let owner_type = self.ssa_type(access.box_type, span)?;
            // 字段与判空视图的借出方式和 `Rc` 句柄相同，只有载荷布局不同。
            let (source, mut created, mut reads) = self.rc_owner(receiver)?;
            if self.types.heap_payloads.get(&owner_type) != Some(&target)
                || self.body.slots[source.0] != shared(owner_type)
            {
                return Err(error(LoweringErrorKind::InvalidModel, span));
            }
            let loan = self.value(
                ROp::SharedPayloadLoan {
                    source,
                    boxed: true,
                },
                shared(target),
                span,
            )?;
            created.push(loan);
            if !reads.contains(&receiver) {
                reads.push(receiver);
            }
            return Ok((loan, created, reads));
        }
        let borrowed = access.borrowed();
        let (source, target) = self.box_value_projection(access, span)?;
        if borrowed {
            return Ok((source, vec![source], vec![receiver]));
        }
        let loan = self.value(
            ROp::BorrowBegin {
                place: source,
                kind: LoanKind::Shared,
            },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            },
            span,
        )?;
        Ok((loan, vec![loan], vec![receiver]))
    }
}
