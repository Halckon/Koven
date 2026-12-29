//! The owned callable temporary produced by an explicit callee expression. No callable
//! origin or layout is synthesized.
use super::*;
use crate::{
    source::Span,
    type_checking::{CallableResultSource, UnitCallTarget},
};

impl DropPlanner<'_, '_> {
    pub(super) fn explicit_function_callee(
        &self,
        outer: ExpressionId,
        mut callee: ExpressionId,
    ) -> Result<Option<(ExpressionId, Span)>, OwnershipCheckingError> {
        let authored = callee;
        loop {
            let node = self.checker.parsed.ast().expressions().get(callee)?;
            match node.payload() {
                Expression::Group { expression } => callee = *expression,
                Expression::CallableReference { receiver: None, .. } => {
                    return Ok(self
                        .checker
                        .named_callable(callee)
                        .map(|_| (callee, node.span())));
                }
                Expression::Call { .. } if self.returned_callable_callee(outer, callee) => {
                    // The authored callee, parentheses included, is the evaluated temporary.
                    let span = self
                        .checker
                        .parsed
                        .ast()
                        .expressions()
                        .get(authored)?
                        .span();
                    return Ok(Some((authored, span)));
                }
                _ => return Ok(None),
            }
        }
    }

    /// SPEC-1562: `make(x)(y)` invokes the callable a named function or method just returned.
    /// Like any other borrowed call operand, that temporary is held until the invocation
    /// returns (Guide 07); an argument that leaves early retires it on its own exit. A result
    /// borrowed from the callable would have to outlive the call, so it is not covered.
    fn returned_callable_callee(&self, outer: ExpressionId, factory: ExpressionId) -> bool {
        let checker = self.checker;
        let typed = checker.typed;
        let factory = checker.unit_expression(factory);
        typed
            .call(checker.unit_expression(outer))
            .is_some_and(|call| {
                call.target() == UnitCallTarget::FunctionValue
                    && call.result_source() == CallableResultSource::Owned
            })
            && typed.call(factory).is_some_and(|call| {
                matches!(
                    call.target(),
                    UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
                ) && call.result_source() == CallableResultSource::Owned
            })
            && typed.expression_falls_through(factory) == Some(true)
    }
}
