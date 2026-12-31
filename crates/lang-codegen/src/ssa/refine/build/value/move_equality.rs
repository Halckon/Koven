//! Loan-based structural equality for MoveOnly `value class` and `enum class` values (SPEC-1278/1261).
use lang_frontend::{source::Span, type_checking::UnitTypeId};

use super::Builder;
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind, ScalarConstant},
    refine::{
        body::{BlockRef, ROp, RTerm, Slot},
        value_equality::{EnumCaseEquality, ValueEquality},
    },
};

impl Builder<'_, '_> {
    /// 按 `plan` 比较两侧，两条边都归还 `loans`，再把“相等是否等于 `expected`”写入 `result`。
    pub(in crate::ssa::refine::build) fn equality_result(
        &mut self,
        plan: &ValueEquality,
        (left, right): (Slot, Slot),
        loans: &[Slot],
        (result, expected): (Slot, bool),
        span: Span,
    ) -> Result<(), LoweringError> {
        let equal = self.body.block();
        let unequal = self.body.block();
        let join = self.body.block();
        if plan.uses_loans() {
            self.branch_move_value_equality(plan, left, right, (equal, unequal), span)?;
        } else {
            self.branch_value_equality(plan, left, right, (equal, unequal), span)?;
        }
        for (block, fields_equal) in [(equal, true), (unequal, false)] {
            self.block = Some(block);
            for &loan in loans.iter().rev() {
                self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
            }
            self.push(
                ROp::Constant(ScalarConstant::Boolean(fields_equal == expected)),
                vec![result],
                span,
            )?;
            self.goto(join, span)?;
        }
        self.block = Some(join);
        Ok(())
    }

    pub(super) fn branch_move_value_equality(
        &mut self,
        plan: &ValueEquality,
        left_loan: Slot,
        right_loan: Slot,
        (equal, unequal): (BlockRef, BlockRef),
        span: Span,
    ) -> Result<(), LoweringError> {
        match plan {
            ValueEquality::Always => self.goto(equal, span),
            ValueEquality::String | ValueEquality::Owner => {
                let boolean = self.boolean_type(span)?;
                let (left, right) = (left_loan, right_loan);
                let op = if matches!(plan, ValueEquality::String) {
                    ROp::StringEqual { left, right }
                } else {
                    ROp::StructuralEqual { left, right }
                };
                let condition = self.value(op, EntityType::Value(boolean), span)?;
                self.terminate(
                    RTerm::Branch {
                        condition,
                        when_true: equal,
                        when_false: unequal,
                    },
                    span,
                )
            }
            ValueEquality::Fields(fields) => {
                for (index, (field, field_plan)) in fields.iter().enumerate() {
                    if matches!(field_plan, ValueEquality::Always) {
                        continue;
                    }
                    let field_ssa = self.ssa_type(*field, span)?;
                    let left_field = self.value(
                        ROp::SharedFieldLoan {
                            base: left_loan,
                            field: index,
                        },
                        EntityType::Loan {
                            kind: LoanKind::Shared,
                            target: field_ssa,
                        },
                        span,
                    )?;
                    let right_field = self.value(
                        ROp::SharedFieldLoan {
                            base: right_loan,
                            field: index,
                        },
                        EntityType::Loan {
                            kind: LoanKind::Shared,
                            target: field_ssa,
                        },
                        span,
                    )?;
                    let next = self.body.block();
                    let fail = self.body.block();
                    if field_plan.uses_loans() {
                        self.branch_move_value_equality(
                            field_plan,
                            left_field,
                            right_field,
                            (next, fail),
                            span,
                        )?;
                    } else {
                        let left_val = self.value(
                            ROp::ReadLoan { loan: left_field },
                            EntityType::Value(field_ssa),
                            span,
                        )?;
                        let right_val = self.value(
                            ROp::ReadLoan { loan: right_field },
                            EntityType::Value(field_ssa),
                            span,
                        )?;
                        self.branch_value_equality(
                            field_plan,
                            left_val,
                            right_val,
                            (next, fail),
                            span,
                        )?;
                    }
                    self.block = Some(fail);
                    self.push(ROp::BorrowEnd { loan: right_field }, Vec::new(), span)?;
                    self.push(ROp::BorrowEnd { loan: left_field }, Vec::new(), span)?;
                    self.goto(unequal, span)?;
                    self.block = Some(next);
                    self.push(ROp::BorrowEnd { loan: right_field }, Vec::new(), span)?;
                    self.push(ROp::BorrowEnd { loan: left_field }, Vec::new(), span)?;
                }
                self.goto(equal, span)
            }
            ValueEquality::Mixed(nullable_left, inner, inner_plan) => self
                .branch_move_mixed_equality(
                    *nullable_left,
                    *inner,
                    inner_plan,
                    [left_loan, right_loan],
                    (equal, unequal),
                    span,
                ),
            ValueEquality::Nullable(inner, inner_plan) => self.branch_move_nullable_equality(
                *inner,
                inner_plan,
                [left_loan, right_loan],
                (equal, unequal),
                span,
            ),
            ValueEquality::Enum(root, cases) => self.branch_move_enum_equality(
                *root,
                cases,
                [left_loan, right_loan],
                (equal, unequal),
                span,
            ),
            _ => Err(error(LoweringErrorKind::UnsupportedNode, span)),
        }
    }

