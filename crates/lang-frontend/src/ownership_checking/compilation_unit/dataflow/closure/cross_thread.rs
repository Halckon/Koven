//! 跨线程交付：值或闭包环境须为 `Transferable`。
use super::*;

impl Checker<'_> {
    pub(in super::super) fn check_cross_thread_delivery(
        &mut self,
        expression: ExpressionId,
        state: &State,
    ) -> Result<(), OwnershipCheckingError> {
        let origins = self.closure_origins(expression, state)?;
        let closure = (origins.len() == 1).then(|| *origins.first().unwrap());
        let transferability = closure
            .and_then(|lambda| {
                self.closures
                    .iter()
                    .find(|descriptor| descriptor.expression() == lambda)
                    .map(|descriptor| descriptor.transferability())
            })
            .or_else(|| {
                self.typed
                    .expression_type(self.unit_expression(expression))
                    .and_then(|ty| self.transferabilities.get(ty.index()).copied())
            });
        if transferability == Some(Transferability::Transferable)
            || self.is_known_function_value(expression, state)?
        {
            return Ok(());
        }
        let primary = self.parsed.ast().expressions().get(expression)?.span();
        let mut diagnostic = Diagnostic::new(
            self.sources,
            Severity::Error,
            self.codes.non_transferable_delivery,
            "cross-thread delivery requires a Transferable value",
            primary,
        )?;
        let label = if let Some(lambda) = closure {
            self.capture_index
                .for_lambda(lambda)
                .find(|(_, capture)| {
                    capture.mode() == ClosureCaptureMode::Shared
                        || self.transferabilities.get(capture.ty().index()).copied()
                            != Some(Transferability::Transferable)
                })
                .map(|(_, capture)| capture.reference_span())
                .unwrap_or(
                    self.parsed
                        .ast()
                        .expressions()
                        .get(lambda.expression())?
                        .span(),
                )
        } else if let Some(symbol) = self.expression_root_symbol(expression)? {
            self.symbol_span(symbol)?
        } else {
            primary
        };
        diagnostic.add_label(
            self.sources,
            label,
            "non-Transferable source originates here",
        )?;
        self.diagnostics.push(diagnostic);
        Ok(())
    }

    /// 静态函数类型不能证明环境可转移；`::name` 及其 `val` 别名已知没有环境（Guide 07）。
    fn is_known_function_value(
        &self,
        mut expression: ExpressionId,
        state: &State,
    ) -> Result<bool, OwnershipCheckingError> {
        while let Expression::Group { expression: inner } =
            self.parsed.ast().expressions().get(expression)?.payload()
        {
            expression = *inner;
        }
        if self.named_callable(expression).is_some() {
            return Ok(true);
        }
        let Some(symbol) = self
            .expression_root_symbol(expression)?
            .filter(|symbol| self.variable_kinds.get(symbol) == Some(&VariableKind::Val))
        else {
            return Ok(false);
        };
        let origin = self
            .callable_sources
            .arena
            .borrow()
            .solve(|_| true)
            .get(state.origins.binding(symbol));
        Ok(matches!(
            origin,
            Some(crate::ownership_checking::UnitCallableOrigin::KnownFunction(_))
        ))
    }
}
