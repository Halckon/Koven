//! Canonical bindings for host-authorized String extensions, independent of carriers.
use crate::source::{SourceId, Span};

// The closed operation set of the existing F6 signature proof.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextExtensionKind {
    ByteLength,
    ToBytes,
    SliceBytes,
    CheckedPlus,
}

/// Guide-authorized text operations whose standard declarations have been checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoundTextExtensionKind {
    /// 返回 String 的 UTF-8 字节长度。
    ByteLength,
    /// 返回指定 UTF-8 字节偏移处的原始字节（零拷贝）。
    ByteAt,
    /// 复制为独立的字节 Array。
    ToBytes,
    /// 按字节边界切片并返回文本 Result。
    SliceBytes,
    /// 长度超限返回 null 的独立 String 连接。
    CheckedPlus,
    /// 按 LF 分行并返回独立 String 数组。
    Lines,
    /// 按精确分隔符分段并返回文本 Result。
    Split,
    /// SPEC-0886：前缀字节匹配。
    StartsWith,
    /// SPEC-0886：后缀字节匹配。
    EndsWith,
    /// SPEC-0886：首个匹配的字节偏移，未找到为 -1。
    IndexOfBytes,
    /// SPEC-0886：是否含有字节子串。
    Contains,
    /// SPEC-0906：去掉两端 Kotlin 空白 scalar，返回复制的新 String。
    Trim,
    /// SPEC-0906：只去掉开头的空白 scalar。
    TrimStart,
    /// SPEC-0906：只去掉结尾的空白 scalar。
    TrimEnd,
    /// SPEC-0907：按 UTF-8 scalar 解码为独立复制的 Char 数组。
    ToCharArray,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextSignatureType {
    Int,
    String,
    Bytes,
    NullableString,
    TextResult,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextExtensionReturn {
    Standard(TextSignatureType),
    StringArray,
    StringArrayResult,
    /// SPEC-0907：Char 数组结果，不进入 F6 证明的封闭签名集合。
    CharArray,
    /// SPEC-0886：布尔查询结果，不进入 F6 证明的封闭签名集合。
    Boolean,
    /// C6-03：单字节零拷贝读取结果，不进入 F6 证明的封闭签名集合。
    UByte,
}

impl BoundTextExtensionKind {
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        match name {
            "byteLength" => Some(Self::ByteLength),
            "byteAt" => Some(Self::ByteAt),
            "toBytes" => Some(Self::ToBytes),
            "sliceBytes" => Some(Self::SliceBytes),
            "checkedPlus" => Some(Self::CheckedPlus),
            "lines" => Some(Self::Lines),
            "split" => Some(Self::Split),
            "startsWith" => Some(Self::StartsWith),
            "endsWith" => Some(Self::EndsWith),
            "indexOfBytes" => Some(Self::IndexOfBytes),
            "contains" => Some(Self::Contains),
            "trim" => Some(Self::Trim),
            "trimStart" => Some(Self::TrimStart),
            "trimEnd" => Some(Self::TrimEnd),
            "toCharArray" => Some(Self::ToCharArray),
            _ => None,
        }
    }

    pub(crate) fn matches_signature(
        self,
        parameters: &[TextSignatureType],
        result: TextExtensionReturn,
    ) -> bool {
        let proved_kind = match self {
            Self::ByteLength => TextExtensionKind::ByteLength,
            Self::ByteAt => {
                return parameters == [TextSignatureType::Int]
                    && result == TextExtensionReturn::UByte;
            }
            Self::ToBytes => TextExtensionKind::ToBytes,
            Self::SliceBytes => TextExtensionKind::SliceBytes,
            Self::CheckedPlus => TextExtensionKind::CheckedPlus,
            Self::Lines => {
                return parameters.is_empty() && result == TextExtensionReturn::StringArray;
            }
            Self::Split => {
                return parameters == [TextSignatureType::String]
                    && result == TextExtensionReturn::StringArrayResult;
            }
            // SPEC-0886：与 Lines/Split 相同，在 F6 证明集合之外按精确签名闭合。
            Self::StartsWith | Self::EndsWith | Self::Contains => {
                return parameters == [TextSignatureType::String]
                    && result == TextExtensionReturn::Boolean;
            }
            Self::IndexOfBytes => {
                return parameters == [TextSignatureType::String]
                    && result == TextExtensionReturn::Standard(TextSignatureType::Int);
            }
            // SPEC-0906：同样在 F6 证明集合之外，按“无参数、返回 String”精确闭合。
            Self::Trim | Self::TrimStart | Self::TrimEnd => {
                return parameters.is_empty()
                    && result == TextExtensionReturn::Standard(TextSignatureType::String);
            }
            // SPEC-0907：按“无参数、返回 Array<Char>”精确闭合。
            Self::ToCharArray => {
                return parameters.is_empty() && result == TextExtensionReturn::CharArray;
            }
        };
        let proved_result = match result {
            TextExtensionReturn::Standard(result) => result,
            TextExtensionReturn::StringArray
            | TextExtensionReturn::StringArrayResult
            | TextExtensionReturn::CharArray
            | TextExtensionReturn::Boolean
            | TextExtensionReturn::UByte => TextSignatureType::Other,
        };
        super::extension_binding_kernel::text_extension_signature_matches(
            proved_kind,
            parameters,
            proved_result,
        )
    }
}

/// Same-analysis callable and receiver identities; source spelling alone cannot create one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextExtensionBinding<C, T> {
    source: SourceId,
    callable: C,
    receiver_type: T,
    receiver_span: Span,
    kind: BoundTextExtensionKind,
}

impl<C: Copy, T: Copy> TextExtensionBinding<C, T> {
    pub(crate) fn bind(
        authorized: bool,
        source: SourceId,
        callable: C,
        receiver_type: T,
        receiver_span: Span,
        kind: BoundTextExtensionKind,
    ) -> Option<Self> {
        super::extension_binding_kernel::can_bind_text_extension_by(authorized, || {
            receiver_span.source_id() == source
        })
        .then_some(Self {
            source,
            callable,
            receiver_type,
            receiver_span,
            kind,
        })
    }

    /// 返回宿主授权且与本轮分析绑定的标准源。
    pub const fn source(self) -> SourceId {
        self.source
    }
    /// 返回已验证声明的 canonical callable 身份。
    pub const fn callable(self) -> C {
        self.callable
    }
    /// 返回本轮类型表中的 String receiver 类型。
    pub const fn receiver_type(self) -> T {
        self.receiver_type
    }
    /// 返回 receiver 声明位置，用于追溯和诊断。
    pub const fn receiver_span(self) -> Span {
        self.receiver_span
    }
    /// 返回已通过标准签名检查的操作类别。
    pub const fn kind(self) -> BoundTextExtensionKind {
        self.kind
    }
}