    /// Compares `T?` with `T`: absence is unequal, a present payload is viewed in place.
    fn branch_move_mixed_equality(
        &mut self,
        nullable_left: bool,
        inner: UnitTypeId,
        inner_plan: &ValueEquality,
        [left, right]: [Slot; 2],
        (equal, unequal): (BlockRef, BlockRef),
        span: Span,
    ) -> Result<(), LoweringError> {
        let present = self.body.block();
        let view = self.body.slot(EntityType::Loan {
            kind: LoanKind::Shared,
            target: self.ssa_type(inner, span)?,
        });
        self.body.blocks[present.0].view = Some(view);
        self.terminate(
            RTerm::NullBranch {
                owner: if nullable_left { left } else { right },
                when_null: unequal,
                when_non_null: present,
            },
            span,
        )?;
        self.block = Some(present);
        let (left, right) = if nullable_left {
            (view, right)
        } else {
            (left, view)
        };
        let matched = self.body.block();
        let mismatched = self.body.block();
        self.branch_move_value_equality(inner_plan, left, right, (matched, mismatched), span)?;
        for (block, exit) in [(matched, equal), (mismatched, unequal)] {
            self.block = Some(block);
            self.push(ROp::BorrowEnd { loan: view }, Vec::new(), span)?;
            self.goto(exit, span)?;
        }
        Ok(())
    }

    fn branch_move_nullable_equality(
        &mut self,
        inner: UnitTypeId,
        inner_plan: &ValueEquality,
        [left_loan, right_loan]: [Slot; 2],
        (equal, unequal): (BlockRef, BlockRef),
        span: Span,
    ) -> Result<(), LoweringError> {
        let inner_ssa = self.ssa_type(inner, span)?;
        let shared = EntityType::Loan {
            kind: LoanKind::Shared,
            target: inner_ssa,
        };
        let left_null = self.body.block();
        let left_some = self.body.block();
        let left_view = self.body.slot(shared);
        self.body.blocks[left_some.0].view = Some(left_view);
        self.terminate(
            RTerm::NullBranch {
                owner: left_loan,
                when_null: left_null,
                when_non_null: left_some,
            },
            span,
        )?;

        self.block = Some(left_null);
        let right_some_ne = self.body.block();
        let right_view_ne = self.body.slot(shared);
        self.body.blocks[right_some_ne.0].view = Some(right_view_ne);
        self.terminate(
            RTerm::NullBranch {
                owner: right_loan,
                when_null: equal,
                when_non_null: right_some_ne,
            },
            span,
        )?;
        self.block = Some(right_some_ne);
        self.push(
            ROp::BorrowEnd {
                loan: right_view_ne,
            },
            Vec::new(),
            span,
        )?;
        self.goto(unequal, span)?;

        self.block = Some(left_some);
        let right_null_ne = self.body.block();
        let right_some_cmp = self.body.block();
        let right_view_cmp = self.body.slot(shared);
        self.body.blocks[right_some_cmp.0].view = Some(right_view_cmp);
        self.terminate(
            RTerm::NullBranch {
                owner: right_loan,
                when_null: right_null_ne,
                when_non_null: right_some_cmp,
            },
            span,
        )?;
        self.block = Some(right_null_ne);
        self.push(ROp::BorrowEnd { loan: left_view }, Vec::new(), span)?;
        self.goto(unequal, span)?;

        self.block = Some(right_some_cmp);
        let inner_eq = self.body.block();
        let inner_ne = self.body.block();
        if inner_plan.uses_loans() {
            self.branch_move_value_equality(
                inner_plan,
                left_view,
                right_view_cmp,
                (inner_eq, inner_ne),
                span,
            )?;
        } else {
            let left_val = self.value(
                ROp::ReadLoan { loan: left_view },
                EntityType::Value(inner_ssa),
                span,
            )?;
            let right_val = self.value(
                ROp::ReadLoan {
                    loan: right_view_cmp,
                },
                EntityType::Value(inner_ssa),
                span,
            )?;
            self.branch_value_equality(
                inner_plan,
                left_val,
                right_val,
                (inner_eq, inner_ne),
                span,
            )?;
        }
        self.block = Some(inner_eq);
        self.push(
            ROp::BorrowEnd {
                loan: right_view_cmp,
            },
            Vec::new(),
            span,
        )?;
        self.push(ROp::BorrowEnd { loan: left_view }, Vec::new(), span)?;
        self.goto(equal, span)?;
        self.block = Some(inner_ne);
        self.push(
            ROp::BorrowEnd {
                loan: right_view_cmp,
            },
            Vec::new(),
            span,
        )?;
        self.push(ROp::BorrowEnd { loan: left_view }, Vec::new(), span)?;
        self.goto(unequal, span)
    }

