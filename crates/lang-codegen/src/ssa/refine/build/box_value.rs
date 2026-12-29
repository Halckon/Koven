//! Read, lend and transfer authorized payloads of unique Box owners.
use lang_frontend::{
    ownership_checking::{ClosureCaptureMode, UnitDropPoint},
    parser::Expression,
    source::Span,
    type_checking::{
        Copyability, UnitAggregateProjectionKind, UnitAggregateProjectionReceiver,
        UnitExpressionId, UnitTypeKind,
    },
};

use super::{Builder, ExpressionId, Lowered, callable::ProjectionLoan};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind, SsaTypeId, SsaTypeKind},
    refine::{
        RefineBody,
        body::{ROp, Slot},
        box_value::{BoxValueAccess, BoxValueOwner},
    },
};

impl Builder<'_, '_> {
    /// A direct Copyable scalar leaf of a sole, concrete, move-owned Box
    /// capture. The owner lives in the closure environment, not in the
    /// thunk's ordinary owner bindings. No new capture ABI is required.
    pub(super) fn captured_box_field_loan(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Option<ProjectionLoan>, LoweringError> {
        let RefineBody::Lambda(thunk) = &self.inputs.body else {
            return Ok(None);
        };
        // Only the direct result read of the ordinary non-generic thunk.
        if thunk.result != Some(expression)
            || thunk.enclosing.is_some()
            || thunk.direct_capture_call.is_some()
            || thunk.environment.is_none()
            || thunk.expression.source_unit() != self.inputs.source_unit
            || !self.inputs.substitutions.is_empty()
            || self.inputs.static_self.is_some()
            || !self.inputs.parameters.is_empty()
            || self.inputs.receiver.is_some()
        {
            return Ok(None);
        }
        let [capture] = thunk.captures.as_slice() else {
            return Ok(None);
        };
        let capture = *capture;
        let (
            Expression::Lambda {
                move_span: Some(_),
                body,
                ..
            },
            _,
        ) = self.node(thunk.expression.expression())?
        else {
            return Ok(None);
        };
        if body != thunk.body
            || capture.mode != ClosureCaptureMode::Owned
            || capture.borrow_kind.is_some()
            || capture.captured_view
            || capture.callable_view.is_some()
            || capture.storage != capture.target
        {
            return Ok(None);
        }

        let id = self.unit(expression);
        let Some(field) = self.inputs.typed.aggregate_projection(id) else {
            return Ok(None);
        };
        let UnitAggregateProjectionReceiver::Expression(payload) = field.receiver() else {
            return Ok(None);
        };
        let (
            Expression::Member {
                receiver,
                safe: false,
                ..
            },
            _,
        ) = self.node(expression)?
        else {
            return Ok(None);
        };
        if field.expression() != id
            || field.kind() != UnitAggregateProjectionKind::Field
            || payload != self.unit(receiver)
        {
            return Ok(None);
        }
        let Some(access) = self.box_value_access(receiver) else {
            return Ok(None);
        };
        let BoxValueOwner::Owned(symbol) = access.owner else {
            return Ok(None);
        };
        // The source plan created RefineThunkCapture from the actual owned
        // capture descriptor and checked Owned/Move-or-Copy against the
        // authored move lambda (closure/layout.rs). A concrete Box is MoveOnly,
        // therefore this source cannot be a copied or borrowed capture.
        // Recheck the original Name, formation's capture identity and type;
        // never infer capture ownership from any entry in the borrowed map.
        let (Expression::Name, name_span) = self.node(access.receiver)? else {
            return Ok(None);
        };
        if symbol != capture.symbol
            || self.reference(name_span)? != symbol
            || name_span != capture.span
            || capture.ty != access.box_type
            || self.symbol_type(symbol) != Some(access.box_type)
            || !self.move_only(access.box_type)
            || !self.is_value_class(access.payload)
            || self.copyability_of(access.payload) != Copyability::Copyable
            || self.expression_type(receiver)? != access.payload
            || self.expression_type(expression)? != self.c(field.ty())
            || self.copyability_of(field.ty()) != Copyability::Copyable
        {
            return Ok(None);
        }
        let Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) = self.inputs.typed.types().get(access.payload)
        else {
            return Ok(None);
        };
        if !arguments.is_empty()
            || !self
                .inputs
                .typed
                .signatures()
                .declaration(*declaration)
                .and_then(|row| row.nominal())
                .is_some_and(|nominal| nominal.type_parameters().is_empty())
        {
            return Ok(None);
        }
        let box_type = self.ssa_type(access.box_type, span)?;
        let payload_type = self.ssa_type(access.payload, span)?;
        let leaf_type = self.ssa_type(self.c(field.ty()), span)?;
        if !matches!(
            self.types.ssa_types.get(leaf_type.index()),
            Some(
                SsaTypeKind::Boolean
                    | SsaTypeKind::Char
                    | SsaTypeKind::Integer { .. }
                    | SsaTypeKind::Float32
                    | SsaTypeKind::Float64
            )
        ) {
            return Ok(None);
        }
        let field_index = self
            .types
            .field_indices
            .get(&(access.payload, field.field()))
            .copied()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        // From bind_thunk_entry: exactly the sole actual environment field
        // loan belongs to this capture. The original Box owner is not present.
        if capture.target != box_type
            || self.bindings.contains_key(&symbol)
            || self.types.heap_payloads.get(&box_type) != Some(&payload_type)
        {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        let source = exact_owned_capture_slot(
            self.borrowed.get(&symbol).copied(),
            &self.capture_loans,
            &self.body.slots,
            box_type,
        )
        .ok_or_else(|| error(LoweringErrorKind::InvalidModel, span))?;
        let shared = |target| EntityType::Loan {
            kind: LoanKind::Shared,
            target,
        };
        let payload = self.value(
            ROp::SharedPayloadLoan {
                source,
                boxed: true,
            },
            shared(payload_type),
            span,
        )?;
        let leaf = self.value(
            ROp::SharedFieldLoan {
                base: payload,
                field: field_index,
            },
            shared(leaf_type),
            span,
        )?;
        // End only our two children after the read. The parent capture field
        // stays alive until finish_return retires the thunk's capture_loans.
        Ok(Some((
            leaf,
            vec![payload, leaf],
            vec![access.receiver, receiver],
        )))
    }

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

    /// 当前函数体内的 Box 访问。非 `move` 闭包捕获的 Box 只有共享借用、没有所有权绑定，
    /// 与共享形参同样读取（SPEC-1523）。
    pub(super) fn box_value_access(&self, expression: ExpressionId) -> Option<BoxValueAccess> {
        let mut access = self.inputs.box_value_access(expression)?;
        if let BoxValueOwner::Owned(symbol) = access.owner
            && !self.bindings.contains_key(&symbol)
            && self.borrowed.contains_key(&symbol)
        {
            access.owner = BoxValueOwner::SharedParameter(symbol);
        }
        Some(access)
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

// A same-typed borrowed slot is not by itself evidence of the current
// concrete capture. There must be exactly one physical capture projection.
fn exact_owned_capture_slot(
    candidate: Option<Slot>,
    capture_loans: &[Slot],
    slots: &[EntityType],
    box_type: SsaTypeId,
) -> Option<Slot> {
    let slot = candidate?;
    (capture_loans == [slot]
        && slots.get(slot.0)
            == Some(&EntityType::Loan {
                kind: LoanKind::Shared,
                target: box_type,
            }))
    .then_some(slot)
}

#[test]
fn a_same_typed_unrelated_borrow_is_not_the_owned_box_capture() {
    let mut program = crate::ssa::model::Program::default();
    let module = program.add_module("capture");
    let box_type = SsaTypeId { module, index: 0 };
    let same = EntityType::Loan {
        kind: LoanKind::Shared,
        target: box_type,
    };
    let slots = [
        same,
        same,
        EntityType::Loan {
            kind: LoanKind::Exclusive,
            target: box_type,
        },
    ];
    assert_eq!(
        exact_owned_capture_slot(Some(Slot(0)), &[Slot(0)], &slots, box_type),
        Some(Slot(0))
    );
    assert!(exact_owned_capture_slot(Some(Slot(1)), &[Slot(0)], &slots, box_type).is_none());
    assert!(exact_owned_capture_slot(Some(Slot(2)), &[Slot(2)], &slots, box_type).is_none());
    assert!(
        exact_owned_capture_slot(Some(Slot(0)), &[Slot(0), Slot(1)], &slots, box_type).is_none()
    );
}
