//! Ordered operand checking retains suffix diagnostics without publishing unreachable exits.
use crate::parser::CallArgument;

use super::{
    BodyChecker, CompilationUnitTypeError, ExpressionCheck, ExpressionId, SourceUnitId, Span,
    UnitExpressionId, UnitTypeId, while_flow::PendingControlSite,
};

pub(super) struct CallOperandFlow {
    ordinary: bool,
    pending: bool,
    track_pending: bool,
}

impl CallOperandFlow {
    pub(super) fn new(track_pending: bool) -> Self {
        Self {
            ordinary: true,
            pending: true,
            track_pending,
        }
    }

    pub(super) fn after_receiver(
        checker: &BodyChecker<'_>,
        source: SourceUnitId,
        receiver: ExpressionId,
        checked: ExpressionCheck,
    ) -> Result<Self, CompilationUnitTypeError> {
        let mut flow = Self::new(checker.tracks_pending_call_flow());
        flow.ordinary = checked.falls_through;
        flow.pending = flow.ordinary
            && (!flow.track_pending
                || checker.has_pending_expression_exit(source, receiver, checked)?);
        Ok(flow)
    }

    pub(super) fn record_completion(
        &self,
        checker: &mut BodyChecker<'_>,
        expression: UnitExpressionId,
    ) {
        if self.track_pending {
            checker.note_pending_exit(PendingControlSite::Expression(expression), self.pending);
        }
    }

    pub(super) fn falls_through(&self) -> bool {
        self.ordinary
    }

    pub(super) fn has_pending_exit(&self) -> bool {
        self.pending
    }

    pub(super) fn check(
        &mut self,
        checker: &mut BodyChecker<'_>,
        source: SourceUnitId,
        expression: ExpressionId,
        expected: Option<UnitTypeId>,
        expected_span: Option<Span>,
        return_type: UnitTypeId,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        let result = checker.check_loop_paths(self.ordinary, self.pending, |checker| {
            checker.check_expression(source, expression, expected, expected_span, return_type)
        })?;
        self.ordinary &= result.falls_through;
        if self.pending {
            self.pending = result.falls_through
                && (!self.track_pending
                    || checker.has_pending_expression_exit(source, expression, result)?);
        }
        Ok(result)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_rejected_after_receiver(
        checker: &mut BodyChecker<'_>,
        source: SourceUnitId,
        expression: ExpressionId,
        receiver: ExpressionId,
        receiver_result: ExpressionCheck,
        arguments: &[CallArgument],
        return_type: UnitTypeId,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        let mut flow = Self::after_receiver(checker, source, receiver, receiver_result)?;
        for argument in arguments {
            flow.check(checker, source, argument.value, None, None, return_type)?;
        }
        flow.record_completion(checker, UnitExpressionId::new(source, expression));
        Ok(ExpressionCheck {
            ty: checker.error_type(),
            falls_through: flow.falls_through(),
        })
    }
}