    fn branch_move_enum_equality(
        &mut self,
        root: UnitTypeId,
        cases: &[EnumCaseEquality],
        [left_loan, right_loan]: [Slot; 2],
        (equal, unequal): (BlockRef, BlockRef),
        span: Span,
    ) -> Result<(), LoweringError> {
        for EnumCaseEquality { case, fields } in cases {
            let (_, variant, payload) = self.variant(root, *case, span)?;
            let left_matches = self.variant_test(left_loan, variant, false, span)?;
            let test_right = self.body.block();
            let other_case = self.body.block();
            self.terminate(
                RTerm::Branch {
                    condition: left_matches,
                    when_true: test_right,
                    when_false: other_case,
                },
                span,
            )?;
            let has_payload = fields
                .iter()
                .any(|(_, plan)| !matches!(plan, ValueEquality::Always));
            let loan_ty = EntityType::Loan {
                kind: LoanKind::Shared,
                target: payload,
            };
            self.block = Some(test_right);
            // Borrow `left`'s payload immediately on the true edge of `left_matches`
            // so the SSA dominance verifier sees the exact guard block.
            let left_place = if has_payload {
                Some(self.value(
                    ROp::TaggedPayloadPlace {
                        owner: left_loan,
                        variant,
                    },
                    loan_ty,
                    span,
                )?)
            } else {
                None
            };
            let right_matches = self.variant_test(right_loan, variant, false, span)?;
            let matched = self.body.block();
            let right_mismatch = if left_place.is_some() {
                self.body.block()
            } else {
                unequal
            };
            self.terminate(
                RTerm::Branch {
                    condition: right_matches,
                    when_true: matched,
                    when_false: right_mismatch,
                },
                span,
            )?;
            if let Some(left_place) = left_place {
                self.block = Some(right_mismatch);
                self.push(ROp::BorrowEnd { loan: left_place }, Vec::new(), span)?;
                self.goto(unequal, span)?;
            }
            self.block = Some(matched);
            if let Some(left_place) = left_place {
                let right_place = self.value(
                    ROp::TaggedPayloadPlace {
                        owner: right_loan,
                        variant,
                    },
                    loan_ty,
                    span,
                )?;
                for (index, (field, field_plan)) in fields.iter().enumerate() {
                    if matches!(field_plan, ValueEquality::Always) {
                        continue;
                    }
                    let field_ssa = self.ssa_type(*field, span)?;
                    let field_loan_ty = EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: field_ssa,
                    };
                    let left_field = self.value(
                        ROp::SharedFieldLoan {
                            base: left_place,
                            field: index,
                        },
                        field_loan_ty,
                        span,
                    )?;
                    let right_field = self.value(
                        ROp::SharedFieldLoan {
                            base: right_place,
                            field: index,
                        },
                        field_loan_ty,
                        span,
                    )?;
                    let next = self.body.block();
                    let fail = self.body.block();
                    if field_plan.uses_loans() {
                        self.branch_move_value_equality(
                            field_plan,
                            left_field,
                            right_field,
                            (next, fail),
                            span,
                        )?;
                    } else {
                        let left_val = self.value(
                            ROp::ReadLoan { loan: left_field },
                            EntityType::Value(field_ssa),
                            span,
                        )?;
                        let right_val = self.value(
                            ROp::ReadLoan { loan: right_field },
                            EntityType::Value(field_ssa),
                            span,
                        )?;
                        self.branch_value_equality(
                            field_plan,
                            left_val,
                            right_val,
                            (next, fail),
                            span,
                        )?;
                    }
                    self.block = Some(fail);
                    self.push(ROp::BorrowEnd { loan: right_field }, Vec::new(), span)?;
                    self.push(ROp::BorrowEnd { loan: left_field }, Vec::new(), span)?;
                    self.push(ROp::BorrowEnd { loan: right_place }, Vec::new(), span)?;
                    self.push(ROp::BorrowEnd { loan: left_place }, Vec::new(), span)?;
                    self.goto(unequal, span)?;
                    self.block = Some(next);
                    self.push(ROp::BorrowEnd { loan: right_field }, Vec::new(), span)?;
                    self.push(ROp::BorrowEnd { loan: left_field }, Vec::new(), span)?;
                }
                self.push(ROp::BorrowEnd { loan: right_place }, Vec::new(), span)?;
                self.push(ROp::BorrowEnd { loan: left_place }, Vec::new(), span)?;
            }
            self.goto(equal, span)?;
            self.block = Some(other_case);
        }
        self.goto(unequal, span)
    }
}
