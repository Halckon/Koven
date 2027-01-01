//! 运行时字段布局分类谓词（无副作用）。

use lang_frontend::type_checking::{
    BuiltinType, CompilationUnitTypes, IntrinsicTypeConstructor, NominalKind, UnitTypeId,
    UnitTypeKind,
};

/// `Box` 或 `Rc` 堆间接句柄。
pub(super) fn is_box_or_rc(typed: &CompilationUnitTypes, ty: UnitTypeId) -> bool {
    matches!(
        typed.types().get(ty),
        Some(UnitTypeKind::Intrinsic {
            constructor: IntrinsicTypeConstructor::Box | IntrinsicTypeConstructor::Rc,
            ..
        })
    )
}

/// class、值类与枚举：它们的可空形式已有布局与析构规则。
pub(super) fn nominal_payload(typed: &CompilationUnitTypes, ty: UnitTypeId) -> bool {
    matches!(
        typed.types().get(ty),
        Some(UnitTypeKind::Nominal { declaration, .. })
            if typed
                .signatures()
                .declaration(*declaration)
                .and_then(|signature| signature.nominal())
                .is_some_and(|nominal| matches!(
                    nominal.kind(),
                    NominalKind::Class | NominalKind::ValueClass | NominalKind::EnumClass
                ))
    )
}

/// 顺序容器、Map、`Box` 与 `Rc`：它们的可空形式已有布局与析构规则。
pub(super) fn is_heap_intrinsic(typed: &CompilationUnitTypes, ty: UnitTypeId) -> bool {
    matches!(
        typed.types().get(ty),
        Some(UnitTypeKind::Intrinsic {
            constructor: IntrinsicTypeConstructor::Array
                | IntrinsicTypeConstructor::List
                | IntrinsicTypeConstructor::MutableList
                | IntrinsicTypeConstructor::Map
                | IntrinsicTypeConstructor::MutableMap
                | IntrinsicTypeConstructor::Box
                | IntrinsicTypeConstructor::Rc,
            ..
        })
    )
}

/// SPEC-0946：直接可空字段的 Copyable 标量内层，与 `T?` 代入标量后同走 ADR-0033 内联可空布局
/// （存在位 + 内联载荷）。`Unit?` 的载荷为零大小，仍由存在位区分空值。
pub(super) fn nullable_scalar_field_inner(typed: &CompilationUnitTypes, inner: UnitTypeId) -> bool {
    matches!(
        typed.types().get(inner),
        Some(UnitTypeKind::Builtin(
            BuiltinType::Boolean
                | BuiltinType::Unit
                | BuiltinType::Char
                | BuiltinType::Float
                | BuiltinType::Double
                | BuiltinType::Byte
                | BuiltinType::Short
                | BuiltinType::Int
                | BuiltinType::Long
                | BuiltinType::UByte
                | BuiltinType::UShort
                | BuiltinType::UInt
                | BuiltinType::ULong
        ))
    )
}
