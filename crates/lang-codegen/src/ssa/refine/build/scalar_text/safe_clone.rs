//! `String?.clone()` and safe `String.clone()` lowering in the refined CFG (SPEC-1192).
use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::UnitDropPoint,
    parser::Expression,
    source::Span,
    type_checking::{UnitTypeId, UnitTypeKind},
};

use super::{Builder, Lowered};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind},
    refine::body::{ROp, RTerm},
};

impl Builder<'_, '_> {
    pub(super) fn clone_safe_string(
        &mut self,
        expression: ExpressionId,
        receiver: ExpressionId,
        receiver_ty: UnitTypeId,
        result_ty: UnitTypeId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let Some(UnitTypeKind::Nullable(inner)) = self.inputs.typed.types().get(result_ty) else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let inner = self.c(*inner);
        let inner_ssa = self.ssa_type(inner, span)?;
        let result_ssa = self.ssa_type(result_ty, span)?;

        if receiver_ty == inner {
            let Lowered::Value(raw) =
                self.clone_borrowed_string(expression, receiver, receiver_ty, span)?
            else {
                return Ok(Lowered::Diverged);
            };
            let wrapped = self.wrap_safe_result(raw, inner_ssa, result_ssa, span)?;
            return Ok(Lowered::Value(wrapped));
        }

        let root = self.ungrouped_expr(receiver)?;
        let borrowed_loan = match self.node(root)? {
            (Expression::Name, name_span) => {
                let symbol = self.reference(name_span)?;
                self.borrowed.get(&symbol).copied()
            }
            _ => None,
        };
        // 容器元素只在本次判空与复制期间借出，两条边各自归还。
        let element = self.borrowed_container_element_loan(receiver, receiver_ty, span)?;
        // `owner.field?.clone()` 就地借用可空字段，汇合后先归还字段借用再退役所有者。
        let field = if borrowed_loan.is_none()
            && self
                .inputs
                .typed
                .aggregate_projection(self.unit(root))
                .is_some()
        {
            Some(
                self.borrowed_string_field_loan(receiver, receiver_ty, span)?
                    .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?,
            )
        } else {
            None
        };
        let (field_loans, field_reads, field_loan) = match field {
            Some((loan, created, reads)) => (created, reads, Some(loan)),
            None => (Vec::new(), Vec::new(), None),
        };
        let owner = if let Some(loan) = borrowed_loan.or(field_loan) {
            loan
        } else if let Some((loan, _, _)) = &element {
            *loan
        } else {
            match self.expression_inner(receiver)? {
                Lowered::Value(slot) => {
                    self.register_temporary(receiver, slot)?;
                    slot
                }
                Lowered::Diverged => {
                    self.unreachable_drop_points.extend([
                        UnitDropPoint::AfterExpression(self.unit(receiver)),
                        UnitDropPoint::CallReturn(id),
                    ]);
                    return Ok(Lowered::Diverged);
                }
                Lowered::Unit => return Err(error(LoweringErrorKind::InvalidModel, span)),
            }
        };

        let result = self.body.slot(EntityType::Value(result_ssa));
        let present = self.body.block();
        let absent = self.body.block();
        let join = self.body.block();
        let view = self.body.slot(EntityType::Loan {
            kind: LoanKind::Shared,
            target: inner_ssa,
        });
        self.body.blocks[present.0].view = Some(view);
        self.terminate(
            RTerm::NullBranch {
                owner,
                when_null: absent,
                when_non_null: present,
            },
            span,
        )?;

        self.enter(present);
        let cloned = self.value(
            ROp::StringClone { source: view },
            EntityType::Value(inner_ssa),
            span,
        )?;
        self.push(ROp::BorrowEnd { loan: view }, Vec::new(), span)?;
        let wrapped = self.wrap_safe_result(cloned, inner_ssa, result_ssa, span)?;
        self.push(ROp::Alias { source: wrapped }, vec![result], span)?;
        let element_loans = element
            .iter()
            .flat_map(|(_, created, _)| created.iter().rev().copied())
            .collect::<Vec<_>>();
        for &loan in &element_loans {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        self.goto(join, span)?;

        self.enter(absent);
        let null = self.value(
            ROp::NullableNull {
                nullable: result_ssa,
            },
            EntityType::Value(result_ssa),
            span,
        )?;
        self.push(ROp::Alias { source: null }, vec![result], span)?;
        for loan in element_loans {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        self.goto(join, span)?;

        self.enter(join);
        for loan in field_loans.into_iter().rev() {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        self.drops(UnitDropPoint::CallReturn(id))?;
        for read in field_reads {
            self.drops(UnitDropPoint::AfterExpression(self.unit(read)))?;
        }
        self.drops(UnitDropPoint::AfterExpression(self.unit(receiver)))?;
        for read in element.into_iter().flat_map(|(_, _, reads)| reads) {
            self.drops(UnitDropPoint::AfterExpression(self.unit(read)))?;
        }
        Ok(Lowered::Value(result))
    }
}
