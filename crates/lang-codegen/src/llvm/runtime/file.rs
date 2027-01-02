//! SPEC-0926：`koven.io.File` 的宿主 helper（Guide 13 便利文件读写）。
//!
//! 读取：`load` 打开路径并读满（至多 `maxBytes + 1` 字节以判定超限），关闭后返回指向
//! `{ i64 size, ptr data }` 的句柄；`size`/`byte` 只读句柄，`release` 释放两块内存。
//! 写入：`write` 以 O_TRUNC 打开后复用描述符 write-all helper，再关闭。
//! 失败返回负分类码，与 `koven/io/file.ko` 一致：-1 NotFound、-2 PermissionDenied、
//! -3 宿主 LimitExceeded、-4 内容超过 maxBytes、-5 Other。EINTR 自动重试；close 不重试。
//! 分配失败返回 -6，由 adapter 按现行 Abort 合同终止，不交给 Koven 侧。

use inkwell::{
    basic_block::BasicBlock,
    types::{FunctionType, PointerType},
    values::IntValue,
};

use super::stdout_write::{ERRNO_ACCESSOR, declare};
use super::*;

mod directory;
mod mapping;
mod metadata;
mod mutate;
mod persistence;
mod process_exit;
mod process_info;
#[cfg(test)]
mod process_info_tests;
mod process_output;
mod process_pipes;
mod process_spawn;
mod process_spawn_output;
mod raw_mode;
mod read_line;
mod ready;
#[cfg(test)]
mod ready_tests;
mod sink;
mod source;
mod spin_lock;
#[cfg(test)]
mod sync_tests;
mod time;
#[cfg(test)]
mod write_tests;

pub(crate) use process_exit::EXIT_MARKER_VARIABLE;
pub(in crate::llvm) use process_info::{PROCESS_ARGC, PROCESS_ARGV};
pub(in crate::llvm) use raw_mode::RAW_EMERGENCY_RESTORE;

const NOT_FOUND: i32 = -1;
const PERMISSION_DENIED: i32 = -2;
const HOST_LIMIT: i32 = -3;
const OVER_LIMIT: i32 = -4;
const OTHER: i32 = -5;
/// SPEC-1597：Koven 侧对外仍按下列粗分类映射（NotFound／Other），只另补稳定原因。
/// ENOTDIR：父路径的某一段不是目录；对外分类仍是 NotFound。
const NOT_DIRECTORY: i32 = -14;
/// ELOOP：符号链接层数过多（含循环）。
const LINK_LOOP: i32 = -15;
/// ENAMETOOLONG：路径或其中一段名称过长。
const NAME_TOO_LONG: i32 = -16;
/// EAGAIN／EWOULDBLOCK：非阻塞描述符暂时不能读写。
pub(in crate::llvm) const WOULD_BLOCK: i32 = -17;
/// EBADF：句柄本身不可用于该操作（已关闭、或方向不符，如读只写端）。
const BAD_HANDLE: i32 = -18;
/// ESPIPE：句柄不支持定位读（如管道、FIFO、套接字）。
const NOT_SEEKABLE: i32 = -19;
/// STD-B1：EEXIST：目标路径已存在（使用 -20 避免与 STD-B2 的 -19 NotSeekable 冲突）。
const ALREADY_EXISTS: i32 = -20;
/// STD-ERR：补充稳定宿主原因码（使用 -21..-26 避免与 STD-B2 的 -19、STD-B1 的 -20 冲突）。
const IS_DIRECTORY: i32 = -21;
const NO_SPACE: i32 = -22;
const READ_ONLY_FS: i32 = -23;
const CROSS_DEVICE: i32 = -24;
const DIRECTORY_NOT_EMPTY: i32 = -25;
const BROKEN_PIPE: i32 = -26;
/// 分配失败；调用点据此 Abort（见 `adapter/instruction/file.rs`）。
pub(in crate::llvm) const ALLOCATION_FAILED: i32 = -6;
/// 读取缓冲的初始容量；随后按需倍增，不按上限一次性分配。
const INITIAL_CAPACITY: u64 = 64 * 1024;

