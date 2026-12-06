//! Supported LLVM backend integer bit-width classification kernel (8/16/32/64-bit).

/// Canonical LLVM integer width supported by the backend adapter and layout calculator.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LlvmIntWidth {
    /// 8-bit integer (`i8`).
    I8,
    /// 16-bit integer (`i16`).
    I16,
    /// 32-bit integer (`i32`).
    I32,
    /// 64-bit integer (`i64`).
    I64,
}

/// Classifies an SSA integer bit-width into a supported LLVM integer width.
#[must_use]
pub const fn classify_llvm_int_width(bits: u16) -> Option<LlvmIntWidth> {
    match bits {
        8 => Some(LlvmIntWidth::I8),
        16 => Some(LlvmIntWidth::I16),
        32 => Some(LlvmIntWidth::I32),
        64 => Some(LlvmIntWidth::I64),
        _ => None,
    }
}

/// Returns the exact bit-width corresponding to `width`.
#[must_use]
pub const fn llvm_int_width_bits(width: LlvmIntWidth) -> u16 {
    match width {
        LlvmIntWidth::I8 => 8,
        LlvmIntWidth::I16 => 16,
        LlvmIntWidth::I32 => 32,
        LlvmIntWidth::I64 => 64,
    }
}
