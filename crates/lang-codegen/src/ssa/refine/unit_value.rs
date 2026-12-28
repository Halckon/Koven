//! Guide 03「`Unit` 值」：裸名 `Unit` 的使用点（SPEC-1396）。
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::{Namespace, UnitReferenceTarget},
    parser::Expression,
    type_checking::{BuiltinType, UnitExpressionId, UnitTypeKind},
};

use super::RefineInputs;

impl RefineInputs<'_> {
    /// 前端只在没有同名值时把 `Unit` 解析到内建类型，因此类型身份加静态类型即可判定。
    pub(super) fn is_unit_value(&self, expression: ExpressionId) -> bool {
        let Ok(node) = self.parsed.ast().expressions().get(expression) else {
            return false;
        };
        let id = UnitExpressionId::new(self.source_unit, expression);
        matches!(node.payload(), Expression::Name)
            && matches!(
                self.typed
                    .expression_type(id)
                    .and_then(|ty| self.typed.types().get(ty)),
                Some(UnitTypeKind::Builtin(BuiltinType::Unit))
            )
            && self
                .names
                .names()
                .references_at(self.source_unit, node.span())
                .iter()
                .any(|reference| {
                    reference.namespace() == Some(Namespace::Type)
                        && matches!(reference.target(), UnitReferenceTarget::External(_))
                })
    }
}
