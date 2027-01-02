//! SPEC-0926：`koven.io.File` 原语到宿主 helper 的调用（见 `runtime/file.rs`）。
use super::super::*;
use crate::ssa::model::FileCall;

impl<'ctx, 'llvm, 'ssa, 'functions, 'sources>
    FunctionLowerer<'ctx, 'llvm, 'ssa, 'functions, 'sources>
{
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub(super) fn lower_instruction_file(
        &mut self,
        call: FileCall<LoanId, ValueId>,
        results: &[ValueId],
    ) -> Result<(), LlvmAdapterError> {
        let [result] = results else {
            return Err(invalid_result_count("file primitive", 1, results.len()));
        };
        let name = value_name(*result);
        // SPEC-1593：包装描述符不调用宿主，结果即同一 i64。
        if let FileCall::Adopt { descriptor } = call {
            let value = self.int_value(descriptor)?;
            self.values.insert(*result, value.into());
            return Ok(());
        }
        let files = self.dependencies.runtime.files()?;
        let (helper, arguments): (_, Vec<BasicMetadataValueEnum<'ctx>>) = match call {
            FileCall::Load { path, limit } | FileCall::DirectoryLoad { path, limit } => {
                let view = self.string_view(EntityId::Loan(path))?;
                let helper = if matches!(call, FileCall::Load { .. }) {
                    files.load
                } else {
                    files.directory
                };
                (
                    helper,
                    vec![
                        view.bytes().into(),
                        view.length().into(),
                        self.int_value(limit)?.into(),
                    ],
                )
            }
            FileCall::ReadLine { limit } => (files.read_line, vec![self.int_value(limit)?.into()]),
            // SPEC-0969：helper 不返回；名义 Int 结果只为保持指令形态。
            FileCall::ProcessExit { status } => {
                (files.process_exit, vec![self.int_value(status)?.into()])
            }
            FileCall::TimeMonotonicNanos { unused } => (
                files.time_monotonic_nanos,
                vec![self.int_value(unused)?.into()],
            ),
            FileCall::TimeWallNanos { unused } => {
                (files.time_wall_nanos, vec![self.int_value(unused)?.into()])
            }
            FileCall::TimeSleepNanos { nanos } => {
                (files.time_sleep_nanos, vec![self.int_value(nanos)?.into()])
            }
            FileCall::LoadedSize { handle } => (files.size, vec![self.int_value(handle)?.into()]),
            FileCall::LoadedByte { handle, index } => {
                let handle = self.int_value(handle)?;
                let index = self.int_value(index)?;
                let size =
                    self.call_integer(files.size, &[handle.into()], &format!("{name}.size"))?;
                // 无符号比较同时拒绝负索引。
                let invalid = self.builder.build_int_compare(
                    IntPredicate::UGE,
                    index,
                    size,
                    &format!("{name}.invalid"),
                )?;
                self.dependencies.runtime.abort_if(
                    &self.builder,
                    self.llvm_function,
                    invalid,
                    &name,
                    crate::llvm::runtime::AbortMessage::Text("index out of bounds"),
                )?;
                (files.byte, vec![handle.into(), index.into()])
            }
            FileCall::Release { handle } => (files.release, vec![self.int_value(handle)?.into()]),
            FileCall::Sync { path } | FileCall::DirectorySync { path } => {
                let view = self.string_view(EntityId::Loan(path))?;
                let helper = if matches!(call, FileCall::Sync { .. }) {
                    files.sync
                } else {
                    files.directory_sync
                };
                (helper, vec![view.bytes().into(), view.length().into()])
            }
            FileCall::Write { path, bytes } | FileCall::WriteAt { path, bytes, .. } => {
                let view = self.string_view(EntityId::Loan(path))?;
                let (data, length) = self.byte_array_parts(bytes, &name)?;
                let length = self.builder.build_int_z_extend_or_bit_cast(
                    length,
                    self.dependencies.runtime.size_type(),
                    &format!("{name}.length"),
                )?;
                let mut args = vec![
                    view.bytes().into(),
                    view.length().into(),
                    data.into(),
                    length.into(),
                ];
                if let FileCall::WriteAt { offset, .. } = call {
                    args.push(self.int_value(offset)?.into());
                    (files.write_at, args)
                } else {
                    (files.write, args)
                }
            }
            FileCall::SinkOpen { path, append } => {
                let view = self.string_view(EntityId::Loan(path))?;
                (
                    files.sink_open,
                    vec![
                        view.bytes().into(),
                        view.length().into(),
                        self.int_value(append)?.into(),
                    ],
                )
            }
            // 描述符经凭据 loan 读出，不转移凭据；字节数组按数据指针与 i64 长度交付。
            FileCall::SinkWrite { handle, bytes } => {
                let descriptor = self.loaned_descriptor(handle, &name)?;
                let (data, length) = self.byte_array_parts(bytes, &name)?;
                let length = self.builder.build_int_z_extend_or_bit_cast(
                    length,
                    self.context.i64_type(),
                    &format!("{name}.length"),
                )?;
                (
                    files.sink_write,
                    vec![descriptor.into(), data.into(), length.into()],
                )
            }
            FileCall::Close { handle } => (files.close, vec![self.int_value(handle)?.into()]),
            // SPEC-1594：读流与 stdin 共用单次分块读取 helper；标准流编号即继承的描述符 0／1／2。
            FileCall::SourceOpen { path } => {
                let view = self.string_view(EntityId::Loan(path))?;
                (
                    files.source_open,
                    vec![view.bytes().into(), view.length().into()],
                )
            }
            FileCall::ReadLink { path } => {
                let view = self.string_view(EntityId::Loan(path))?;
                (
                    files.read_link,
                    vec![view.bytes().into(), view.length().into()],
                )
            }
            FileCall::SourceRead { handle, limit } => {
                let descriptor = self.loaned_descriptor(handle, &name)?;
                (
                    files.read_chunk,
                    vec![descriptor.into(), self.int_value(limit)?.into()],
                )
            }
            FileCall::SourceReadAt {
                handle,
                offset,
                limit,
            } => {
                let descriptor = self.loaned_descriptor(handle, &name)?;
                (
                    files.read_chunk_at,
                    vec![
                        descriptor.into(),
                        self.int_value(offset)?.into(),
                        self.int_value(limit)?.into(),
                    ],
                )
            }
            FileCall::SinkSync { handle } => {
                let descriptor = self.loaned_descriptor(handle, &name)?;
                (files.sink_sync, vec![descriptor.into()])
            }
            FileCall::StdinReadBytes { limit } => (
                files.read_chunk,
                vec![
                    self.context.i64_type().const_zero().into(),
                    self.int_value(limit)?.into(),
                ],
            ),
            FileCall::StreamInfo { stream } => {
                (files.stream_info, vec![self.int_value(stream)?.into()])
            }
            FileCall::StreamIsTerminal { stream } => (
                files.stream_is_terminal,
                vec![self.int_value(stream)?.into()],
            ),
            FileCall::StreamTerminalSize { stream } => (
                files.stream_terminal_size,
                vec![self.int_value(stream)?.into()],
            ),
            FileCall::StreamRawEnter { stream } => {
                (files.stream_raw_enter, vec![self.int_value(stream)?.into()])
            }
            FileCall::StreamRawRestore { stream, saved } => (
                files.stream_raw_restore,
                vec![
                    self.int_value(stream)?.into(),
                    self.int_value(saved)?.into(),
                ],
            ),
            FileCall::StreamWaitReadable { stream } => (
                files.stream_wait_readable,
                vec![self.int_value(stream)?.into()],
            ),
            FileCall::EnvironmentRead { name: variable } => {
                let view = self.string_view(EntityId::Loan(variable))?;
                (
                    files.environment_read,
                    vec![view.bytes().into(), view.length().into()],
                )
            }
            // SPEC-1595：路径元数据与目录创建传 String 视图；读写流元数据只读出凭据里的描述符。
            FileCall::Metadata { path, follow } => {
                let view = self.string_view(EntityId::Loan(path))?;
                (
                    files.metadata,
                    vec![
                        view.bytes().into(),
                        view.length().into(),
                        self.int_value(follow)?.into(),
                    ],
                )
            }
            FileCall::HandleMetadata { handle } => {
                let descriptor = self.loaned_descriptor(handle, &name)?;
                (files.handle_metadata, vec![descriptor.into()])
            }
            FileCall::DirectoryCreate { path, all } => {
                let view = self.string_view(EntityId::Loan(path))?;
                (
                    files.directory_create,
                    vec![
                        view.bytes().into(),
                        view.length().into(),
                        self.int_value(all)?.into(),
                    ],
                )
            }
            // SPEC-1600：调用名 helper 只在入口记录 argc／argv 时定义；占位实参不传给宿主。
            FileCall::InvocationName { .. } => (files.invocation_name()?, Vec::new()),
            FileCall::CurrentDirectory { .. } => (files.current_directory, Vec::new()),
            FileCall::Remove { path } => {
                let view = self.string_view(EntityId::Loan(path))?;
                (
                    files.remove,
                    vec![view.bytes().into(), view.length().into()],
                )
            }
            FileCall::Rename { from, to, replace } => {
                let from_view = self.string_view(EntityId::Loan(from))?;
                let to_view = self.string_view(EntityId::Loan(to))?;
                (
                    files.rename,
                    vec![
                        from_view.bytes().into(),
                        from_view.length().into(),
                        to_view.bytes().into(),
                        to_view.length().into(),
                        self.int_value(replace)?.into(),
                    ],
                )
            }
            FileCall::Create { path } => {
                let view = self.string_view(EntityId::Loan(path))?;
                (
                    files.create,
                    vec![view.bytes().into(), view.length().into()],
                )
            }
            FileCall::CreateSymbolicLink { target, link_path } => {
                let target_view = self.string_view(EntityId::Loan(target))?;
                let link_view = self.string_view(EntityId::Loan(link_path))?;
                (
                    files.create_symbolic_link,
                    vec![
                        target_view.bytes().into(),
                        target_view.length().into(),
                        link_view.bytes().into(),
                        link_view.length().into(),
                    ],
                )
            }
            // SYS-PROC：argc 与打包的 NUL 分隔 argv 字节数组。
            FileCall::ProcessStatus { argc, packed } => {
                let (data, length) = self.byte_array_parts(packed, &name)?;
                let length = self.builder.build_int_z_extend_or_bit_cast(
                    length,
                    self.dependencies.runtime.size_type(),
                    &format!("{name}.length"),
                )?;
                (
                    files.process_status,
                    vec![self.int_value(argc)?.into(), data.into(), length.into()],
                )
            }
            FileCall::ProcessOutput {
                argc,
                packed,
                limit,
            } => {
                let (data, length) = self.byte_array_parts(packed, &name)?;
                let length = self.builder.build_int_z_extend_or_bit_cast(
                    length,
                    self.dependencies.runtime.size_type(),
                    &format!("{name}.length"),
                )?;
                (
                    files.process_output,
                    vec![
                        self.int_value(argc)?.into(),
                        data.into(),
                        length.into(),
                        self.int_value(limit)?.into(),
                    ],
                )
            }
            FileCall::ProcessStatusWith { packed } => {
                let (data, length) = self.byte_array_parts(packed, &name)?;
                let length = self.builder.build_int_z_extend_or_bit_cast(
                    length,
                    self.dependencies.runtime.size_type(),
                    &format!("{name}.length"),
                )?;
                (files.process_status_with, vec![data.into(), length.into()])
            }
            FileCall::ProcessOutputWith { packed, limit } => {
                let (data, length) = self.byte_array_parts(packed, &name)?;
                let length = self.builder.build_int_z_extend_or_bit_cast(
                    length,
                    self.dependencies.runtime.size_type(),
                    &format!("{name}.length"),
                )?;
                (
                    files.process_output_with,
                    vec![data.into(), length.into(), self.int_value(limit)?.into()],
                )
            }
            // STD-MAP：只读 FileMapping 原语。
            FileCall::MappingOpen { path } => {
                let view = self.string_view(EntityId::Loan(path))?;
                (
                    files.mapping_open,
                    vec![view.bytes().into(), view.length().into()],
                )
            }
            FileCall::MappingSize { slot } => {
                (files.mapping_size, vec![self.int_value(slot)?.into()])
            }
            FileCall::MappingReadSlice {
                slot,
                offset,
                count,
            } => (
                files.mapping_read_slice,
                vec![
                    self.int_value(slot)?.into(),
                    self.int_value(offset)?.into(),
                    self.int_value(count)?.into(),
                ],
            ),
            FileCall::MappingClose { slot } => {
                (files.mapping_close, vec![self.int_value(slot)?.into()])
            }
            FileCall::Adopt { .. } => {
                return Err(LlvmAdapterError::Build("file.adopt lowered twice".into()));
            }
        };
        let value = self.call_integer(helper, &arguments, &name)?;
        if matches!(
            call,
            FileCall::Load { .. }
                | FileCall::Write { .. }
                | FileCall::WriteAt { .. }
                | FileCall::Sync { .. }
                | FileCall::DirectorySync { .. }
                | FileCall::ReadLine { .. }
                | FileCall::DirectoryLoad { .. }
                | FileCall::SinkOpen { .. }
                | FileCall::SourceOpen { .. }
                | FileCall::ReadLink { .. }
                | FileCall::SourceRead { .. }
                | FileCall::SourceReadAt { .. }
                | FileCall::StdinReadBytes { .. }
                | FileCall::StreamInfo { .. }
                | FileCall::StreamRawEnter { .. }
                | FileCall::EnvironmentRead { .. }
                | FileCall::Metadata { .. }
                | FileCall::HandleMetadata { .. }
                | FileCall::DirectoryCreate { .. }
                | FileCall::InvocationName { .. }
                | FileCall::CurrentDirectory { .. }
                | FileCall::Remove { .. }
                | FileCall::Rename { .. }
                | FileCall::Create { .. }
                | FileCall::CreateSymbolicLink { .. }
                | FileCall::ProcessStatus { .. }
                | FileCall::ProcessOutput { .. }
                | FileCall::MappingOpen { .. }
                | FileCall::MappingReadSlice { .. }
        ) {
            self.abort_on_file_allocation_failure(value, &name)?;
        }
        self.values.insert(*result, value.into());
        Ok(())
    }

    /// 宿主 helper 的分配失败遵循现行 Abort 合同（Guide 13），不成为 IoError。
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn abort_on_file_allocation_failure(
        &self,
        status: IntValue<'ctx>,
        name: &str,
    ) -> Result<(), LlvmAdapterError> {
        let marker = status
            .get_type()
            .const_int(crate::llvm::runtime::FILE_ALLOCATION_FAILED as u64, true);
        let failed = self.builder.build_int_compare(
            IntPredicate::EQ,
            status,
            marker,
            &format!("{name}.allocation_failed"),
        )?;
        self.dependencies.runtime.abort_if(
            &self.builder,
            self.llvm_function,
            failed,
            &format!("{name}.oom"),
            crate::llvm::runtime::AbortMessage::Text("allocation failed"),
        )
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    pub(super) fn lower_instruction_file(
        &mut self,
        _: FileCall<LoanId, ValueId>,
        _: &[ValueId],
    ) -> Result<(), LlvmAdapterError> {
        Err(LlvmAdapterError::Unsupported(
            "file IO requires a supported native host".into(),
        ))
    }

    pub(super) fn call_integer(
        &self,
        function: FunctionValue<'ctx>,
        arguments: &[BasicMetadataValueEnum<'ctx>],
        name: &str,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        match self
            .builder
            .build_call(function, arguments, name)?
            .try_as_basic_value()
        {
            ValueKind::Basic(BasicValueEnum::IntValue(value)) => Ok(value),
            _ => Err(LlvmAdapterError::Build(format!(
                "{name} did not return an integer"
            ))),
        }
    }
}
