//! Body emission for the exact provider prefix of a retained callable.
use super::*;

impl Builder<'_, '_> {
    pub(super) fn retained_provider_body(
        &mut self,
        owner: super::super::Slot,
        call_span: Span,
        body: StatementId,
        has_competing_guard: bool,
        span: Span,
    ) -> Result<bool, LoweringError> {
        if has_competing_guard {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        self.push(
            ROp::CallableInvoke {
                callable: owner,
                arguments: Vec::new(),
            },
            Vec::new(),
            call_span,
        )?;
        self.drops(UnitDropPoint::AfterStatement(UnitStatementId::new(
            self.inputs.source_unit,
            body,
        )))?;
        Ok(true)
    }

    pub(in crate::ssa::refine::build) fn statement_span(
        &self,
        statement: StatementId,
    ) -> Result<Span, LoweringError> {
        self.inputs
            .parsed
            .ast()
            .statements()
            .get(statement)
            .map(|node| node.span())
            .map_err(|_| error(LoweringErrorKind::MissingFact, self.inputs.span))
    }

    pub(super) fn seq_for_frame(&self, statement: UnitStatementId) -> Option<SeqForFrame> {
        self.loops
            .iter()
            .rev()
            .find(|frame| frame.statement == statement)
            .and_then(|frame| frame.seq_for)
    }

    pub(super) fn map_for_frame(&self, statement: UnitStatementId) -> Option<MapForFrame> {
        self.loops
            .iter()
            .rev()
            .find(|frame| frame.statement == statement)
            .and_then(|frame| frame.map_for)
    }
}
