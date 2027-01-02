//! SPEC-1600：进程调用名与当前工作目录。
//!
//! - `koven.process.argc`／`koven.process.argv`：internal 全局，初值 0／null，只在程序调用
//!   `processInvocationName` 时与 `koven.system.invocation_name` 一起定义；native `main` wrapper
//!   随之在入口把宿主 argc／argv 存入（见 `string/entry.rs`）。宿主数组不复制、不修改。
//!   只查询工作目录的程序不定义它们，入口保持原形态。
//! - `i64 koven.system.invocation_name()`：复制 argv[0] 到 `{ i64 size, ptr data }` 句柄；argc 不为正、
//!   argv 或 argv[0] 为空指针时返回 [`ABSENT`]。
//! - `i64 koven.system.current_directory()`：以从 4096 字节起倍增的缓冲调用 `getcwd`，ERANGE 时扩容，
//!   其余失败按宿主原因表分类。
//!
//! 结果超过 Koven `Int` 可表示的字节数时返回 [`HOST_LIMIT`]；分配失败返回 [`ALLOCATION_FAILED`]。
//! UTF-8 校验在 Koven 侧。

use super::*;

/// wrapper 写入的宿主 argc（i32）。
pub(in crate::llvm) const PROCESS_ARGC: &str = "koven.process.argc";
/// wrapper 写入的宿主 argv（ptr）。
pub(in crate::llvm) const PROCESS_ARGV: &str = "koven.process.argv";
/// 调用名不存在；与 EOF、未设置的环境变量同码，Koven 侧据此返回 `Ok(null)`。
const ABSENT: i32 = -7;
/// `getcwd` 的初始缓冲字节数。
const INITIAL_DIRECTORY_CAPACITY: u64 = 4096;
/// 结果字节数上限：Koven `String` 与句柄大小都是 `Int`。
const MAX_RESULT_BYTES: u64 = i32::MAX as u64;

impl<'ctx> Natives<'ctx> {
    fn declare_strlen(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        declare(
            llvm,
            "strlen",
            self.size.fn_type(&[self.pointer.into()], false),
        )
    }

    /// 定义两全局与 `koven.system.invocation_name`。
    pub(super) fn define_invocation_name(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long, size, pointer) = (self.int, self.long, self.size, self.pointer);
        let argc = llvm.add_global(int, None, PROCESS_ARGC);
        argc.set_linkage(Linkage::Internal);
        argc.set_initializer(&int.const_zero());
        let argv = llvm.add_global(pointer, None, PROCESS_ARGV);
        argv.set_linkage(Linkage::Internal);
        argv.set_initializer(&pointer.const_null());
        let strlen = self.declare_strlen(llvm)?;
        let function = self.function(
            llvm,
            "koven.system.invocation_name",
            long.fn_type(&[], false),
        );
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let present = block("present");
        let item_block = block("item");
        let copy = block("copy");
        let store = block("store");
        let absent = block("absent");
        let too_long = block("too_long");
        let out_of_memory = block("out_of_memory");

