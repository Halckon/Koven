//! Stack slots live in the function entry block.
//!
//! An `alloca` outside the entry block is a dynamic allocation: every time
//! control reaches it the stack pointer moves, and nothing moves it back until
//! the function returns. Inside a loop that grows the stack once per
//! iteration, so a long loop overflows it. Every slot the backend needs is
//! therefore placed at the top of the entry block, and the finished module is
//! checked for any `alloca` left elsewhere.

use inkwell::{
    builder::Builder,
    module::Module as LlvmModule,
    types::BasicType,
    values::{AnyValue, InstructionOpcode, PointerValue},
};

use super::LlvmAdapterError;

/// Allocate `ty` in the entry block of the function `builder` is positioned
/// in. The slot is reused by every execution of the requesting code; callers
/// store into it at their own position.
pub(crate) fn entry_alloca<'ctx>(
    builder: &Builder<'ctx>,
    ty: impl BasicType<'ctx>,
    name: &str,
) -> Result<PointerValue<'ctx>, LlvmAdapterError> {
    let entry = builder
        .get_insert_block()
        .and_then(|block| block.get_parent())
        .and_then(|function| function.get_first_basic_block())
        .ok_or_else(|| {
            LlvmAdapterError::Build("entry stack slot requires a positioned builder".to_owned())
        })?;
    let allocator = entry.get_context().create_builder();
    match entry.get_first_instruction() {
        Some(first) => allocator.position_before(&first),
        None => allocator.position_at_end(entry),
    }
    Ok(allocator.build_alloca(ty, name)?)
}

/// Reject a module that still has an `alloca` outside an entry block.
pub(crate) fn require_entry_slots(module: &LlvmModule<'_>) -> Result<(), LlvmAdapterError> {
    for function in module.get_functions() {
        for block in function.get_basic_blocks().into_iter().skip(1) {
            if let Some(slot) = block
                .get_instructions()
                .find(|instruction| instruction.get_opcode() == InstructionOpcode::Alloca)
            {
                return Err(LlvmAdapterError::Verify(format!(
                    "stack slot outside the entry block of {}: {}",
                    function.get_name().to_string_lossy(),
                    slot.print_to_string().to_string().trim(),
                )));
            }
        }
    }
    Ok(())
}
