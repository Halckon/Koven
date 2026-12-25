//! SPEC-1334：lambda 入口为“形成时已收窄为非空”的捕获重建证明。
use lang_frontend::source::Span;

use super::super::{Builder, View};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind, SsaTypeId, SsaTypeKind},
    refine::{
        RefineThunk, RefineThunkCapture,
        body::{BlockRef, RAbort, RTerm},
    },
};

impl Builder<'_, '_> {
    /// 环境里保存的是可空表示；前端证明它在形成时非空，且借用期内不可写。
    /// 空值边不可达，仍以 `Abort` 收口，不把前端证明当成未检查的取值。
    pub(super) fn narrow_captures(&mut self, thunk: &RefineThunk) -> Result<(), LoweringError> {
        for capture in &thunk.captures {
            let Some(inner) = self.inputs.thunk_entry_narrowing(thunk, capture) else {
                continue;
            };
            let inner_ssa = self.ssa_type(inner, capture.span)?;
            if self.move_only(inner) {
                self.open_capture_view(capture, inner_ssa, capture.span)?;
            } else {
                let owner = self.copyable_read(capture.symbol, capture.span)?;
                let absent = self.body.block();
                let payload =
                    self.unwrap_copyable_nullable(owner, inner_ssa, absent, capture.span)?;
                self.record_narrowing(capture.symbol, payload, capture.span)?;
                self.abort_absent(absent, capture.span)?;
            }
        }
        Ok(())
    }

    /// MoveOnly 内值只以共享视图读取，视图与捕获借用一同在返回前结束。
    fn open_capture_view(
        &mut self,
        capture: &RefineThunkCapture,
        inner: SsaTypeId,
        span: Span,
    ) -> Result<(), LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let source = *self.borrowed.get(&capture.symbol).ok_or_else(missing)?;
        let EntityType::Loan { target, .. } = self.body.slots[source.0] else {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        };
        let supported = match self.types.ssa_types.get(target.index()) {
            Some(SsaTypeKind::InlineNullable {
                inner: actual,
                niche: true,
            }) => *actual == inner,
            Some(SsaTypeKind::NullableHandle { inner: actual }) => {
                *actual == inner
                    && matches!(
                        self.types.ssa_types.get(inner.index()),
                        Some(
                            SsaTypeKind::SharedOwner { .. }
                                | SsaTypeKind::HeapOwner {
                                    payload: Some(_),
                                    boxed: false,
                                    ..
                                }
                        )
                    )
            }
            _ => false,
        };
        if !supported {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        }
        let view = self.body.slot(EntityType::Loan {
            kind: LoanKind::Shared,
            target: inner,
        });
        let present = self.body.block();
        let absent = self.body.block();
        self.body.blocks[present.0].view = Some(view);
        self.terminate(
            RTerm::NullBranch {
                owner: source,
                when_null: absent,
                when_non_null: present,
            },
            span,
        )?;
        self.block = Some(present);
        self.active_views.push(View {
            symbol: capture.symbol,
            slot: view,
            target: present,
            borrowed_source: Some(source),
            when_scope: None,
        });
        self.abort_absent(absent, span)
    }

    /// 收口不可达的空值边，随后回到非空路径。
    fn abort_absent(&mut self, absent: BlockRef, span: Span) -> Result<(), LoweringError> {
        let present = self.block.replace(absent);
        self.terminate(RTerm::Abort(RAbort::NullAssertion), span)?;
        self.block = present;
        Ok(())
    }
}
