//! Synchronous, unbuffered write-all through the borrowed stdout descriptor.

use inkwell::values::IntValue;

use super::*;

impl<'ctx> RuntimeAbi<'ctx> {
    /// The byte pointer and length come from a verified shared String operand.
    pub(in crate::llvm) fn emit_stdout_write(
        &self,
        builder: &Builder<'ctx>,
        _function: FunctionValue<'ctx>,
        bytes: PointerValue<'ctx>,
        length: IntValue<'ctx>,
        name: &str,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        let helper = self
            .stdout_write
            .ok_or_else(|| LlvmAdapterError::Build("stdout write helper not defined".into()))?;
        integer_call(builder, helper, &[bytes.into(), length.into()], name)
    }
}

fn integer_call<'ctx>(
    builder: &Builder<'ctx>,
    function: FunctionValue<'ctx>,
    arguments: &[BasicMetadataValueEnum<'ctx>],
    name: &str,
) -> Result<IntValue<'ctx>, LlvmAdapterError> {
    match builder
        .build_call(function, arguments, name)?
        .try_as_basic_value()
    {
        ValueKind::Basic(BasicValueEnum::IntValue(integer)) => Ok(integer),
        _ => Err(LlvmAdapterError::Build(format!(
            "{name} did not return an integer"
        ))),
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod native;
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(super) use native::define;

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub(super) fn define<'ctx>(
    _: &'ctx Context,
    _: &LlvmModule<'ctx>,
    _: IntType<'ctx>,
    _: FunctionValue<'ctx>,
) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
    Err(LlvmAdapterError::Unsupported(
        "stdout write requires a supported native host".into(),
    ))
}
