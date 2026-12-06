//! 标准源专属原语：文本存储、标准流写入（SPEC-0842/0878）与浮点数学（SPEC-0879）。
//! 公开算法留在可信 Koven 源码中。文件名与调用描述访问器 `text_primitive()` 保持原名：
//! 前者是 F6 形式化工作流的路径触发条件，后者遍布 E3 Refine 的准入判定。
use super::{BuiltinType, ExternalTypeBinding, IntrinsicCallable, TypeEnvironment};
use crate::{name_resolution::ExternalSymbolId, source::SourceId};

/// 封闭的标准源原语；只有宿主授权的对应标准源可发布调用事实。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StandardPrimitiveKind {
    /// 读取已经满足 Int 长度不变量的 UTF-8 字节数。
    ByteLength,
    /// 读取范围内的一个字节，非法索引 Abort。
    ByteAt,
    /// 严格检验字节数组，成功返回 -1，否则返回首错序列的起点。
    Utf8ErrorOffset,
    /// 复制已验证的 UTF-8 字节数组为独立 String。
    CopyBytes,
    /// 复制已验证范围与 scalar 边界的 String 字节区间。
    CopySlice,
    /// Write borrowed UTF-8 bytes to stdout and return the internal status.
    StdoutWrite,
    /// SPEC-0878: write borrowed UTF-8 bytes to stderr and return the internal status.
    StderrWrite,
    /// SPEC-0879: `koven.math` 的浮点运算，按 `double` 选择 Double 或 Float 位宽。
    Math {
        /// 具体浮点运算。
        operation: MathOperation,
        /// `true` 为 Double，`false` 为 Float。
        double: bool,
    },
}

/// `koven.math` 浮点原语的运算；语义见 Guide 13 基础数学。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MathOperation {
    /// 清除符号位。
    Abs,
    /// IEEE 754 正确舍入开方。
    Sqrt,
    /// 向负无穷取整。
    Floor,
    /// 向正无穷取整。
    Ceil,
    /// 取最近整数，恰在中间时取偶数。
    RoundHalfEven,
    /// NaN 传播、`-0.0 < 0.0` 的较小值。
    Minimum,
    /// NaN 传播、`-0.0 < 0.0` 的较大值。
    Maximum,
}

impl MathOperation {
    /// 全部运算，按原语注册顺序。
    pub const ALL: [Self; 7] = [
        Self::Abs,
        Self::Sqrt,
        Self::Floor,
        Self::Ceil,
        Self::RoundHalfEven,
        Self::Minimum,
        Self::Maximum,
    ];

    /// `min`/`max` 取两个同位宽操作数，其余为一元运算。
    pub const fn is_binary(self) -> bool {
        matches!(self, Self::Minimum | Self::Maximum)
    }

    /// 宿主原语名，例如 `mathDoubleSqrt`；只在授权的 math 源内可调用。
    pub(crate) const fn primitive_name(self, double: bool) -> &'static str {
        match (self, double) {
            (Self::Abs, true) => "mathDoubleAbs",
            (Self::Abs, false) => "mathFloatAbs",
            (Self::Sqrt, true) => "mathDoubleSqrt",
            (Self::Sqrt, false) => "mathFloatSqrt",
            (Self::Floor, true) => "mathDoubleFloor",
            (Self::Floor, false) => "mathFloatFloor",
            (Self::Ceil, true) => "mathDoubleCeil",
            (Self::Ceil, false) => "mathFloatCeil",
            (Self::RoundHalfEven, true) => "mathDoubleRound",
            (Self::RoundHalfEven, false) => "mathFloatRound",
            (Self::Minimum, true) => "mathDoubleMin",
            (Self::Minimum, false) => "mathFloatMin",
            (Self::Maximum, true) => "mathDoubleMax",
            (Self::Maximum, false) => "mathFloatMax",
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum PrimitiveOperandType {
    Builtin(BuiltinType),
    Bytes,
}

impl StandardPrimitiveKind {
    pub(crate) fn signature(self) -> (&'static [PrimitiveOperandType], PrimitiveOperandType) {
        use BuiltinType::{Double, Float, Int, String, UByte};
        use PrimitiveOperandType::{Builtin as B, Bytes};
        match self {
            Self::Math {
                operation,
                double: true,
            } if operation.is_binary() => (&[B(Double), B(Double)], B(Double)),
            Self::Math { double: true, .. } => (&[B(Double)], B(Double)),
            Self::Math { operation, .. } if operation.is_binary() => {
                (&[B(Float), B(Float)], B(Float))
            }
            Self::Math { .. } => (&[B(Float)], B(Float)),
            Self::ByteLength | Self::StdoutWrite | Self::StderrWrite => (&[B(String)], B(Int)),
            Self::ByteAt => (&[B(String), B(Int)], B(UByte)),
            Self::Utf8ErrorOffset => (&[Bytes], B(Int)),
            Self::CopyBytes => (&[Bytes], B(String)),
            Self::CopySlice => (&[B(String), B(Int), B(Int)], B(String)),
        }
    }

    pub(crate) fn is_authorized_source(
        self,
        environment: &TypeEnvironment,
        source: SourceId,
    ) -> bool {
        match self {
            Self::StdoutWrite => environment.primitive_sources.stdout == Some(source),
            Self::StderrWrite => environment.primitive_sources.stderr == Some(source),
            Self::Math { .. } => environment.primitive_sources.math == Some(source),
            _ => environment.is_authorized_text_source(source),
        }
    }
}

impl TypeEnvironment {
    pub(crate) fn text_primitive_kind(
        &self,
        external: ExternalSymbolId,
    ) -> Option<StandardPrimitiveKind> {
        match self.binding(external) {
            Some(ExternalTypeBinding::IntrinsicCallable(IntrinsicCallable::Primitive(kind))) => {
                Some(*kind)
            }
            _ => None,
        }
    }
}