/// 已定义的文件 helper；adapter 只经由这些函数访问宿主。
pub(in crate::llvm) struct FileRuntime<'ctx> {
    pub(in crate::llvm) load: FunctionValue<'ctx>,
    pub(in crate::llvm) size: FunctionValue<'ctx>,
    pub(in crate::llvm) byte: FunctionValue<'ctx>,
    pub(in crate::llvm) release: FunctionValue<'ctx>,
    pub(in crate::llvm) write: FunctionValue<'ctx>,
    pub(in crate::llvm) write_at: FunctionValue<'ctx>,
    pub(in crate::llvm) sync: FunctionValue<'ctx>,
    pub(in crate::llvm) directory_sync: FunctionValue<'ctx>,
    /// SPEC-0942：`stdin.readLine` 读一行到同布局句柄。
    pub(in crate::llvm) read_line: FunctionValue<'ctx>,
    /// SPEC-0965：`Directory.list` 枚举目录到同布局句柄（打包记录 + 偏移表）。
    pub(in crate::llvm) directory: FunctionValue<'ctx>,
    /// SPEC-0969：`exitProcess` 以 `_exit` 结束整个进程。
    pub(in crate::llvm) process_exit: FunctionValue<'ctx>,
    /// L6b：`koven.time` 单调时钟纳秒数。
    pub(in crate::llvm) time_monotonic_nanos: FunctionValue<'ctx>,
    /// L6b：`koven.time` 墙钟纳秒数。
    pub(in crate::llvm) time_wall_nanos: FunctionValue<'ctx>,
    /// L6b：`koven.time` EINTR 安全的单调 sleep。
    pub(in crate::llvm) time_sleep_nanos: FunctionValue<'ctx>,
    /// SPEC-1593：`FileSink` 的打开、写尽与关闭（见 [`sink`]）。
    pub(in crate::llvm) sink_open: FunctionValue<'ctx>,
    pub(in crate::llvm) sink_write: FunctionValue<'ctx>,
    pub(in crate::llvm) close: FunctionValue<'ctx>,
    /// SPEC-1594：`FileSource` 打开、单次分块读取（读流与 `stdin.readBytes` 共用）、标准流信息与
    /// 环境变量（见 [`source`]）。
    pub(in crate::llvm) source_open: FunctionValue<'ctx>,
    pub(in crate::llvm) read_link: FunctionValue<'ctx>,
    pub(in crate::llvm) read_chunk: FunctionValue<'ctx>,
    pub(in crate::llvm) read_chunk_at: FunctionValue<'ctx>,
    pub(in crate::llvm) sink_sync: FunctionValue<'ctx>,
    pub(in crate::llvm) stream_info: FunctionValue<'ctx>,
    pub(in crate::llvm) stream_is_terminal: FunctionValue<'ctx>,
    pub(in crate::llvm) stream_terminal_size: FunctionValue<'ctx>,
    pub(in crate::llvm) stream_raw_enter: FunctionValue<'ctx>,
    pub(in crate::llvm) stream_raw_restore: FunctionValue<'ctx>,
    /// SPEC-1597：标准流的可读就绪等待（见 [`ready`]）。
    pub(in crate::llvm) stream_wait_readable: FunctionValue<'ctx>,
    pub(in crate::llvm) environment_read: FunctionValue<'ctx>,
    /// SPEC-1595：路径与已打开描述符的元数据，以及单级／逐级目录创建（见 [`metadata`]）。
    pub(in crate::llvm) metadata: FunctionValue<'ctx>,
    pub(in crate::llvm) handle_metadata: FunctionValue<'ctx>,
    pub(in crate::llvm) directory_create: FunctionValue<'ctx>,
    /// SPEC-1600：当前工作目录；调用名只在程序查询它时定义（见 [`process_info`]）。
    pub(in crate::llvm) current_directory: FunctionValue<'ctx>,
    /// STD-B1：文件移除、原子重命名与独占创建（见 [`mutate`]）。
    pub(in crate::llvm) remove: FunctionValue<'ctx>,
    pub(in crate::llvm) rename: FunctionValue<'ctx>,
    pub(in crate::llvm) create: FunctionValue<'ctx>,
    pub(in crate::llvm) create_symbolic_link: FunctionValue<'ctx>,
    /// SYS-PROC：以 posix_spawnp + waitpid 执行子进程（见 [`process_info`]、[`process_output`]、[`process_spawn`]）。
    pub(in crate::llvm) process_status: FunctionValue<'ctx>,
    pub(in crate::llvm) process_output: FunctionValue<'ctx>,
    pub(in crate::llvm) process_status_with: FunctionValue<'ctx>,
    pub(in crate::llvm) process_output_with: FunctionValue<'ctx>,
    /// STD-MAP：只读 FileMapping 原语（见 [`mapping`]）。
    pub(in crate::llvm) mapping_open: FunctionValue<'ctx>,
    pub(in crate::llvm) mapping_size: FunctionValue<'ctx>,
    pub(in crate::llvm) mapping_read_slice: FunctionValue<'ctx>,
    pub(in crate::llvm) mapping_close: FunctionValue<'ctx>,
    invocation_name: Option<FunctionValue<'ctx>>,
}

/// 构造 helper 时共享的类型与 libc 声明。
struct Natives<'ctx> {
    context: &'ctx Context,
    int: IntType<'ctx>,
    long: IntType<'ctx>,
    size: IntType<'ctx>,
    pointer: PointerType<'ctx>,
    malloc: FunctionValue<'ctx>,
    realloc: FunctionValue<'ctx>,
    free: FunctionValue<'ctx>,
    memcpy: FunctionValue<'ctx>,
    open: FunctionValue<'ctx>,
    read: FunctionValue<'ctx>,
    close: FunctionValue<'ctx>,
    errno: FunctionValue<'ctx>,
}

