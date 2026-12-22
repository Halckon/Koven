//! Safe and unary integer operation lowering helpers for the refined CFG (SPEC-1196).
use lang_frontend::{
    source::Span,
    type_checking::{BuiltinType, IntegerOperationKind, UnitTypeId, UnitTypeKind},
};

use super::super::{Builder, Lowered};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind, SsaTypeId},
    refine::body::{RAbort, ROp, RTerm, Slot},
};

impl Builder<'_, '_> {
    pub(super) fn safe_integer_operation(
        &mut self,
        kind: IntegerOperationKind,
        operand: Slot,
        receiver_unit_ty: UnitTypeId,
        result_type: UnitTypeId,
        ty: SsaTypeId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let Some(UnitTypeKind::Nullable(inner_result_unit)) =
            self.inputs.typed.types().get(result_type)
        else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let inner_result_ssa = self.ssa_type(*inner_result_unit, span)?;
        if let Some(UnitTypeKind::Nullable(inner_recv_unit)) =
            self.inputs.typed.types().get(receiver_unit_ty)
        {
            let inner_recv_ssa = self.ssa_type(*inner_recv_unit, span)?;
            let null_block = self.body.block();
            let present = self.body.block();
            let join = self.body.block();
            let proof = self.body.slot(EntityType::Loan {
                kind: LoanKind::Shared,
                target: inner_recv_ssa,
            });
            self.body.blocks[present.0].view = Some(proof);
            self.terminate(
                RTerm::NullBranch {
                    owner: operand,
                    when_null: null_block,
                    when_non_null: present,
                },
                span,
            )?;
            let result = self.body.slot(EntityType::Value(ty));
            self.block = Some(null_block);
            self.push(ROp::NullableNull { nullable: ty }, vec![result], span)?;
            self.goto(join, span)?;
            self.block = Some(present);
            let payload = self.value(
                ROp::NullableTake {
                    owner: operand,
                    proof,
                },
                EntityType::Value(inner_recv_ssa),
                span,
            )?;
            let Lowered::Value(value) =
                self.emit_unary_integer_op(kind, payload, inner_result_ssa, ty, span)?
            else {
                return Err(error(LoweringErrorKind::InvalidModel, span));
            };
            if kind.has_nullable_result() {
                self.push(ROp::Alias { source: value }, vec![result], span)?;
            } else {
                self.push(
                    ROp::NullableWrap {
                        nullable: ty,
                        owner: value,
                    },
                    vec![result],
                    span,
                )?;
            }
            self.goto(join, span)?;
            self.block = Some(join);
            return Ok(Lowered::Value(result));
        }
        let Lowered::Value(value) =
            self.emit_unary_integer_op(kind, operand, inner_result_ssa, ty, span)?
        else {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        };
        if kind.has_nullable_result() {
            return Ok(Lowered::Value(value));
        }
        Ok(Lowered::Value(self.value(
            ROp::NullableWrap {
                nullable: ty,
                owner: value,
            },
            EntityType::Value(ty),
            span,
        )?))
    }

    pub(super) fn emit_unary_integer_op(
        &mut self,
        kind: IntegerOperationKind,
        operand: Slot,
        result_ty: SsaTypeId,
        nullable_ty: SsaTypeId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        match kind {
            IntegerOperationKind::Invert => Ok(Lowered::Value(self.value(
                ROp::IntegerNot { operand },
                EntityType::Value(result_ty),
                span,
            )?)),
            IntegerOperationKind::CheckedConvert => {
                let boolean = self
                    .inputs
                    .typed
                    .types()
                    .builtin(BuiltinType::Boolean)
                    .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                let boolean = self.ssa_type(boolean, span)?;
                let result = self.body.slot(EntityType::Value(result_ty));
                let failed = self.body.slot(EntityType::Value(boolean));
                self.push(
                    ROp::CheckedIntegerConvert { operand },
                    vec![result, failed],
                    span,
                )?;
                let abort = self.body.block();
                let success = self.body.block();
                self.terminate(
                    RTerm::Branch {
                        condition: failed,
                        when_true: abort,
                        when_false: success,
                    },
                    span,
                )?;
                self.block = Some(abort);
                self.terminate(
                    RTerm::Abort(RAbort::CheckedConversion { target: result_ty }),
                    span,
                )?;
                self.block = Some(success);
                Ok(Lowered::Value(result))
            }
            IntegerOperationKind::ConvertOrNull => self.nullable_checked_integer_operation(
                ROp::CheckedIntegerConvert { operand },
                result_ty,
                nullable_ty,
                span,
            ),
            IntegerOperationKind::CheckedArithmetic(_) => {
                Err(error(LoweringErrorKind::UnsupportedNode, span))
            }
        }
    }

    pub(super) fn nullable_checked_integer_operation(
        &mut self,
        operation: ROp,
        payload: SsaTypeId,
        nullable: SsaTypeId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let boolean = self
            .inputs
            .typed
            .types()
            .builtin(BuiltinType::Boolean)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let boolean = self.ssa_type(boolean, span)?;
        let payload = self.body.slot(EntityType::Value(payload));
        let failed = self.body.slot(EntityType::Value(boolean));
        self.push(operation, vec![payload, failed], span)?;
        let failure = self.body.block();
        let success = self.body.block();
        let join = self.body.block();
        self.terminate(
            RTerm::Branch {
                condition: failed,
                when_true: failure,
                when_false: success,
            },
            span,
        )?;
        let result = self.body.slot(EntityType::Value(nullable));
        self.block = Some(failure);
        self.push(ROp::NullableNull { nullable }, vec![result], span)?;
        self.goto(join, span)?;
        self.block = Some(success);
        self.push(
            ROp::NullableWrap {
                nullable,
                owner: payload,
            },
            vec![result],
            span,
        )?;
        self.goto(join, span)?;
        self.block = Some(join);
        Ok(Lowered::Value(result))
    }
}
