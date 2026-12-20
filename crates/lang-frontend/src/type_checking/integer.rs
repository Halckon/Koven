use super::{BuiltinType, TypeId};
use crate::ast::ExpressionId;

/// 编译器绑定的整数操作身份。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntegerOperationKind {
    /// 在接收者类型位宽内逐位取反。
    Invert,
    /// 按目标整数数学值域检查后转换；越界沿既有 Abort。
    CheckedConvert,
    /// 按相同值域检查后转换；越界交付目标类型的 null。
    ConvertOrNull,
    /// 两个同型整数之间的可恢复运算。
    CheckedArithmetic(CheckedIntegerOperator),
}

impl IntegerOperationKind {
    /// 是否以可空结果报告失败。
    #[must_use]
    pub const fn has_nullable_result(self) -> bool {
        matches!(self, Self::ConvertOrNull | Self::CheckedArithmetic(_))
    }
}

/// Guide 为整数定义的五种可恢复运算。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckedIntegerOperator {
    /// 加法。
    Add,
    /// 减法。
    Subtract,
    /// 乘法。
    Multiply,
    /// 除法。
    Divide,
    /// 取余。
    Remainder,
}

/// Phase 2 已确认整数 receiver 的具名操作；下游不再解释成员拼写。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IntegerOperationDescriptor {
    expression: ExpressionId,
    receiver: ExpressionId,
    argument: Option<ExpressionId>,
    receiver_type: TypeId,
    result_type: TypeId,
    kind: IntegerOperationKind,
}
impl IntegerOperationDescriptor {
    #[cfg(test)]
    pub(crate) const fn new(
        expression: ExpressionId,
        receiver: ExpressionId,
        argument: Option<ExpressionId>,
        receiver_type: TypeId,
        result_type: TypeId,
        kind: IntegerOperationKind,
    ) -> Self {
        Self {
            expression,
            receiver,
            argument,
            receiver_type,
            result_type,
            kind,
        }
    }
    /// 返回调用表达式的稳定身份。
    #[must_use]
    pub const fn expression(self) -> ExpressionId {
        self.expression
    }
    /// 返回仅求值一次的整数接收者。
    #[must_use]
    pub const fn receiver(self) -> ExpressionId {
        self.receiver
    }
    /// 返回在接收者之后求值的实参。
    #[must_use]
    pub const fn argument(self) -> Option<ExpressionId> {
        self.argument
    }
    /// 返回已绑定的整数类型。
    #[must_use]
    pub const fn receiver_type(self) -> TypeId {
        self.receiver_type
    }
    /// 返回操作的目标结果类型。
    #[must_use]
    pub const fn result_type(self) -> TypeId {
        self.result_type
    }
    /// 返回稳定 intrinsic 身份。
    #[must_use]
    pub const fn kind(self) -> IntegerOperationKind {
        self.kind
    }
}

/// compiler-bound 成员候选；仅在真实整数 receiver 上取得此身份。
pub(crate) fn integer_member(name: &str) -> Option<(IntegerOperationKind, Option<BuiltinType>)> {
    let arithmetic = match name {
        "checkedPlus" => Some(CheckedIntegerOperator::Add),
        "checkedMinus" => Some(CheckedIntegerOperator::Subtract),
        "checkedTimes" => Some(CheckedIntegerOperator::Multiply),
        "checkedDiv" => Some(CheckedIntegerOperator::Divide),
        "checkedRem" => Some(CheckedIntegerOperator::Remainder),
        _ => None,
    };
    if let Some(operator) = arithmetic {
        return Some((IntegerOperationKind::CheckedArithmetic(operator), None));
    }
    if name == "inv" {
        return Some((IntegerOperationKind::Invert, None));
    }
    let (name, kind) = match name.strip_suffix("OrNull") {
        Some(name) => (name, IntegerOperationKind::ConvertOrNull),
        None => (name, IntegerOperationKind::CheckedConvert),
    };
    let target = match name {
        "toByte" => BuiltinType::Byte,
        "toShort" => BuiltinType::Short,
        "toInt" => BuiltinType::Int,
        "toLong" => BuiltinType::Long,
        "toUByte" => BuiltinType::UByte,
        "toUShort" => BuiltinType::UShort,
        "toUInt" => BuiltinType::UInt,
        "toULong" => BuiltinType::ULong,
        "toFloat" => BuiltinType::Float,
        "toDouble" => BuiltinType::Double,
        // Guide 04（v0.60）：成员形只承认 `toCharOrNull()`；Abort 形拼写为 `Char(code)`，
        // `toChar()` 在此识别只为由准入规则给出统一的 L0080。
        "toChar" => BuiltinType::Char,
        _ => return None,
    };
    Some((kind, Some(target)))
}

