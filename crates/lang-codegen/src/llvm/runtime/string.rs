//! String byte buffer 使用的集中系统分配与 stdout ABI。

use inkwell::{
    IntPredicate,
    builder::Builder,
    values::{
        BasicMetadataValueEnum, BasicValueEnum, FunctionValue, IntValue, PointerValue, ValueKind,
    },
};

use super::RuntimeAbi;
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

    /// 只有带实际线程入口的程序需要合并写入。其余目标保留原来的 write ABI。
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(in crate::llvm) fn uses_threaded_print(&self) -> bool {
        !self.thread_entries.is_empty() && self.size_type.get_bit_width() == 64
    }

    /// 将正文与 LF 一次提交给宿主，避免短行在两次 write 之间被别的线程截断。
    /// 不复制正文，也不保证超过宿主原子写入上限的长行不交错。
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(in crate::llvm) fn emit_print_line(
        &self,
        llvm: &super::LlvmModule<'ctx>,
        builder: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        body: crate::llvm::string::StringView<'ctx>,
        newline: crate::llvm::string::StringView<'ctx>,
        name: &str,
    ) -> Result<(), LlvmAdapterError> {
        let int = self.context.i32_type();
        let ptr = self.context.ptr_type(inkwell::AddressSpace::default());
        let writev = super::stdout_write::declare(
            llvm,
            "writev",
            self.size_type
                .fn_type(&[int.into(), ptr.into(), int.into()], false),
        )?;
        // 两宿主的 iovec 均为 { void *, size_t }。入口块分配，循环内只更新内容。
        let iovec = self
            .context
            .struct_type(&[ptr.into(), self.size_type.into()], false);
        let pair = self
            .context
            .struct_type(&[iovec.into(), iovec.into()], false);
        let vectors = crate::llvm::stack_slot::entry_alloca(builder, pair, "print.vectors")?;
        for (index, part) in [(0, body), (1, newline)] {
            let slot = builder.build_struct_gep(pair, vectors, index, "print.vector")?;
            builder.build_store(
                builder.build_struct_gep(iovec, slot, 0, "print.base")?,
                part.bytes(),
            )?;
            builder.build_store(
                builder.build_struct_gep(iovec, slot, 1, "print.len")?,
                part.length(),
            )?;
        }
        let written = super::stdout_write::integer_call(
            builder,
            writev,
            &[
                int.const_int(1, false).into(),
                vectors.into(),
                int.const_int(2, false).into(),
            ],
            &format!("{name}.written"),
        )?;
        // String 不超过 Int.MAX_VALUE，64 位 size_t 可表示附加一个 LF 的长度。
        let length = builder.build_int_add(body.length(), newline.length(), "print.length")?;
        self.check_print_count(builder, function, written, length, name)
    }

    pub(in crate::llvm) fn emit_write_bytes(
        &self,
        builder: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        bytes: PointerValue<'ctx>,
        length: IntValue<'ctx>,
        name: &str,
    ) -> Result<(), LlvmAdapterError> {
        let written = super::stdout_write::integer_call(
            builder,
            self.write
                .ok_or_else(|| LlvmAdapterError::Build("write 未声明".to_owned()))?,
            &[
                self.context.i32_type().const_int(1, false).into(),
                bytes.into(),
                length.into(),
            ],
            &format!("{name}.written"),
        )?;
        self.check_print_count(builder, function, written, length, name)
    }

    fn check_print_count(
        &self,
        builder: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        written: IntValue<'ctx>,
        length: IntValue<'ctx>,
        name: &str,
    ) -> Result<(), LlvmAdapterError> {
        let incomplete = builder.build_int_compare(
            IntPredicate::NE,
            written,
            length,
            &format!("{name}.incomplete"),
        )?;
        self.abort_if(
            builder,
            function,
            incomplete,
            name,
            super::AbortMessage::Text("stdout write failed"),
        )
    }
}
