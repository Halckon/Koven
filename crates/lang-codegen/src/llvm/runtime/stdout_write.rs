//! Synchronous, unbuffered write-all through a borrowed standard descriptor.

use inkwell::values::IntValue;

use super::*;

/// 进程持有的标准输出流；stdout 与 stderr 共用同一 write-all 实现（SPEC-0842、SPEC-0878）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::llvm) enum StandardStream {
    Stdout,
    Stderr,
}

impl StandardStream {
    fn helper_name(self) -> &'static str {
        match self {
            Self::Stdout => "koven.stdout.write",
            Self::Stderr => "koven.stderr.write",
        }
    }
}

impl<'ctx> RuntimeAbi<'ctx> {
    /// The byte pointer and length come from a verified shared String operand.
    pub(in crate::llvm) fn emit_stream_write(
        &self,
        builder: &Builder<'ctx>,
        stream: StandardStream,
        bytes: PointerValue<'ctx>,
        length: IntValue<'ctx>,
        name: &str,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        let helper = match stream {
            StandardStream::Stdout => self.stdout_write,
            StandardStream::Stderr => self.stderr_write,
        }
        .ok_or_else(|| {
            LlvmAdapterError::Build(format!("{} helper not defined", stream.helper_name()))
        })?;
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
    _: StandardStream,
) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
    Err(LlvmAdapterError::Unsupported(
        "stdout write requires a supported native host".into(),
    ))
}
