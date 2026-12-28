//! Synchronous, unbuffered write-all through a borrowed standard descriptor.

use inkwell::{types::FunctionType, values::IntValue};

use super::*;

/// write-all 的目标描述符；stdout、stderr 与 SPEC-0926 的文件写入共用同一实现
/// （SPEC-0842、SPEC-0878）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::llvm) enum StandardStream {
    Stdout,
    Stderr,
    /// 描述符由 helper 的首个 `i32` 参数传入；调用者拥有并负责关闭它。
    /// 成功返回 0，失败交回 errno，由文件调用方按 Guide 13 分类。
    Descriptor,
}

impl StandardStream {
    fn helper_name(self) -> &'static str {
        match self {
            Self::Stdout => "koven.stdout.write",
            Self::Stderr => "koven.stderr.write",
            Self::Descriptor => "koven.descriptor.write",
        }
    }
}

impl<'ctx> RuntimeAbi<'ctx> {
    /// The byte pointer and length come from a verified shared String or Array<UByte> loan.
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
            StandardStream::Descriptor => None,
        }
        .ok_or_else(|| {
            LlvmAdapterError::Build(format!("{} helper not defined", stream.helper_name()))
        })?;
        integer_call(builder, helper, &[bytes.into(), length.into()], name)
    }
}

pub(super) fn integer_call<'ctx>(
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

pub(super) fn declare<'ctx>(
    llvm: &LlvmModule<'ctx>,
    name: &str,
    ty: FunctionType<'ctx>,
) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
    match llvm.get_function(name) {
        Some(function) if function.get_type() == ty => Ok(function),
        Some(_) => Err(LlvmAdapterError::Build(format!(
            "inconsistent native declaration: {name}"
        ))),
        None => Ok(llvm.add_function(name, ty, None)),
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod native;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod println;
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(super) use native::{ERRNO_ACCESSOR, define};
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(super) use println::define_println_write;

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

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub(super) fn define_println_write<'ctx>(
    _: &'ctx Context,
    _: &LlvmModule<'ctx>,
    _: IntType<'ctx>,
) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
    Err(LlvmAdapterError::Unsupported(
        "println requires a supported native host".into(),
    ))
}