        // argc 不为正或 argv 为空指针即不存在。
        b.position_at_end(entry);
        let count = b
            .build_load(int, argc.as_pointer_value(), "argc")?
            .into_int_value();
        let vector = b
            .build_load(pointer, argv.as_pointer_value(), "argv")?
            .into_pointer_value();
        let positive =
            b.build_int_compare(IntPredicate::SGT, count, int.const_zero(), "argc_positive")?;
        let has_vector = b.build_is_not_null(vector, "argv_present")?;
        let available = b.build_and(positive, has_vector, "name_available")?;
        b.build_conditional_branch(available, present, absent)?;
        b.position_at_end(present);
        let item = b.build_load(pointer, vector, "argv0")?.into_pointer_value();
        b.build_conditional_branch(b.build_is_null(item, "argv0_null")?, absent, item_block)?;
        b.position_at_end(item_block);
        let length = self
            .call(b, strlen, &[item.into()], "name_length")?
            .into_int_value();
        let over = b.build_int_compare(
            IntPredicate::UGT,
            length,
            size.const_int(MAX_RESULT_BYTES, false),
            "name_too_long",
        )?;
        b.build_conditional_branch(over, too_long, copy)?;
        b.position_at_end(copy);
        // 空串也分配至少 1 字节，使句柄的数据指针非空。
        let allocation = b.build_int_add(length, size.const_int(1, false), "name_allocation")?;
        let data = self
            .call(b, self.malloc, &[allocation.into()], "name_data")?
            .into_pointer_value();
        b.build_conditional_branch(
            b.build_is_null(data, "name_alloc_failed")?,
            out_of_memory,
            store,
        )?;
        b.position_at_end(store);
        self.call(
            b,
            self.memcpy,
            &[data.into(), item.into(), length.into()],
            "copy_name",
        )?;
        self.return_buffer_handle(b, function, data, length)?;