impl<'ctx> FileRuntime<'ctx> {
    pub(in crate::llvm) fn define(
        context: &'ctx Context,
        llvm: &LlvmModule<'ctx>,
        size: IntType<'ctx>,
        descriptor_write: FunctionValue<'ctx>,
        process_arguments: bool,
    ) -> Result<Self, LlvmAdapterError> {
        if size.get_bit_width() != 64 {
            return Err(LlvmAdapterError::Unsupported(
                "file IO requires a supported 64-bit native target".into(),
            ));
        }
        let int = context.i32_type();
        let pointer = context.ptr_type(AddressSpace::default());
        let void = context.void_type();
        let natives = Natives {
            context,
            int,
            long: context.i64_type(),
            size,
            pointer,
            malloc: declare(llvm, "malloc", pointer.fn_type(&[size.into()], false))?,
            realloc: declare(
                llvm,
                "realloc",
                pointer.fn_type(&[pointer.into(), size.into()], false),
            )?,
            free: declare(llvm, "free", void.fn_type(&[pointer.into()], false))?,
            memcpy: declare(
                llvm,
                "memcpy",
                pointer.fn_type(&[pointer.into(), pointer.into(), size.into()], false),
            )?,
            // open 是变参函数；mode 以 int 传入（Darwin 的 mode_t 经默认提升同为 int）。
            open: declare(
                llvm,
                "open",
                int.fn_type(&[pointer.into(), int.into()], true),
            )?,
            read: declare(
                llvm,
                "read",
                size.fn_type(&[int.into(), pointer.into(), size.into()], false),
            )?,
            close: declare(llvm, "close", int.fn_type(&[int.into()], false))?,
            errno: declare(llvm, ERRNO_ACCESSOR, pointer.fn_type(&[], false))?,
        };
        let stream_is_terminal = natives.define_stream_is_terminal(llvm)?;
        let stream_terminal_size = natives.define_stream_terminal_size(llvm)?;
        let buf_append = natives.define_buf_append(llvm)?;
        let lift_pipe_fds = natives.define_lift_pipe_fds(llvm)?;
        let process_output = natives.define_process_output(llvm, buf_append, lift_pipe_fds)?;
        let unpack_cstrs = natives.define_unpack_cstrs(llvm)?;
        // 先于 process_exit 定义：`exitProcess` 在 `_exit` 前调用它恢复原始模式。
        natives.define_stream_raw_emergency_restore(llvm)?;
        Ok(Self {
            load: natives.define_load(llvm)?,
            size: natives.define_size(llvm)?,
            byte: natives.define_byte(llvm)?,
            release: natives.define_release(llvm)?,
            write: natives.define_write(llvm, descriptor_write)?,
            write_at: natives
                .define_existing(llvm, persistence::Action::WriteAt(descriptor_write))?,
            sync: natives.define_existing(llvm, persistence::Action::FileSync)?,
            directory_sync: natives.define_existing(llvm, persistence::Action::DirectorySync)?,
            read_line: natives.define_read_line(llvm)?,
            directory: natives.define_directory(llvm)?,
            process_exit: natives.define_process_exit(llvm)?,
            time_monotonic_nanos: natives.define_time_monotonic_nanos(llvm)?,
            time_wall_nanos: natives.define_time_wall_nanos(llvm)?,
            time_sleep_nanos: natives.define_time_sleep_nanos(llvm)?,
            sink_open: natives.define_sink_open(llvm)?,
            sink_write: natives.define_sink_write(llvm, descriptor_write)?,
            close: natives.define_close(llvm)?,
            source_open: natives.define_source_open(llvm)?,
            read_link: natives.define_read_link(llvm)?,
            read_chunk: natives.define_read_chunk(llvm)?,
            read_chunk_at: natives.define_read_chunk_at(llvm)?,
            sink_sync: natives.define_sink_sync(llvm)?,
            stream_info: natives.define_stream_info(llvm, stream_is_terminal)?,
            stream_is_terminal,
            stream_terminal_size,
            stream_raw_enter: natives.define_stream_raw_enter(llvm)?,
            stream_raw_restore: natives.define_stream_raw_restore(llvm)?,
            stream_wait_readable: natives.define_stream_wait_readable(llvm)?,
            environment_read: natives.define_environment_read(llvm)?,
            metadata: natives.define_metadata(llvm)?,
            handle_metadata: natives.define_handle_metadata(llvm)?,
            directory_create: natives.define_directory_create(llvm)?,
            current_directory: natives.define_current_directory(llvm)?,
            remove: natives.define_remove(llvm)?,
            rename: natives.define_rename(llvm)?,
            create: natives.define_create(llvm)?,
            create_symbolic_link: natives.define_create_symbolic_link(llvm)?,
            process_status: natives.define_process_status(llvm)?,
            process_output,
            process_status_with: natives.define_process_status_with(llvm, unpack_cstrs)?,
            process_output_with: natives.define_process_output_with(
                llvm,
                unpack_cstrs,
                buf_append,
                lift_pipe_fds,
            )?,
            mapping_open: natives.define_mapping_open(llvm)?,
            mapping_size: natives.define_mapping_size(llvm)?,
            mapping_read_slice: natives.define_mapping_read_slice(llvm)?,
            mapping_close: natives.define_mapping_close(llvm)?,
            invocation_name: process_arguments
                .then(|| natives.define_invocation_name(llvm))
                .transpose()?,
        })
    }
}

