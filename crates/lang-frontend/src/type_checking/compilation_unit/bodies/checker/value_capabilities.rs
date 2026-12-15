//! Guide 03 值语义能力在函数体检查中的查询：Equatable 准入与 Comparable 排序（SPEC-0896/0897/0900）。

use crate::type_checking::{BuiltinType, UnitTypeId, UnitTypeKind};

use super::BodyChecker;

impl BodyChecker<'_> {
    /// SPEC-0897：相等运算的 Equatable 否定判定（见 `CompilationUnitSignatures::rejects_equality`）。
    pub(super) fn rejects_equality(
        &self,
        left: super::ExpressionCheck,
        right: super::ExpressionCheck,
    ) -> bool {
        self.signatures.rejects_equality(left.ty, right.ty)
    }

    pub(super) fn is_equatable_type(&self, ty: UnitTypeId) -> bool {
        self.signatures.satisfies_equatable_bound(ty)
    }

    /// SPEC-0900：类型实参是否满足 `Comparable` 上界。
    pub(super) fn is_comparable_type(&self, ty: UnitTypeId) -> bool {
        self.signatures.satisfies_comparable_bound(ty)
    }

    /// SPEC-0900/0962：`<`/`>`/`<=`/`>=` 的操作数类型——数值、`Char`、`String` 或带 `Comparable`
    /// 上界的类型参数。
    pub(super) fn is_orderable(&self, ty: UnitTypeId) -> bool {
        self.is_numeric(ty)
            || self.is_builtin(ty, BuiltinType::Char)
            || self.is_builtin(ty, BuiltinType::String)
            || (matches!(
                self.signatures.types().get(ty),
                Some(UnitTypeKind::TypeParameter(_))
            ) && self.is_comparable_type(ty))
    }
}
