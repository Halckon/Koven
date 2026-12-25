//! String byte buffer 使用的集中系统分配与 stdout ABI。

use inkwell::{
    IntPredicate,
    builder::Builder,
    module::Module as LlvmModule,
    values::{
        BasicMetadataValueEnum, BasicValueEnum, FunctionValue, IntValue, PointerValue, ValueKind,
    },
};

use super::{
    RuntimeAbi,
    stdout_write::{define_println_write, integer_call},
};
use crate::llvm::LlvmAdapterError;

impl<'ctx> RuntimeAbi<'ctx> {
    pub(in crate::llvm) fn allocate_string_bytes(
        &self,
        builder: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        length: IntValue<'ctx>,
        name: &str,
    ) -> Result<PointerValue<'ctx>, LlvmAdapterError> {
        let malloc = self
            .malloc
            .ok_or_else(|| LlvmAdapterError::Build("malloc 未声明".to_owned()))?;
        let allocation = match builder
            .build_call(
                malloc,
                &[BasicMetadataValueEnum::from(length)],
                &format!("{name}.buffer"),
            )?
            .try_as_basic_value()
        {
            ValueKind::Basic(BasicValueEnum::PointerValue(pointer)) => pointer,
            _ => {
                return Err(LlvmAdapterError::Build(
                    "malloc 未返回 LLVM pointer".to_owned(),
                ));
            }
        };
        let failed = builder.build_is_null(allocation, &format!("{name}.oom"))?;
        self.abort_if(
            builder,
            function,
            failed,
            name,
            super::AbortMessage::Text("allocation failed"),
        )?;
        Ok(allocation)
    }

    /// `println`：正文与 LF 由一次 `writev` 提交，其他线程的输出不会插在两者之间（SPEC-1337）。
    pub(in crate::llvm) fn emit_println(
        &self,
        llvm: &LlvmModule<'ctx>,
        builder: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        bytes: PointerValue<'ctx>,
        length: IntValue<'ctx>,
        name: &str,
    ) -> Result<(), LlvmAdapterError> {
        let helper = define_println_write(self.context, llvm, self.size_type)?;
        let status = integer_call(
            builder,
            helper,
            &[bytes.into(), length.into()],
            &format!("{name}.status"),
        )?;
        let failed = builder.build_int_compare(
            IntPredicate::NE,
            status,
            status.get_type().const_zero(),
            &format!("{name}.failed"),
        )?;
        self.abort_if(
            builder,
            function,
            failed,
            name,
            super::AbortMessage::Text("stdout write failed"),
        )
    }
}
