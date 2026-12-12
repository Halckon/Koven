//! SPEC-0935：MoveOnly enum 的消费式匹配。owned subject 被 `is` 收窄后取出 MoveOnly payload，
//! 整体消费 subject，同一 case 的其余 MoveOnly payload 当场 drop。
use lang_frontend::{name_resolution::UnitSymbolId, source::Span, type_checking::UnitTypeId};

use super::Builder;
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, SsaTypeId},
    refine::body::{RAbort, ROp, RTerm, Slot},
};

impl Builder<'_, '_> {
    /// SPEC-0935：整体消费 owned subject，取出 `field`；同一 case 的其余 payload 当场 drop。
    pub(super) fn take_case_payload(
        &mut self,
        owner: Slot,
        (root, case): (UnitTypeId, UnitSymbolId),
        (variant, payload): (usize, SsaTypeId),
        field: usize,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        // 仅 MoveOnly 的其余 payload 需要 drop；Copyable 分量直接丢弃。
        let case_index = self
            .enum_signature(root, span)?
            .enum_cases()
            .iter()
            .position(|signature| signature.type_symbol() == case)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let move_only = crate::ssa::unit_plan::resolve_enum_runtime_payload_types(
            self.inputs.typed,
            root,
            span,
        )?
        .swap_remove(case_index)
        .into_iter()
        .map(|ty| self.move_only(self.c(ty)))
        .collect::<Vec<_>>();
        let Some(crate::ssa::model::SsaTypeKind::Aggregate { fields, .. }) =
            self.types.ssa_types.get(payload.index())
        else {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        };
        let fields = fields.clone();
        if field >= fields.len() || move_only.len() != fields.len() {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        // TaggedTake 需要同一 owner 的精确 tag 测试正边；流事实已证明 case，另一边不可达。
        let matched = self.variant_test(owner, variant, false, span)?;
        let active = self.body.block();
        let unreachable = self.body.block();
        self.terminate(
            RTerm::Branch {
                condition: matched,
                when_true: active,
                when_false: unreachable,
            },
            span,
        )?;
        self.enter(unreachable);
        self.terminate(RTerm::Abort(RAbort::UnmatchedWhen), span)?;
        self.enter(active);
        let aggregate = self.value(
            ROp::TaggedTake { owner, variant },
            EntityType::Value(payload),
            span,
        )?;
        let parts = fields
            .iter()
            .map(|ty| self.body.slot(EntityType::Value(*ty)))
            .collect::<Vec<_>>();
        self.push(ROp::AggregateExplode { aggregate }, parts.clone(), span)?;
        for (index, part) in parts.iter().enumerate() {
            if index != field && move_only[index] {
                self.push(ROp::Drop { owner: *part }, Vec::new(), span)?;
            }
        }
        Ok(parts[field])
    }
}
