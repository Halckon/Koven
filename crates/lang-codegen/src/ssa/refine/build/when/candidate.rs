//! SPEC-1572：可复制主体的普通条件按 `subject == candidate` 比较，候选可以是可空的。
use lang_frontend::{
    ast::ExpressionId,
    parser::{WhenCondition, WhenEntry},
    source::Span,
    type_checking::{UnitExpressionId, UnitTypeId},
};

use super::{
    super::{Builder, Slot},
    WhenSubject,
};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::SsaTypeId,
    refine::body::BlockRef,
};

impl Builder<'_, '_> {
    /// 候选是 `root` 的无载荷 case：只比较判别值，不构造候选。
    pub(super) fn case_candidate(
        &self,
        candidate: ExpressionId,
        root: UnitTypeId,
    ) -> Result<bool, LoweringError> {
        let id = self.unit(self.ungrouped_expr(candidate)?);
        Ok(self.inputs.payloadless_case(id, root))
    }

    pub(super) fn case_candidate_test(
        &mut self,
        subject: WhenSubject,
        root: UnitTypeId,
        candidate: ExpressionId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let variant = self.case_value_variant(root, candidate, span)?;
        let tag = match subject {
            WhenSubject::Tag(tag) => tag,
            // 判别值在每条条件前重新读出，与 `is C` 相同。
            WhenSubject::Value(owner) | WhenSubject::BorrowedTag { loan: owner, .. } => {
                self.discriminant(owner, span)?
            }
            _ => return Err(error(LoweringErrorKind::UnsupportedNode, span)),
        };
        self.variant_tag_test(tag, variant, false, span)
    }

    /// 可复制枚举主体是否有须求值的条件：求值期间主体的绑定可能被改写，先取得原值。
    pub(super) fn enum_value_selector(
        &self,
        control: UnitExpressionId,
        root: Option<UnitTypeId>,
        entries: &[WhenEntry],
    ) -> Result<bool, LoweringError> {
        let Some(root) = root.filter(|root| !self.move_only(*root)) else {
            return Ok(false);
        };
        for (entry, row) in entries.iter().enumerate() {
            for (alternative, condition) in row.conditions.iter().enumerate() {
                if self.inputs.is_when_membership(control, entry, alternative)
                    || matches!(condition, WhenCondition::Expression(candidate)
                        if !self.case_candidate(*candidate, root)?)
                {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// 可空主体与可空候选：两侧同为 `null`，或同为非空且载荷相等。候选总是求值一次。
    /// `payload` 是先前 `null` 条件落空后取得的主体载荷。
    pub(super) fn nullable_candidate(
        &mut self,
        (owner, payload): (Slot, Option<Slot>),
        (inner, inner_type): (SsaTypeId, UnitTypeId),
        candidate: ExpressionId,
        (matched, next): (BlockRef, BlockRef),
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some(candidate) = self.required(candidate)? else {
            return Ok(());
        };
        let payload = match payload {
            Some(payload) => payload,
            None => {
                let absent = self.body.block();
                let payload = self.unwrap_copyable_nullable(owner, inner, absent, span)?;
                let present = self.block.replace(absent);
                self.unwrap_copyable_nullable(candidate, inner, matched, span)?;
                self.goto(next, span)?;
                self.block = present;
                payload
            }
        };
        let candidate = self.unwrap_copyable_nullable(candidate, inner, next, span)?;
        self.branch_payload_equality_for(inner_type, payload, candidate, (matched, next), span)
    }
}
