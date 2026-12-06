//! 宿主解析资源标签，共享构造目标、字段映射和资源声明的核对。
use super::{Source, resource};
use koven_offline_kernel::input::Span;
use lang_frontend::{
    ast::ExpressionId,
    type_checking::{
        BuiltinType, ExpressionCategory, UnitConstructionTarget, UnitTypeId, UnitTypeKind,
    },
};

impl Source<'_> {
    pub(crate) fn resource_constructor(
        &self,
        expr: ExpressionId,
        label: impl FnOnce(ExpressionId) -> Result<Span, String>,
    ) -> Result<(UnitTypeId, Span), String> {
        let value = self.direct_operand(expr)?;
        let literal = label(value)?;
        let ctor = self
            .typed
            .construction(self.id(expr))
            .ok_or("expected a resolved constructor")?;
        let UnitConstructionTarget::Nominal(owner) = ctor.target() else {
            return Err("expected direct nominal construction".into());
        };
        let [arg] = ctor.arguments() else {
            return Err("expected one constructor field argument".into());
        };
        let ty = ctor.result_type();
        let string = self.builtin(BuiltinType::String)?;
        if !matches!(self.typed.types().get(ty), Some(UnitTypeKind::Nominal { declaration, arguments })
            if *declaration == owner && arguments.is_empty())
            || self.typed.expression_type(self.id(expr)) != Some(ty)
            || arg.argument() != self.id(value)
            || arg.parameter_index() != 0
            || arg.evaluation_index() != 0
            || self.typed.expression_type(self.id(value)) != Some(string)
            || arg.parameter_type() != string
            || arg.category() != ExpressionCategory::Temporary
        {
            return Err("constructor type or literal field mapping differs from the source".into());
        }
        resource::check(self, owner)?;
        Ok((ty, literal))
    }
}
