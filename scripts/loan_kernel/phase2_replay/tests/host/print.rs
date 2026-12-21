//! 在同一份 Phase 2 快照中核对一元调用、标准打印和纯字符串字面量。
use super::Source;
use crate::host::bytes;
use lang_frontend::{
    ast::ExpressionId,
    parser::{Expression, StringPart},
    type_checking::{
        BuiltinType, CallableResultSource, ParameterMode, UnitCallDescriptor, UnitCallTarget,
    },
};
use lang_frontend_kernel::input::Span;

impl<'a> Source<'a> {
    pub(crate) fn direct_operand(&self, expr: ExpressionId) -> Result<ExpressionId, String> {
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = self.expression(expr)?.payload()
        else {
            return Err("expected a direct unary call".into());
        };
        let [arg] = arguments.as_slice() else {
            return Err("expected one positional argument".into());
        };
        if !matches!(self.expression(*callee)?.payload(), Expression::Name)
            || !type_arguments.is_empty()
            || arg.named_prefix.is_some()
            || arg.mode_marker.is_some()
            || arg.span != self.expression(arg.value)?.span()
        {
            return Err("expected a positional direct call without a mode or type argument".into());
        }
        Ok(arg.value)
    }

    pub(crate) fn unary_call(
        &self,
        expr: ExpressionId,
    ) -> Result<(&'a UnitCallDescriptor, ExpressionId), String> {
        self.unary_call_returning(expr, BuiltinType::Unit)
    }

    /// 共享同轮签名与实参核对。仅由调用方选择本次求值位置允许的返回类型。
    pub(crate) fn unary_call_returning(
        &self,
        expr: ExpressionId,
        result: BuiltinType,
    ) -> Result<(&'a UnitCallDescriptor, ExpressionId), String> {
        let value = self.direct_operand(expr)?;
        let call = self
            .typed
            .call(self.id(expr))
            .ok_or("missing selected call")?;
        let [arg] = call.arguments() else {
            return Err("expected one resolved argument".into());
        };
        if call.receiver().is_some()
            || call.aborts()
            || arg.crosses_thread()
            || !call.instance().type_arguments().is_empty()
            || call.result_source() != CallableResultSource::Owned
            || call.return_type() != self.builtin(result)?
            || self.typed.expression_type(self.id(expr)) != Some(call.return_type())
            || arg.argument_index() != 0
            || arg.parameter_index() != 0
            || self.typed.expression_type(self.id(value)) != Some(arg.parameter_type())
        {
            return Err(format!(
                "expected a resolved synchronous unary {result:?} call"
            ));
        }
        Ok((call, value))
    }

    pub(crate) fn print_operand(&self, expr: ExpressionId) -> Result<ExpressionId, String> {
        let (call, value) = self.unary_call(expr)?;
        if self.is_string_print(call)? {
            Ok(value)
        } else {
            Err("expected the compiler-bound String println".into())
        }
    }

    pub(crate) fn is_string_print(&self, call: &UnitCallDescriptor) -> Result<bool, String> {
        let [arg] = call.arguments() else {
            return Ok(false);
        };
        Ok(matches!(call.target(), UnitCallTarget::External(_))
            && call.prints_line()
            && arg.mode() == ParameterMode::Borrow
            && arg.parameter_type() == self.builtin(BuiltinType::String)?)
    }

    pub(crate) fn literal_text(&self, expr: ExpressionId) -> Result<Span, String> {
        let node = self.expression(expr)?;
        if matches!(node.payload(), Expression::String { parts }
            if parts.iter().all(|part| matches!(part, StringPart::Text(_))))
        {
            Ok(bytes(node.span()))
        } else {
            Err("expected a plain string literal".into())
        }
    }
}
