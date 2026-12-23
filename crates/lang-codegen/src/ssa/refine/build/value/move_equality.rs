//! Loan-based structural equality for MoveOnly `value class` and `enum class` values (SPEC-1278/1261).
use lang_frontend::{source::Span, type_checking::UnitTypeId};

use super::Builder;
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind},
    refine::{
        body::{BlockRef, ROp, RTerm, Slot},
        value_equality::{EnumCaseEquality, ValueEquality},
    },
};

impl Builder<'_, '_> {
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
            ValueEquality::String => {
                let boolean = self.boolean_type(span)?;
                let condition = self.value(
                    ROp::StringEqual {
                        left: left_loan,
                        right: right_loan,
                    },
                    EntityType::Value(boolean),
                    span,
                )?;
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