impl<'ctx> FileRuntime<'ctx> {
    /// SPEC-1600：调用名 helper；缺失表示 requirements 与 SSA 不一致。
    pub(in crate::llvm) fn invocation_name(&self) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        self.invocation_name
            .ok_or_else(|| LlvmAdapterError::Build("invocation name helper not defined".into()))
    }
}

impl<'ctx> Natives<'ctx> {
    fn function(
        &self,
        llvm: &LlvmModule<'ctx>,
        name: &str,
        ty: FunctionType<'ctx>,
    ) -> FunctionValue<'ctx> {
        llvm.add_function(name, ty, Some(Linkage::Internal))
    }

    fn constant(&self, value: i32) -> IntValue<'ctx> {
        self.int.const_int(value as u64, true)
    }

    fn call(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        arguments: &[BasicMetadataValueEnum<'ctx>],
        name: &str,
    ) -> Result<BasicValueEnum<'ctx>, LlvmAdapterError> {
        match b
            .build_call(function, arguments, name)?
            .try_as_basic_value()
        {
            ValueKind::Basic(value) => Ok(value),
            _ => Err(LlvmAdapterError::Build(format!("{name} returned no value"))),
        }
    }

    fn errno_value(&self, b: &Builder<'ctx>) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        let address = self.call(b, self.errno, &[], "errno_address")?;
        Ok(
            b.build_load(self.int, address.into_pointer_value(), "errno")?
                .into_int_value(),
        )
    }

    /// 宿主 errno 到负分类码；未列出的原因（EISDIR、ENOSPC、EIO 等）均为 Other。
    /// SPEC-1597：ENOTDIR、ELOOP、ENAMETOOLONG、EAGAIN／EWOULDBLOCK、EBADF 各有独立的码，
    /// Koven 侧据此补充原因，粗分类与 SPEC-0926 的表一致（ENOTDIR 仍是 NotFound，其余仍是 Other）。
    fn classify(
        &self,
        b: &Builder<'ctx>,
        errno: IntValue<'ctx>,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        let is = |code: i32, name: &str| {
            b.build_int_compare(IntPredicate::EQ, errno, self.constant(code), name)
        };
        let denied = b.build_or(
            is(libc::EACCES, "eacces")?,
            is(libc::EPERM, "eperm")?,
            "denied",
        )?;
        let limited = b.build_or(
            is(libc::EFBIG, "efbig")?,
            is(libc::EDQUOT, "edquot")?,
            "limited",
        )?;
        let blocked = b.build_or(
            is(libc::EAGAIN, "eagain")?,
            is(libc::EWOULDBLOCK, "ewouldblock")?,
            "blocked",
        )?;
        // 后面的选择覆盖前面的；各条件互斥（EAGAIN 与 EWOULDBLOCK 同值时只算一个）。
        let cases = [
            (limited, HOST_LIMIT, "limited_status"),
            (denied, PERMISSION_DENIED, "denied_status"),
            (blocked, WOULD_BLOCK, "blocked_status"),
            (is(libc::EBADF, "ebadf")?, BAD_HANDLE, "bad_handle_status"),
            (
                is(libc::ESPIPE, "espipe")?,
                NOT_SEEKABLE,
                "not_seekable_status",
            ),
            (
                is(libc::EEXIST, "eexist")?,
                ALREADY_EXISTS,
                "already_exists_status",
            ),
            (is(libc::EISDIR, "eisdir")?, IS_DIRECTORY, "is_dir_status"),
            (is(libc::ENOSPC, "enospc")?, NO_SPACE, "no_space_status"),
            (is(libc::EROFS, "erofs")?, READ_ONLY_FS, "rofs_status"),
            (is(libc::EXDEV, "exdev")?, CROSS_DEVICE, "exdev_status"),
            (
                is(libc::ENOTEMPTY, "enotempty")?,
                DIRECTORY_NOT_EMPTY,
                "not_empty_status",
            ),
            (is(libc::EPIPE, "epipe")?, BROKEN_PIPE, "broken_pipe_status"),
            (is(libc::ELOOP, "eloop")?, LINK_LOOP, "loop_status"),
            (
                is(libc::ENAMETOOLONG, "enametoolong")?,
                NAME_TOO_LONG,
                "name_status",
            ),
            (
                is(libc::ENOTDIR, "enotdir")?,
                NOT_DIRECTORY,
                "not_directory_status",
            ),
            (is(libc::ENOENT, "enoent")?, NOT_FOUND, "status"),
        ];
        let mut status = self.constant(OTHER);
        for (condition, code, name) in cases {
            status = b
                .build_select(condition, self.constant(code), status, name)?
                .into_int_value();
        }
        Ok(status)
    }

    /// 复制为以 NUL 结尾的路径；Koven 侧已拒绝内嵌 NUL。分配失败时转到 `failed`。
    fn c_path(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        path: PointerValue<'ctx>,
        length: IntValue<'ctx>,
        failed: BasicBlock<'ctx>,
    ) -> Result<PointerValue<'ctx>, LlvmAdapterError> {
        let with_nul = b.build_int_add(length, self.size.const_int(1, false), "path_size")?;
        let copy = self
            .call(b, self.malloc, &[with_nul.into()], "c_path")?
            .into_pointer_value();
        let copied = self.context.append_basic_block(function, "path_copied");
        let null = b.build_is_null(copy, "path_alloc_failed")?;
        b.build_conditional_branch(null, failed, copied)?;
        b.position_at_end(copied);
        self.call(
            b,
            self.memcpy,
            &[copy.into(), path.into(), length.into()],
            "copy_path",
        )?;
        // SAFETY: copy has length + 1 bytes; the terminator is written at index length.
        let terminator =
            unsafe { b.build_in_bounds_gep(self.context.i8_type(), copy, &[length], "path_end")? };
        b.build_store(terminator, self.context.i8_type().const_zero())?;
        Ok(copy)
    }

    /// 打开路径，EINTR 重试；返回描述符所在块与描述符值。失败块返回分类码。
    fn open_path(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        path: PointerValue<'ctx>,
        flags: i32,
        failure: &dyn Fn(&Builder<'ctx>, IntValue<'ctx>) -> Result<(), LlvmAdapterError>,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        let block = |name| self.context.append_basic_block(function, name);
        let attempt = block("open_attempt");
        let errno_block = block("open_errno");
        let failed = block("open_failed");
        let opened = block("opened");
        b.build_unconditional_branch(attempt)?;
        b.position_at_end(attempt);
        let descriptor = self
            .call(
                b,
                self.open,
                &[
                    path.into(),
                    self.constant(flags | libc::O_CLOEXEC).into(),
                    self.constant(0o666).into(),
                ],
                "descriptor",
            )?
            .into_int_value();
        let negative = b.build_int_compare(
            IntPredicate::SLT,
            descriptor,
            self.constant(0),
            "open_error",
        )?;
        b.build_conditional_branch(negative, errno_block, opened)?;
        b.position_at_end(errno_block);
        let errno = self.errno_value(b)?;
        let interrupted = b.build_int_compare(
            IntPredicate::EQ,
            errno,
            self.constant(libc::EINTR),
            "open_eintr",
        )?;
        b.build_conditional_branch(interrupted, attempt, failed)?;
        b.position_at_end(failed);
        let status = self.classify(b, errno)?;
        self.call_void(b, self.free, &[path.into()])?;
        failure(b, status)?;
        b.position_at_end(opened);
        self.call_void(b, self.free, &[path.into()])?;
        Ok(descriptor)
    }

    fn call_void(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        arguments: &[BasicMetadataValueEnum<'ctx>],
    ) -> Result<(), LlvmAdapterError> {
        b.build_call(function, arguments, "")?;
        Ok(())
    }

    /// `i64 koven.file.load(ptr path, i64 path_length, i32 limit)`。
    fn define_load(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long, size, pointer) = (self.int, self.long, self.size, self.pointer);
        let function = self.function(
            llvm,
            "koven.file.load",
            long.fn_type(&[pointer.into(), size.into(), int.into()], false),
        );
        let path = function
            .get_nth_param(0)
            .expect("path")
            .into_pointer_value();
        let path_length = function.get_nth_param(1).expect("length").into_int_value();
        let limit = function.get_nth_param(2).expect("limit").into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let out_of_memory = block("out_of_memory");
        b.position_at_end(entry);
        let ret = |b: &Builder<'ctx>, status: IntValue<'ctx>| -> Result<(), LlvmAdapterError> {
            let wide = b.build_int_s_extend(status, long, "status")?;
            b.build_return(Some(&wide))?;
            Ok(())
        };
        let c_path = self.c_path(b, function, path, path_length, out_of_memory)?;
        let descriptor = self.open_path(b, function, c_path, libc::O_RDONLY, &ret)?;
        // 读到 limit + 1 字节即可判定超限；初始容量不超过该值。
        let wanted = b.build_int_add(
            b.build_int_z_extend(limit, size, "limit")?,
            size.const_int(1, false),
            "wanted",
        )?;
        let initial = b
            .build_select(
                b.build_int_compare(
                    IntPredicate::ULT,
                    wanted,
                    size.const_int(INITIAL_CAPACITY, false),
                    "small",
                )?,
                wanted,
                size.const_int(INITIAL_CAPACITY, false),
                "initial_capacity",
            )?
            .into_int_value();
        let buffer = self
            .call(b, self.malloc, &[initial.into()], "buffer")?
            .into_pointer_value();
        let start = block("read_start");
        let no_buffer = block("no_buffer");
        b.build_conditional_branch(b.build_is_null(buffer, "buffer_failed")?, no_buffer, start)?;
        b.position_at_end(no_buffer);
        self.call(b, self.close, &[descriptor.into()], "close_no_buffer")?;
        ret(b, self.constant(ALLOCATION_FAILED))?;

        let head = block("read_loop");
        let full = block("buffer_full");
        let grow = block("grow");
        let attempt = block("read_attempt");
        let advance = block("read_progress");
        let no_progress = block("read_no_progress");
        let read_errno = block("read_errno");
        let read_failed = block("read_failed");
        let over_limit = block("over_limit");
        let eof = block("eof");
        let close_failed = block("close_failed");
        let finish = block("finish");
        let no_handle = block("no_handle");
        let grow_failed = block("grow_failed");

        b.position_at_end(start);
        b.build_unconditional_branch(head)?;
        b.position_at_end(head);
        let filled = b.build_phi(size, "filled")?;
        let capacity = b.build_phi(size, "capacity")?;
        let data = b.build_phi(pointer, "data")?;
        filled.add_incoming(&[(&size.const_zero(), start)]);
        capacity.add_incoming(&[(&initial, start)]);
        data.add_incoming(&[(&buffer, start)]);
        let filled_value = filled.as_basic_value().into_int_value();
        let capacity_value = capacity.as_basic_value().into_int_value();
        let data_value = data.as_basic_value().into_pointer_value();
        let is_full =
            b.build_int_compare(IntPredicate::EQ, filled_value, capacity_value, "is_full")?;
        b.build_conditional_branch(is_full, full, attempt)?;

        b.position_at_end(full);
        let reached = b.build_int_compare(IntPredicate::EQ, capacity_value, wanted, "reached")?;
        b.build_conditional_branch(reached, over_limit, grow)?;

        b.position_at_end(grow);
        let doubled = b.build_int_mul(capacity_value, size.const_int(2, false), "doubled")?;
        let fits = b.build_int_compare(IntPredicate::ULT, doubled, wanted, "fits")?;
        let next_capacity = b
            .build_select(fits, doubled, wanted, "next_capacity")?
            .into_int_value();
        let grown = self
            .call(
                b,
                self.realloc,
                &[data_value.into(), next_capacity.into()],
                "grown",
            )?
            .into_pointer_value();
        let grown_ok = block("grown");
        b.build_conditional_branch(b.build_is_null(grown, "grow_null")?, grow_failed, grown_ok)?;
        b.position_at_end(grown_ok);
        filled.add_incoming(&[(&filled_value, grown_ok)]);
        capacity.add_incoming(&[(&next_capacity, grown_ok)]);
        data.add_incoming(&[(&grown, grown_ok)]);
        b.build_unconditional_branch(head)?;

        b.position_at_end(attempt);
        let remaining = b.build_int_sub(capacity_value, filled_value, "remaining")?;
        let max_request = size.const_int(i32::MAX as u64, false);
        let request = b
            .build_select(
                b.build_int_compare(IntPredicate::UGT, remaining, max_request, "chunk")?,
                max_request,
                remaining,
                "request",
            )?
            .into_int_value();
        // SAFETY: filled < capacity, so the cursor stays inside the allocation.
        let cursor = unsafe {
            b.build_in_bounds_gep(
                self.context.i8_type(),
                data_value,
                &[filled_value],
                "cursor",
            )?
        };
        let count = self
            .call(
                b,
                self.read,
                &[descriptor.into(), cursor.into(), request.into()],
                "count",
            )?
            .into_int_value();
        let positive =
            b.build_int_compare(IntPredicate::SGT, count, size.const_zero(), "read_some")?;
        b.build_conditional_branch(positive, advance, no_progress)?;

        b.position_at_end(advance);
        let next_filled = b.build_int_add(filled_value, count, "next_filled")?;
        filled.add_incoming(&[(&next_filled, advance)]);
        capacity.add_incoming(&[(&capacity_value, advance)]);
        data.add_incoming(&[(&data_value, advance)]);
        b.build_unconditional_branch(head)?;

        b.position_at_end(no_progress);
        let failed =
            b.build_int_compare(IntPredicate::SLT, count, size.const_zero(), "read_error")?;
        b.build_conditional_branch(failed, read_errno, eof)?;

        b.position_at_end(read_errno);
        let errno = self.errno_value(b)?;
        let interrupted = b.build_int_compare(
            IntPredicate::EQ,
            errno,
            self.constant(libc::EINTR),
            "read_eintr",
        )?;
        filled.add_incoming(&[(&filled_value, read_errno)]);
        capacity.add_incoming(&[(&capacity_value, read_errno)]);
        data.add_incoming(&[(&data_value, read_errno)]);
        b.build_conditional_branch(interrupted, head, read_failed)?;

        // 操作错误优先：先分类，再释放并关闭（关闭失败不覆盖操作错误）。
        b.position_at_end(read_failed);
        let status = self.classify(b, errno)?;
        self.call_void(b, self.free, &[data_value.into()])?;
        self.call(b, self.close, &[descriptor.into()], "close_after_error")?;
        ret(b, status)?;

        b.position_at_end(over_limit);
        self.call_void(b, self.free, &[data_value.into()])?;
        self.call(b, self.close, &[descriptor.into()], "close_over_limit")?;
        ret(b, self.constant(OVER_LIMIT))?;

        b.position_at_end(grow_failed);
        self.call_void(b, self.free, &[data_value.into()])?;
        self.call(b, self.close, &[descriptor.into()], "close_grow_failed")?;
        ret(b, self.constant(ALLOCATION_FAILED))?;

        b.position_at_end(eof);
        let closed = self
            .call(b, self.close, &[descriptor.into()], "closed")?
            .into_int_value();
        let close_ok =
            b.build_int_compare(IntPredicate::EQ, closed, self.constant(0), "close_ok")?;
        b.build_conditional_branch(close_ok, finish, close_failed)?;

        b.position_at_end(close_failed);
        let status = self.classify(b, self.errno_value(b)?)?;
        self.call_void(b, self.free, &[data_value.into()])?;
        ret(b, status)?;

        b.position_at_end(finish);
        let handle = self
            .call(
                b,
                self.malloc,
                &[size.const_int(16, false).into()],
                "handle",
            )?
            .into_pointer_value();
        let store = block("store_handle");
        b.build_conditional_branch(b.build_is_null(handle, "handle_failed")?, no_handle, store)?;
        b.position_at_end(no_handle);
        self.call_void(b, self.free, &[data_value.into()])?;
        ret(b, self.constant(ALLOCATION_FAILED))?;
        b.position_at_end(store);
        b.build_store(handle, filled_value)?;
        let data_slot = self.data_slot(b, handle)?;
        b.build_store(data_slot, data_value)?;
        let address = b.build_ptr_to_int(handle, long, "handle_address")?;
        b.build_return(Some(&address))?;

        b.position_at_end(out_of_memory);
        ret(b, self.constant(ALLOCATION_FAILED))?;
        Ok(function)
    }

    fn data_slot(
        &self,
        b: &Builder<'ctx>,
        handle: PointerValue<'ctx>,
    ) -> Result<PointerValue<'ctx>, LlvmAdapterError> {
        // SAFETY: the handle block is 16 bytes: size at 0, data pointer at 8.
        Ok(unsafe {
            b.build_in_bounds_gep(
                self.context.i8_type(),
                handle,
                &[self.size.const_int(8, false)],
                "data_slot",
            )?
        })
    }

    /// `i32 koven.file.size(i64 handle)`；大小不超过调用时的 Int 上限。
    fn define_size(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let function = self.function(
            llvm,
            "koven.file.size",
            self.int.fn_type(&[self.long.into()], false),
        );
        let b = &self.context.create_builder();
        b.position_at_end(self.context.append_basic_block(function, "entry"));
        let handle = b.build_int_to_ptr(
            function.get_nth_param(0).expect("handle").into_int_value(),
            self.pointer,
            "handle",
        )?;
        let size = b.build_load(self.size, handle, "size")?.into_int_value();
        let narrow = b.build_int_truncate(size, self.int, "size_int")?;
        b.build_return(Some(&narrow))?;
        Ok(function)
    }

    /// `i8 koven.file.byte(i64 handle, i32 index)`；调用者已检查 `0 <= index < size`。
    fn define_byte(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let i8 = self.context.i8_type();
        let function = self.function(
            llvm,
            "koven.file.byte",
            i8.fn_type(&[self.long.into(), self.int.into()], false),
        );
        let b = &self.context.create_builder();
        b.position_at_end(self.context.append_basic_block(function, "entry"));
        let handle = b.build_int_to_ptr(
            function.get_nth_param(0).expect("handle").into_int_value(),
            self.pointer,
            "handle",
        )?;
        let index = function.get_nth_param(1).expect("index").into_int_value();
        let data = b
            .build_load(self.pointer, self.data_slot(b, handle)?, "data")?
            .into_pointer_value();
        let offset = b.build_int_z_extend(index, self.size, "offset")?;
        // SAFETY: the adapter aborts before this call unless index < size.
        let address = unsafe { b.build_in_bounds_gep(i8, data, &[offset], "address")? };
        let value = b.build_load(i8, address, "byte")?;
        b.build_return(Some(&value))?;
        Ok(function)
    }

    /// `i32 koven.file.release(i64 handle)`：释放数据与句柄块，返回 0。
    fn define_release(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let function = self.function(
            llvm,
            "koven.file.release",
            self.int.fn_type(&[self.long.into()], false),
        );
        let b = &self.context.create_builder();
        b.position_at_end(self.context.append_basic_block(function, "entry"));
        let handle = b.build_int_to_ptr(
            function.get_nth_param(0).expect("handle").into_int_value(),
            self.pointer,
            "handle",
        )?;
        let data = b.build_load(self.pointer, self.data_slot(b, handle)?, "data")?;
        self.call_void(b, self.free, &[data.into()])?;
        self.call_void(b, self.free, &[handle.into()])?;
        b.build_return(Some(&self.constant(0)))?;
        Ok(function)
    }

    /// `i32 koven.file.write(ptr path, i64 path_length, ptr bytes, i64 length)`。
    fn define_write(
        &self,
        llvm: &LlvmModule<'ctx>,
        descriptor_write: FunctionValue<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, size, pointer) = (self.int, self.size, self.pointer);
        let function = self.function(
            llvm,
            "koven.file.write",
            int.fn_type(
                &[pointer.into(), size.into(), pointer.into(), size.into()],
                false,
            ),
        );
        let path = function
            .get_nth_param(0)
            .expect("path")
            .into_pointer_value();
        let path_length = function
            .get_nth_param(1)
            .expect("path length")
            .into_int_value();
        let bytes = function
            .get_nth_param(2)
            .expect("bytes")
            .into_pointer_value();
        let length = function.get_nth_param(3).expect("length").into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let out_of_memory = block("out_of_memory");
        b.position_at_end(entry);
        let ret = |b: &Builder<'ctx>, status: IntValue<'ctx>| -> Result<(), LlvmAdapterError> {
            b.build_return(Some(&status))?;
            Ok(())
        };
        let c_path = self.c_path(b, function, path, path_length, out_of_memory)?;
        let descriptor = self.open_path(
            b,
            function,
            c_path,
            libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC,
            &ret,
        )?;
        let status = self.write_all_status(b, descriptor_write, descriptor, bytes, length)?;
        self.close_with_status(b, function, descriptor, status)?;
        b.position_at_end(out_of_memory);
        ret(b, self.constant(ALLOCATION_FAILED))?;
        Ok(function)
    }

    fn write_all_status(
        &self,
        b: &Builder<'ctx>,
        descriptor_write: FunctionValue<'ctx>,
        descriptor: IntValue<'ctx>,
        bytes: PointerValue<'ctx>,
        length: IntValue<'ctx>,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        let write_errno = self
            .call(
                b,
                descriptor_write,
                &[descriptor.into(), bytes.into(), length.into()],
                "write_errno",
            )?
            .into_int_value();
        let succeeded =
            b.build_int_compare(IntPredicate::EQ, write_errno, self.constant(0), "write_ok")?;
        Ok(b.build_select(
            succeeded,
            self.constant(0),
            self.classify(b, write_errno)?,
            "write_status",
        )?
        .into_int_value())
    }

    /// Close exactly once, preserving any earlier error over a close failure.
    fn close_with_status(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        descriptor: IntValue<'ctx>,
        status: IntValue<'ctx>,
    ) -> Result<(), LlvmAdapterError> {
        let block = |name| self.context.append_basic_block(function, name);
        let succeeded =
            b.build_int_compare(IntPredicate::EQ, status, self.constant(0), "operation_ok")?;
        let closed = self
            .call(b, self.close, &[descriptor.into()], "closed")?
            .into_int_value();
        let close_failed = block("close_failed");
        let done = block("done");
        let close_error =
            b.build_int_compare(IntPredicate::NE, closed, self.constant(0), "close_error")?;
        // 写入失败时保留写入错误；只有写入成功而 close 失败才报告 close 错误。
        let report_close = b.build_and(close_error, succeeded, "report_close")?;
        b.build_conditional_branch(report_close, close_failed, done)?;
        b.position_at_end(close_failed);
        let close_status = self.classify(b, self.errno_value(b)?)?;
        b.build_return(Some(&close_status))?;
        b.position_at_end(done);
        b.build_return(Some(&status))?;
        Ok(())
    }
}
