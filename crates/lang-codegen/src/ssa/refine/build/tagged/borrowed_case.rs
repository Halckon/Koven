//! 借用的 MoveOnly 枚举：读取判别值，并按已证明的 case 借出载荷（SPEC-1395）。
use lang_frontend::source::Span;

use super::super::Builder;
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    refine::{
        body::{RAbort, RTerm, Slot},
        borrowed_box::CaseField,
    },
};

impl Builder<'_, '_> {
    /// 载荷借用；第二项按建立次序列出须由调用方在用完后逆序归还的借用。`when` 分支内复用该分支的载荷借用。
    /// `is` 收窄没有分支级借用：SSA 只承认紧邻判别测试真边上的载荷，因此就地再测一次，
    /// 已由前端证明不可达的失败边直接中止。
    pub(in crate::ssa::refine::build) fn borrowed_case_loan(
        &mut self,
        field: CaseField,
        span: Span,
    ) -> Result<(Slot, Vec<Slot>), LoweringError> {
        let active = self.borrowed_cases.iter().rev().find_map(|(case, loan)| {
            (*case == field.case && self.active_views.iter().any(|view| view.slot == *loan))
                .then_some(*loan)
        });
        if let Some(loan) = active {
            return Ok((loan, Vec::new()));
        }
        if !field.typed_case {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        let case = field.case;
        let (owner, view) = self.borrowed_enum_loan(case.root, case.symbol, span)?;
        let (_, variant, _) = self.variant(case.root, case.case, span)?;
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
        let loan = self.select_borrowed_case(case, owner, span)?;
        Ok((loan, view.into_iter().chain([loan]).collect()))
    }
}
