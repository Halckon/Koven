//! 借用的 MoveOnly 枚举：读取判别值，并按已证明的 case 借出载荷（SPEC-1395）。
use lang_frontend::{name_resolution::UnitSymbolId, source::Span, type_checking::UnitTypeId};

use super::super::Builder;
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind},
    refine::{
        body::{RAbort, ROp, RTerm, Slot},
        borrowed_box::CaseField,
    },
};

impl Builder<'_, '_> {
    /// 借用枚举名称（或借用 `this`）当前持有的共享借用。
    pub(in crate::ssa::refine::build) fn borrowed_enum_loan(
        &self,
        symbol: UnitSymbolId,
        root: UnitTypeId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let loan = if self
            .inputs
            .borrowed_enum_this(root)
            .is_some_and(|(_, receiver)| receiver == symbol)
        {
            self.receiver
        } else {
            self.borrowed.get(&symbol).copied()
        }
        .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let expected = EntityType::Loan {
            kind: LoanKind::Shared,
            target: self.ssa_type(root, span)?,
        };
        (self.body.slots[loan.0] == expected)
            .then_some(loan)
            .ok_or_else(|| error(LoweringErrorKind::InvalidModel, span))
    }

    /// 载荷借用；第二项存在时由调用方在用完后归还。`when` 分支内复用该分支的载荷借用。
    /// `is` 收窄没有分支级借用：SSA 只承认紧邻判别测试真边上的载荷，因此就地再测一次，
    /// 已由前端证明不可达的失败边直接中止。
    pub(in crate::ssa::refine::build) fn borrowed_case_loan(
        &mut self,
        field: CaseField,
        span: Span,
    ) -> Result<(Slot, Option<Slot>), LoweringError> {
        let active = self.borrowed_cases.iter().rev().find_map(|(case, loan)| {
            (*case == field.case && self.active_views.iter().any(|view| view.slot == *loan))
                .then_some(*loan)
        });
        if let Some(loan) = active {
            return Ok((loan, None));
        }
        if !field.typed_case {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        let case = field.case;
        let owner = self.borrowed_enum_loan(case.symbol, case.root, span)?;
        let (_, variant, payload) = self.variant(case.root, case.case, span)?;
        let condition = self.variant_test(owner, variant, false, span)?;
        let matched = self.body.block();
        let missed = self.body.block();
        self.terminate(
            RTerm::Branch {
                condition,
                when_true: matched,
                when_false: missed,
            },
            span,
        )?;
        self.block = Some(missed);
        self.terminate(RTerm::Abort(RAbort::UnmatchedWhen), span)?;
        self.block = Some(matched);
        let loan = self.value(
            ROp::TaggedPayloadPlace { owner, variant },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: payload,
            },
            span,
        )?;
        Ok((loan, Some(loan)))
    }
}