/// Guide 04（v0.59）：编译器绑定数值操作允许的 receiver/目标组合。
///
/// 整数 receiver 保留全部既有操作，另可无失败地 `toFloat()`/`toDouble()`；浮点 receiver 只有
/// 显式转换：向零截断到 Int/Long/UInt/ULong（含 OrNull），及浮点位宽间的舍入转换。
/// 浮点目标从不失败，因此没有 `toFloatOrNull`/`toDoubleOrNull`。
pub(crate) fn admits_numeric_operation(
    receiver: BuiltinType,
    kind: IntegerOperationKind,
    target: Option<BuiltinType>,
) -> bool {
    let float_target = matches!(target, Some(BuiltinType::Float | BuiltinType::Double));
    let truncating_target = matches!(
        target,
        Some(BuiltinType::Int | BuiltinType::Long | BuiltinType::UInt | BuiltinType::ULong)
    );
    if is_integer_builtin(receiver) {
        return match kind {
            IntegerOperationKind::CheckedConvert => {
                float_target || target.is_some_and(is_integer_builtin)
            }
            IntegerOperationKind::ConvertOrNull => {
                target.is_some_and(is_integer_builtin)
                    || (receiver == BuiltinType::Int && target == Some(BuiltinType::Char))
            }
            IntegerOperationKind::Invert | IntegerOperationKind::CheckedArithmetic(_) => true,
        };
    }
    if !matches!(receiver, BuiltinType::Float | BuiltinType::Double) {
        return false;
    }
    match kind {
        IntegerOperationKind::CheckedConvert => float_target || truncating_target,
        IntegerOperationKind::ConvertOrNull => truncating_target,
        IntegerOperationKind::Invert | IntegerOperationKind::CheckedArithmetic(_) => false,
    }
}

/// Guide 04（v0.60）：只经专用语法取得的码点转换——`c.code`（Char→Int，从不失败）与
/// `Char(code)`（Int→Char，代理区或越界 Abort）。成员调用闸门不使用本规则，因此 `c.toInt()`
/// 与 `code.toChar()` 仍不可用。
pub(crate) fn admits_code_point_form(
    receiver: BuiltinType,
    kind: IntegerOperationKind,
    target: BuiltinType,
) -> bool {
    kind == IntegerOperationKind::CheckedConvert
        && matches!(
            (receiver, target),
            (BuiltinType::Char, BuiltinType::Int) | (BuiltinType::Int, BuiltinType::Char)
        )
}

/// Type pairs representable by the checked scalar conversion instruction.
///
/// Both the aborting and nullable source forms lower to that instruction.
/// This only checks the endpoint types: syntax-specific admission (including
/// code-point forms) and the choice of failure edge remain separate.
#[must_use]
pub fn admits_checked_numeric_representation(source: BuiltinType, target: BuiltinType) -> bool {
    let kind = IntegerOperationKind::CheckedConvert;
    admits_numeric_operation(source, kind, Some(target))
        || admits_code_point_form(source, kind, target)
}

pub(crate) fn is_integer_builtin(builtin: BuiltinType) -> bool {
    matches!(
        builtin,
        BuiltinType::Byte
            | BuiltinType::Short
            | BuiltinType::Int
            | BuiltinType::Long
            | BuiltinType::UByte
            | BuiltinType::UShort
            | BuiltinType::UInt
            | BuiltinType::ULong
    )
}
