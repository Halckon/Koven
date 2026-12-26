//! SPEC-1334：lambda 入口为“形成时已收窄为非空”的可复制捕获重建证明。
use lang_frontend::source::Span;

use super::super::Builder;
use crate::ssa::{
    lowering_support::LoweringError,
    refine::{
        RefineThunk,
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
            let inner = self.ssa_type(inner, capture.span)?;
            let owner = self.copyable_read(capture.symbol, capture.span)?;
            let absent = self.body.block();
            let payload = self.unwrap_copyable_nullable(owner, inner, absent, capture.span)?;
            self.record_narrowing(capture.symbol, payload, capture.span)?;
            self.abort_absent(absent, capture.span)?;
        }
        Ok(())
    }

    /// 收口不可达的空值边，随后回到非空路径。
    fn abort_absent(&mut self, absent: BlockRef, span: Span) -> Result<(), LoweringError> {
        let present = self.block.replace(absent);
        self.terminate(RTerm::Abort(RAbort::NullAssertion), span)?;
        self.block = present;
        Ok(())
    }
}