        b.position_at_end(absent);
        self.return_status(b, self.constant(ABSENT))?;
        b.position_at_end(too_long);
        self.return_status(b, self.constant(HOST_LIMIT))?;
        b.position_at_end(out_of_memory);
        self.return_status(b, self.constant(ALLOCATION_FAILED))?;
        Ok(function)
    }

    /// 定义 `koven.system.current_directory`。
    pub(super) fn define_current_directory(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (long, size, pointer) = (self.long, self.size, self.pointer);
        let strlen = self.declare_strlen(llvm)?;
        let getcwd = declare(
            llvm,
            "getcwd",
            pointer.fn_type(&[pointer.into(), size.into()], false),
        )?;
        let function = self.function(
            llvm,
            "koven.system.current_directory",
            long.fn_type(&[], false),
        );
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let attempt = block("attempt");
        let allocated = block("allocated");
        let found = block("found");
        let found_fits = block("found_fits");
        let release_long = block("release_long");
        let failed = block("failed");
        let grow = block("grow");
        let retry = block("retry");
        let classify = block("classify");
        let too_long = block("too_long");
        let out_of_memory = block("out_of_memory");

        b.position_at_end(entry);
        b.build_unconditional_branch(attempt)?;
        b.position_at_end(attempt);
        let capacity = b.build_phi(size, "capacity")?;
        capacity.add_incoming(&[(&size.const_int(INITIAL_DIRECTORY_CAPACITY, false), entry)]);
        let capacity_value = capacity.as_basic_value().into_int_value();
        let buffer = self
            .call(b, self.malloc, &[capacity_value.into()], "directory_buffer")?
            .into_pointer_value();
        b.build_conditional_branch(
            b.build_is_null(buffer, "buffer_failed")?,
            out_of_memory,
            allocated,
        )?;
        b.position_at_end(allocated);
        let answer = self
            .call(b, getcwd, &[buffer.into(), capacity_value.into()], "getcwd")?
            .into_pointer_value();
        b.build_conditional_branch(b.build_is_null(answer, "getcwd_failed")?, failed, found)?;
        b.position_at_end(found);
        let length = self
            .call(b, strlen, &[buffer.into()], "directory_length")?
            .into_int_value();
        let over = b.build_int_compare(
            IntPredicate::UGT,
            length,
            size.const_int(MAX_RESULT_BYTES, false),
            "directory_too_long",
        )?;
        b.build_conditional_branch(over, release_long, found_fits)?;
        b.position_at_end(release_long);
        self.call_void(b, self.free, &[buffer.into()])?;
        b.build_unconditional_branch(too_long)?;
        b.position_at_end(found_fits);
        self.return_buffer_handle(b, function, buffer, length)?;
        b.position_at_end(failed);
        let errno = self.errno_value(b)?;
        self.call_void(b, self.free, &[buffer.into()])?;
        let range = b.build_int_compare(
            IntPredicate::EQ,
            errno,
            self.constant(libc::ERANGE),
            "erange",
        )?;
        b.build_conditional_branch(range, grow, classify)?;
        b.position_at_end(grow);
        // 下一次容量超过 Int 上限加一个终止符时，路径已不可能装进 Koven String。
        let next = b.build_int_mul(capacity_value, size.const_int(2, false), "next_capacity")?;
        let beyond = b.build_int_compare(
            IntPredicate::UGT,
            capacity_value,
            size.const_int(MAX_RESULT_BYTES, false),
            "capacity_beyond",
        )?;
        b.build_conditional_branch(beyond, too_long, retry)?;
        b.position_at_end(retry);
        capacity.add_incoming(&[(&next, retry)]);
        b.build_unconditional_branch(attempt)?;
        b.position_at_end(classify);
        let status = self.classify(b, errno)?;
        self.return_status(b, status)?;

        b.position_at_end(too_long);
        self.return_status(b, self.constant(HOST_LIMIT))?;
        b.position_at_end(out_of_memory);
        self.return_status(b, self.constant(ALLOCATION_FAILED))?;
        Ok(function)
    }

    /// 定义 `i32 koven.system.process_status(i32 argc, ptr packed, i64 packed_length)`。
    ///
    /// `packed` 为 `argc` 个紧邻的 NUL 结尾 C 字符串（`program\0arg0\0...`）；
    /// 返回 `0..=255` 正常退出码、`1024 + sig` 信号终止码或负分类码。
    /// `posix_spawnp` 直接返回 errno，不写入线程 `errno`。
    pub(super) fn define_process_status(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, size, pointer) = (self.int, self.size, self.pointer);
        let i8 = self.context.i8_type();
        let posix_spawnp = declare(
            llvm,
            "posix_spawnp",
            int.fn_type(
                &[
                    pointer.into(),
                    pointer.into(),
                    pointer.into(),
                    pointer.into(),
                    pointer.into(),
                    pointer.into(),
                ],
                false,
            ),
        )?;
        let waitpid = declare(
            llvm,
            "waitpid",
            int.fn_type(&[int.into(), pointer.into(), int.into()], false),
        )?;
        #[cfg(target_os = "macos")]
        let get_environ = declare(llvm, "_NSGetEnviron", pointer.fn_type(&[], false))?;
        #[cfg(target_os = "linux")]
        let environ_global = llvm
            .get_global("environ")
            .unwrap_or_else(|| llvm.add_global(pointer, None, "environ"));

        let function = self.function(
            llvm,
            "koven.system.process_status",
            int.fn_type(&[int.into(), pointer.into(), size.into()], false),
        );
        let argc = function.get_nth_param(0).expect("argc").into_int_value();
        let packed = function
            .get_nth_param(1)
            .expect("packed")
            .into_pointer_value();
        let packed_length = function
            .get_nth_param(2)
            .expect("packed_length")
            .into_int_value();

        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let check_alloc = block("check_alloc");
        let arg_loop = block("arg_loop");
        let arg_store = block("arg_store");
        let scan_nul = block("scan_nul");
        let scan_check = block("scan_check");
        let scan_step = block("scan_step");
        let arg_next = block("arg_next");
        let do_spawn = block("do_spawn");
        let spawn_failed = block("spawn_failed");
        let wait_loop = block("wait_loop");
        let wait_error = block("wait_error");
        let wait_failed = block("wait_failed");
        let decode_status = block("decode_status");
        let bad_input = block("bad_input");
        let out_of_memory = block("out_of_memory");

        b.position_at_end(entry);
        let pid_slot = b.build_alloca(int, "pid")?;
        let status_slot = b.build_alloca(int, "wait_status")?;
        let argc_ok = b.build_int_compare(IntPredicate::SGT, argc, int.const_zero(), "argc_ok")?;
        let len_ok = b.build_int_compare(
            IntPredicate::SGT,
            packed_length,
            size.const_zero(),
            "len_ok",
        )?;
        let input_ok = b.build_and(argc_ok, len_ok, "input_ok")?;
        b.build_conditional_branch(input_ok, check_alloc, bad_input)?;

        b.position_at_end(check_alloc);
        let argc_size = b.build_int_z_extend(argc, size, "argc_size")?;
        let argv_count = b.build_int_add(argc_size, size.const_int(1, false), "argv_count")?;
        let argv_bytes = b.build_int_mul(argv_count, size.const_int(8, false), "argv_bytes")?;
        let argv = self
            .call(b, self.malloc, &[argv_bytes.into()], "argv")?
            .into_pointer_value();
        b.build_conditional_branch(b.build_is_null(argv, "argv_null")?, out_of_memory, arg_loop)?;

        b.position_at_end(arg_loop);
        let idx = b.build_phi(size, "arg_idx")?;
        let offset = b.build_phi(size, "arg_offset")?;
        idx.add_incoming(&[(&size.const_zero(), check_alloc)]);
        offset.add_incoming(&[(&size.const_zero(), check_alloc)]);
        let idx_val = idx.as_basic_value().into_int_value();
        let offset_val = offset.as_basic_value().into_int_value();
        let more_args = b.build_int_compare(IntPredicate::ULT, idx_val, argc_size, "more_args")?;
        b.build_conditional_branch(more_args, arg_store, do_spawn)?;

        b.position_at_end(arg_store);
        let in_bounds =
            b.build_int_compare(IntPredicate::ULT, offset_val, packed_length, "in_bounds")?;
        let free_and_bad = block("free_and_bad");
        b.build_conditional_branch(in_bounds, scan_nul, free_and_bad)?;

        b.position_at_end(scan_nul);
        // SAFETY: offset_val < packed_length.
        let arg_ptr = unsafe { b.build_in_bounds_gep(i8, packed, &[offset_val], "arg_ptr")? };
        // SAFETY: idx_val < argc_size < argv_count.
        let argv_slot = unsafe { b.build_in_bounds_gep(pointer, argv, &[idx_val], "argv_slot")? };
        b.build_store(argv_slot, arg_ptr)?;
        b.build_unconditional_branch(scan_check)?;

        b.position_at_end(scan_check);
        let cur = b.build_phi(size, "scan_pos")?;
        cur.add_incoming(&[(&offset_val, scan_nul)]);
        let cur_val = cur.as_basic_value().into_int_value();
        let cur_ok = b.build_int_compare(IntPredicate::ULT, cur_val, packed_length, "cur_ok")?;
        b.build_conditional_branch(cur_ok, scan_step, free_and_bad)?;

        b.position_at_end(scan_step);
        // SAFETY: cur_val < packed_length.
        let byte_ptr = unsafe { b.build_in_bounds_gep(i8, packed, &[cur_val], "byte_ptr")? };
        let byte_val = b.build_load(i8, byte_ptr, "byte_val")?.into_int_value();
        let is_nul = b.build_int_compare(IntPredicate::EQ, byte_val, i8.const_zero(), "is_nul")?;
        let next_pos = b.build_int_add(cur_val, size.const_int(1, false), "next_pos")?;
        cur.add_incoming(&[(&next_pos, scan_step)]);
        b.build_conditional_branch(is_nul, arg_next, scan_check)?;

        b.position_at_end(arg_next);
        let next_idx = b.build_int_add(idx_val, size.const_int(1, false), "next_idx")?;
        idx.add_incoming(&[(&next_idx, arg_next)]);
        offset.add_incoming(&[(&next_pos, arg_next)]);
        b.build_unconditional_branch(arg_loop)?;

        b.position_at_end(free_and_bad);
        self.call_void(b, self.free, &[argv.into()])?;
        b.build_unconditional_branch(bad_input)?;

        b.position_at_end(do_spawn);
        // SAFETY: argc_size == argv_count - 1.
        let null_slot =
            unsafe { b.build_in_bounds_gep(pointer, argv, &[argc_size], "argv_null_slot")? };
        b.build_store(null_slot, pointer.const_null())?;
        let program_ptr = b
            .build_load(pointer, argv, "program_ptr")?
            .into_pointer_value();
        #[cfg(target_os = "macos")]
        let envp = {
            let env_ptr_ptr = self
                .call(b, get_environ, &[], "environ_ptr_ptr")?
                .into_pointer_value();
            b.build_load(pointer, env_ptr_ptr, "envp")?
                .into_pointer_value()
        };
        #[cfg(target_os = "linux")]
        let envp = b
            .build_load(pointer, environ_global.as_pointer_value(), "envp")?
            .into_pointer_value();
        let spawn_rc = self
            .call(
                b,
                posix_spawnp,
                &[
                    pid_slot.into(),
                    program_ptr.into(),
                    pointer.const_null().into(),
                    pointer.const_null().into(),
                    argv.into(),
                    envp.into(),
                ],
                "spawn_rc",
            )?
            .into_int_value();
        let spawn_ok =
            b.build_int_compare(IntPredicate::EQ, spawn_rc, int.const_zero(), "spawn_ok")?;
        b.build_conditional_branch(spawn_ok, wait_loop, spawn_failed)?;

        b.position_at_end(spawn_failed);
        self.call_void(b, self.free, &[argv.into()])?;
        let spawn_status = self.classify(b, spawn_rc)?;
        b.build_return(Some(&spawn_status))?;

        b.position_at_end(wait_loop);
        let pid = b.build_load(int, pid_slot, "pid_val")?.into_int_value();
        let waited = self
            .call(
                b,
                waitpid,
                &[pid.into(), status_slot.into(), int.const_zero().into()],
                "waited",
            )?
            .into_int_value();
        let wait_neg =
            b.build_int_compare(IntPredicate::SLT, waited, int.const_zero(), "wait_neg")?;
        b.build_conditional_branch(wait_neg, wait_error, decode_status)?;

        b.position_at_end(wait_error);
        let errno = self.errno_value(b)?;
        let eintr = b.build_int_compare(
            IntPredicate::EQ,
            errno,
            self.constant(libc::EINTR),
            "wait_eintr",
        )?;
        b.build_conditional_branch(eintr, wait_loop, wait_failed)?;

        b.position_at_end(wait_failed);
        self.call_void(b, self.free, &[argv.into()])?;
        let wait_err_status = self.classify(b, errno)?;
        b.build_return(Some(&wait_err_status))?;

        b.position_at_end(decode_status);
        self.call_void(b, self.free, &[argv.into()])?;
        let raw_status = b
            .build_load(int, status_slot, "raw_status")?
            .into_int_value();
        let sig = b.build_and(raw_status, self.constant(0x7f), "sig")?;
        let exited = b.build_int_compare(IntPredicate::EQ, sig, int.const_zero(), "exited")?;
        let shifted = b.build_right_shift(raw_status, self.constant(8), false, "shifted")?;
        let exit_code = b.build_and(shifted, self.constant(0xff), "exit_code")?;
        let not_stopped =
            b.build_int_compare(IntPredicate::NE, sig, self.constant(0x7f), "not_stopped")?;
        let sig_code = b.build_int_add(self.constant(1024), sig, "sig_code")?;
        let non_exit = b
            .build_select(not_stopped, sig_code, self.constant(OTHER), "non_exit")?
            .into_int_value();
        let final_code = b
            .build_select(exited, exit_code, non_exit, "final_code")?
            .into_int_value();
        b.build_return(Some(&final_code))?;

        b.position_at_end(bad_input);
        b.build_return(Some(&self.constant(OTHER)))?;

        b.position_at_end(out_of_memory);
        b.build_return(Some(&self.constant(ALLOCATION_FAILED)))?;
        Ok(function)
    }
}
