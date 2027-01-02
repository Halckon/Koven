//! SYS-PROC 第 2 步：双管道有界捕获子进程 stdout/stderr。
//!
//! `i64 koven.system.process_output(i32 argc, ptr packed, i64 packed_length, i32 max_bytes)`
//!
//! 成功时返回 `{ i64 size, ptr data }` 句柄：
//! - `[0..4)`：`i32` LE `raw_status`（`0..=255` 正常退出码或 `1024 + sig` 信号码）
//! - `[4..8)`：`i32` LE `stdout_len`
//! - `[8..12)`：`i32` LE `stderr_len`
//! - `[12 .. 12 + stdout_len)`：stdout 原始字节
//! - `[12 + stdout_len .. 12 + stdout_len + stderr_len)`：stderr 原始字节
//!
//! 若 `stdout_len + stderr_len > max_bytes`，立即关闭读端、向子进程发送 `SIGKILL` 并 `waitpid`
//! 回收（防止管道写满死锁或留下僵尸进程），返回 [`OVER_LIMIT`]（`-4`）。
//! 分配失败返回 [`ALLOCATION_FAILED`]（`-6`），由 adapter 按 Abort 合同终止。

use super::*;

/// 每次 `read` 使用的栈上临时缓冲字节数。
const CHUNK_BYTES: u64 = 4096;
/// 可扩容输出缓冲的初始字节数（不超过 `max_bytes + 1`）。
const INITIAL_CAPTURE_BYTES: u64 = 256;
/// `posix_spawn_file_actions_t` 在 macOS (8B) 与 Linux (80B) 上的安全上界。
const FILE_ACTIONS_BYTES: u64 = 128;
const POLLFD_ALIGN: u32 = std::mem::align_of::<libc::pollfd>() as u32;
const NFDS_BITS: u32 = (std::mem::size_of::<libc::nfds_t>() * 8) as u32;

impl<'ctx> Natives<'ctx> {
    /// 写入小端 `i32` 到 `buf[offset..offset + 4)`。
    pub(super) fn store_i32_le(
        &self,
        b: &Builder<'ctx>,
        buf: PointerValue<'ctx>,
        offset: u64,
        value: IntValue<'ctx>,
    ) -> Result<(), LlvmAdapterError> {
        let i8 = self.context.i8_type();
        for shift in 0..4u64 {
            let shifted = if shift == 0 {
                value
            } else {
                b.build_right_shift(value, self.constant((shift * 8) as i32), false, "le_shift")?
            };
            let byte = b.build_int_truncate(shifted, i8, "le_byte")?;
            // SAFETY: caller allocates at least offset + 4 bytes.
            let slot = unsafe {
                b.build_in_bounds_gep(i8, buf, &[self.size.const_int(offset + shift, false)], "le")?
            };
            b.build_store(slot, byte)?;
        }
        Ok(())
    }

    /// 内部辅助：`i32 koven.system.buf_append(ptr buf_slot, ptr len_slot, ptr cap_slot, ptr chunk, i64 n)`。
    /// 成功返回 0，分配失败返回 `ALLOCATION_FAILED`。
    fn define_buf_append(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, size, pointer) = (self.int, self.size, self.pointer);
        let i8 = self.context.i8_type();
        let function = self.function(
            llvm,
            "koven.system.buf_append",
            int.fn_type(
                &[
                    pointer.into(),
                    pointer.into(),
                    pointer.into(),
                    pointer.into(),
                    size.into(),
                ],
                false,
            ),
        );
        let buf_slot = function
            .get_nth_param(0)
            .expect("buf_slot")
            .into_pointer_value();
        let len_slot = function
            .get_nth_param(1)
            .expect("len_slot")
            .into_pointer_value();
        let cap_slot = function
            .get_nth_param(2)
            .expect("cap_slot")
            .into_pointer_value();
        let chunk = function
            .get_nth_param(3)
            .expect("chunk")
            .into_pointer_value();
        let n = function.get_nth_param(4).expect("n").into_int_value();

        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let need_grow = block("need_grow");
        let grow_loop = block("grow_loop");
        let grow_step = block("grow_step");
        let do_realloc = block("do_realloc");
        let realloc_ok = block("realloc_ok");
        let copy = block("copy");
        let oom = block("oom");

        b.position_at_end(entry);
        let len = b.build_load(size, len_slot, "len")?.into_int_value();
        let cap = b.build_load(size, cap_slot, "cap")?.into_int_value();
        let needed = b.build_int_add(len, n, "needed")?;
        let fits = b.build_int_compare(IntPredicate::ULE, needed, cap, "fits")?;
        b.build_conditional_branch(fits, copy, need_grow)?;

        b.position_at_end(need_grow);
        let init_cap = b
            .build_select(
                b.build_int_compare(IntPredicate::EQ, cap, size.const_zero(), "cap_zero")?,
                size.const_int(INITIAL_CAPTURE_BYTES, false),
                cap,
                "init_cap",
            )?
            .into_int_value();
        b.build_unconditional_branch(grow_loop)?;

        b.position_at_end(grow_loop);
        let cur_cap = b.build_phi(size, "cur_cap")?;
        cur_cap.add_incoming(&[(&init_cap, need_grow)]);
        let cur_cap_val = cur_cap.as_basic_value().into_int_value();
        let enough = b.build_int_compare(IntPredicate::UGE, cur_cap_val, needed, "enough")?;
        b.build_conditional_branch(enough, do_realloc, grow_step)?;

        b.position_at_end(grow_step);
        let doubled = b.build_int_mul(cur_cap_val, size.const_int(2, false), "doubled")?;
        cur_cap.add_incoming(&[(&doubled, grow_step)]);
        b.build_unconditional_branch(grow_loop)?;

        b.position_at_end(do_realloc);
        let old_buf = b
            .build_load(pointer, buf_slot, "old_buf")?
            .into_pointer_value();
        let grown = self
            .call(
                b,
                self.realloc,
                &[old_buf.into(), cur_cap_val.into()],
                "grown",
            )?
            .into_pointer_value();
        b.build_conditional_branch(b.build_is_null(grown, "grown_null")?, oom, realloc_ok)?;

        b.position_at_end(realloc_ok);
        b.build_store(buf_slot, grown)?;
        b.build_store(cap_slot, cur_cap_val)?;
        b.build_unconditional_branch(copy)?;

        b.position_at_end(copy);
        let dest_buf = b
            .build_load(pointer, buf_slot, "dest_buf")?
            .into_pointer_value();
        // SAFETY: dest_buf has capacity >= len + n.
        let dest = unsafe { b.build_in_bounds_gep(i8, dest_buf, &[len], "dest")? };
        self.call(
            b,
            self.memcpy,
            &[dest.into(), chunk.into(), n.into()],
            "append_copy",
        )?;
        b.build_store(len_slot, needed)?;
        b.build_return(Some(&self.constant(0)))?;

        b.position_at_end(oom);
        b.build_return(Some(&self.constant(ALLOCATION_FAILED)))?;
        Ok(function)
    }

    pub(super) fn define_process_output(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long, size, pointer) = (self.int, self.long, self.size, self.pointer);
        let i8 = self.context.i8_type();
        let i16 = self.context.i16_type();
        let buf_append = self.define_buf_append(llvm)?;

        let memset = declare(
            llvm,
            "memset",
            pointer.fn_type(&[pointer.into(), int.into(), size.into()], false),
        )?;
        let pipe = declare(llvm, "pipe", int.fn_type(&[pointer.into()], false))?;
        let fcntl = declare(llvm, "fcntl", int.fn_type(&[int.into(), int.into()], true))?;
        let nfds = if NFDS_BITS == 64 { self.long } else { int };
        let poll = declare(
            llvm,
            "poll",
            int.fn_type(&[pointer.into(), nfds.into(), int.into()], false),
        )?;
        let kill = declare(llvm, "kill", int.fn_type(&[int.into(), int.into()], false))?;
        let fa_init = declare(
            llvm,
            "posix_spawn_file_actions_init",
            int.fn_type(&[pointer.into()], false),
        )?;
        let fa_dup2 = declare(
            llvm,
            "posix_spawn_file_actions_adddup2",
            int.fn_type(&[pointer.into(), int.into(), int.into()], false),
        )?;
        let fa_close = declare(
            llvm,
            "posix_spawn_file_actions_addclose",
            int.fn_type(&[pointer.into(), int.into()], false),
        )?;
        let fa_destroy = declare(
            llvm,
            "posix_spawn_file_actions_destroy",
            int.fn_type(&[pointer.into()], false),
        )?;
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
            "koven.system.process_output",
            long.fn_type(
                &[int.into(), pointer.into(), size.into(), int.into()],
                false,
            ),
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
        let max_bytes = function
            .get_nth_param(3)
            .expect("max_bytes")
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
        let free_argv_bad = block("free_argv_bad");
        let make_pipes = block("make_pipes");
        let make_err_pipe = block("make_err_pipe");
        let pipe_out_failed = block("pipe_out_failed");
        let pipe_err_failed = block("pipe_err_failed");
        let do_spawn = block("do_spawn");
        let spawn_failed = block("spawn_failed");
        let setup_poll = block("setup_poll");
        let poll_loop = block("poll_loop");
        let poll_call = block("poll_call");
        let poll_err = block("poll_err");
        let check_out = block("check_out");
        let read_out = block("read_out");
        let out_got = block("out_got");
        let out_nonpos = block("out_nonpos");
        let out_eof = block("out_eof");
        let out_err = block("out_err");
        let check_err = block("check_err");
        let read_err = block("read_err");
        let err_got = block("err_got");
        let err_nonpos = block("err_nonpos");
        let err_eof = block("err_eof");
        let err_err = block("err_err");
        let abort_kill = block("abort_kill");
        let abort_wait = block("abort_wait");
        let abort_done = block("abort_done");
        let wait_loop = block("wait_loop");
        let wait_err = block("wait_err");
        let pack_result = block("pack_result");
        let pack_alloc_ok = block("pack_alloc_ok");
        let bad_input = block("bad_input");
        let oom = block("oom");

        b.position_at_end(entry);
        let pid_slot = b.build_alloca(int, "pid")?;
        let status_slot = b.build_alloca(int, "wait_status")?;
        let out_fds = b.build_array_alloca(int, int.const_int(2, false), "out_fds")?;
        let err_fds = b.build_array_alloca(int, int.const_int(2, false), "err_fds")?;
        let fa_slot = b.build_array_alloca(
            i8,
            size.const_int(FILE_ACTIONS_BYTES, false),
            "file_actions",
        )?;
        let fds_slot = b.build_array_alloca(i8, size.const_int(16, false), "pollfds")?;
        fds_slot
            .as_instruction()
            .expect("alloca is an instruction")
            .set_alignment(POLLFD_ALIGN)
            .map_err(|error| LlvmAdapterError::Build(error.to_string()))?;
        let chunk_slot =
            b.build_array_alloca(i8, size.const_int(CHUNK_BYTES, false), "chunk_buf")?;
        let out_buf_slot = b.build_alloca(pointer, "out_buf")?;
        let out_len_slot = b.build_alloca(size, "out_len")?;
        let out_cap_slot = b.build_alloca(size, "out_cap")?;
        let err_buf_slot = b.build_alloca(pointer, "err_buf")?;
        let err_len_slot = b.build_alloca(size, "err_len")?;
        let err_cap_slot = b.build_alloca(size, "err_cap")?;
        let out_open_slot = b.build_alloca(int, "out_open")?;
        let err_open_slot = b.build_alloca(int, "err_open")?;
        let fail_code_slot = b.build_alloca(int, "fail_code")?;
        let should_kill_slot = b.build_alloca(int, "should_kill")?;

        b.build_store(out_buf_slot, pointer.const_null())?;
        b.build_store(out_len_slot, size.const_zero())?;
        b.build_store(out_cap_slot, size.const_zero())?;
        b.build_store(err_buf_slot, pointer.const_null())?;
        b.build_store(err_len_slot, size.const_zero())?;
        b.build_store(err_cap_slot, size.const_zero())?;
        b.build_store(should_kill_slot, int.const_zero())?;

        let argc_ok = b.build_int_compare(IntPredicate::SGT, argc, int.const_zero(), "argc_ok")?;
        let len_ok = b.build_int_compare(
            IntPredicate::SGT,
            packed_length,
            size.const_zero(),
            "len_ok",
        )?;
        let max_ok =
            b.build_int_compare(IntPredicate::SGE, max_bytes, int.const_zero(), "max_ok")?;
        let ok1 = b.build_and(argc_ok, len_ok, "ok1")?;
        let ok2 = b.build_and(ok1, max_ok, "ok2")?;
        b.build_conditional_branch(ok2, check_alloc, bad_input)?;

        b.position_at_end(check_alloc);
        let max_limit = b.build_int_z_extend(max_bytes, size, "max_limit")?;
        let argc_size = b.build_int_z_extend(argc, size, "argc_size")?;
        let argv_count = b.build_int_add(argc_size, size.const_int(1, false), "argv_count")?;
        let argv_bytes = b.build_int_mul(argv_count, size.const_int(8, false), "argv_bytes")?;
        let argv = self
            .call(b, self.malloc, &[argv_bytes.into()], "argv")?
            .into_pointer_value();
        b.build_conditional_branch(b.build_is_null(argv, "argv_null")?, oom, arg_loop)?;

        b.position_at_end(arg_loop);
        let idx = b.build_phi(size, "arg_idx")?;
        let offset = b.build_phi(size, "arg_offset")?;
        idx.add_incoming(&[(&size.const_zero(), check_alloc)]);
        offset.add_incoming(&[(&size.const_zero(), check_alloc)]);
        let idx_val = idx.as_basic_value().into_int_value();
        let offset_val = offset.as_basic_value().into_int_value();
        let more_args = b.build_int_compare(IntPredicate::ULT, idx_val, argc_size, "more_args")?;
        b.build_conditional_branch(more_args, arg_store, make_pipes)?;

        b.position_at_end(arg_store);
        let in_bounds =
            b.build_int_compare(IntPredicate::ULT, offset_val, packed_length, "in_bounds")?;
        b.build_conditional_branch(in_bounds, scan_nul, free_argv_bad)?;

        b.position_at_end(scan_nul);
        // SAFETY: offset_val < packed_length and idx_val < argc_size.
        let arg_ptr = unsafe { b.build_in_bounds_gep(i8, packed, &[offset_val], "arg_ptr")? };
        let argv_slot = unsafe { b.build_in_bounds_gep(pointer, argv, &[idx_val], "argv_slot")? };
        b.build_store(argv_slot, arg_ptr)?;
        b.build_unconditional_branch(scan_check)?;

        b.position_at_end(scan_check);
        let cur = b.build_phi(size, "scan_pos")?;
        cur.add_incoming(&[(&offset_val, scan_nul)]);
        let cur_val = cur.as_basic_value().into_int_value();
        let cur_ok = b.build_int_compare(IntPredicate::ULT, cur_val, packed_length, "cur_ok")?;
        b.build_conditional_branch(cur_ok, scan_step, free_argv_bad)?;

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

        b.position_at_end(free_argv_bad);
        self.call_void(b, self.free, &[argv.into()])?;
        b.build_unconditional_branch(bad_input)?;

        // 创建 stdout/stderr 双管道。
        b.position_at_end(make_pipes);
        let null_slot =
            unsafe { b.build_in_bounds_gep(pointer, argv, &[argc_size], "argv_null_slot")? };
        b.build_store(null_slot, pointer.const_null())?;
        let p_out = self
            .call(b, pipe, &[out_fds.into()], "pipe_out")?
            .into_int_value();
        let p_out_ok =
            b.build_int_compare(IntPredicate::EQ, p_out, int.const_zero(), "p_out_ok")?;
        b.build_conditional_branch(p_out_ok, make_err_pipe, pipe_out_failed)?;

        b.position_at_end(pipe_out_failed);
        let err_p_out = self.classify(b, self.errno_value(b)?)?;
        self.call_void(b, self.free, &[argv.into()])?;
        self.return_status(b, err_p_out)?;

        b.position_at_end(make_err_pipe);
        let p_err = self
            .call(b, pipe, &[err_fds.into()], "pipe_err")?
            .into_int_value();
        let p_err_ok =
            b.build_int_compare(IntPredicate::EQ, p_err, int.const_zero(), "p_err_ok")?;
        b.build_conditional_branch(p_err_ok, do_spawn, pipe_err_failed)?;

        b.position_at_end(pipe_err_failed);
        let err_p_err = self.classify(b, self.errno_value(b)?)?;
        let out_r0 = b.build_load(int, out_fds, "out_r0")?.into_int_value();
        let out_w0_ptr = unsafe {
            b.build_in_bounds_gep(int, out_fds, &[int.const_int(1, false)], "out_w0_ptr")?
        };
        let out_w0 = b.build_load(int, out_w0_ptr, "out_w0")?.into_int_value();
        self.call_void(b, self.close, &[out_r0.into()])?;
        self.call_void(b, self.close, &[out_w0.into()])?;
        self.call_void(b, self.free, &[argv.into()])?;
        self.return_status(b, err_p_err)?;

        // 初始化 file_actions 并调用 posix_spawnp。
        b.position_at_end(do_spawn);
        let out_r = b.build_load(int, out_fds, "out_r")?.into_int_value();
        let out_w_ptr = unsafe {
            b.build_in_bounds_gep(int, out_fds, &[int.const_int(1, false)], "out_w_ptr")?
        };
        let out_w = b.build_load(int, out_w_ptr, "out_w")?.into_int_value();
        let err_r = b.build_load(int, err_fds, "err_r")?.into_int_value();
        let err_w_ptr = unsafe {
            b.build_in_bounds_gep(int, err_fds, &[int.const_int(1, false)], "err_w_ptr")?
        };
        let err_w = b.build_load(int, err_w_ptr, "err_w")?.into_int_value();

        self.call(
            b,
            memset,
            &[
                fa_slot.into(),
                int.const_zero().into(),
                size.const_int(FILE_ACTIONS_BYTES, false).into(),
            ],
            "fa_zero",
        )?;
        self.call(b, fa_init, &[fa_slot.into()], "fa_init")?;
        self.call(
            b,
            fa_dup2,
            &[fa_slot.into(), out_w.into(), self.constant(1).into()],
            "dup_out",
        )?;
        self.call(
            b,
            fa_dup2,
            &[fa_slot.into(), err_w.into(), self.constant(2).into()],
            "dup_err",
        )?;
        for fd in [out_r, out_w, err_r, err_w] {
            self.call(b, fa_close, &[fa_slot.into(), fd.into()], "fa_close")?;
        }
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
                    fa_slot.into(),
                    pointer.const_null().into(),
                    argv.into(),
                    envp.into(),
                ],
                "spawn_rc",
            )?
            .into_int_value();
        self.call(b, fa_destroy, &[fa_slot.into()], "fa_destroy")?;
        self.call_void(b, self.close, &[out_w.into()])?;
        self.call_void(b, self.close, &[err_w.into()])?;
        self.call_void(b, self.free, &[argv.into()])?;
        let spawn_ok =
            b.build_int_compare(IntPredicate::EQ, spawn_rc, int.const_zero(), "spawn_ok")?;
        b.build_conditional_branch(spawn_ok, setup_poll, spawn_failed)?;

        b.position_at_end(spawn_failed);
        self.call_void(b, self.close, &[out_r.into()])?;
        self.call_void(b, self.close, &[err_r.into()])?;
        let spawn_status = self.classify(b, spawn_rc)?;
        self.return_status(b, spawn_status)?;

        // 设置非阻塞读端并初始化 poll 状态。
        b.position_at_end(setup_poll);
        for fd in [out_r, err_r] {
            let flags = self
                .call(
                    b,
                    fcntl,
                    &[fd.into(), self.constant(libc::F_GETFL).into()],
                    "getfl",
                )?
                .into_int_value();
            let nonblock = b.build_or(flags, self.constant(libc::O_NONBLOCK), "nonblock")?;
            self.call(
                b,
                fcntl,
                &[
                    fd.into(),
                    self.constant(libc::F_SETFL).into(),
                    nonblock.into(),
                ],
                "setfl",
            )?;
        }
        b.build_store(out_open_slot, self.constant(1))?;
        b.build_store(err_open_slot, self.constant(1))?;
        b.build_unconditional_branch(poll_loop)?;

        // Helper closure: 写 pollfd[index] = { fd, POLLIN, 0 }。
        let write_pollfd = |index: u64, fd: IntValue<'ctx>| -> Result<(), LlvmAdapterError> {
            let base = unsafe {
                b.build_in_bounds_gep(i8, fds_slot, &[size.const_int(index * 8, false)], "pfd")?
            };
            b.build_store(base, fd)?;
            let ev_ptr =
                unsafe { b.build_in_bounds_gep(i8, base, &[size.const_int(4, false)], "ev_ptr")? };
            b.build_store(ev_ptr, i16.const_int(libc::POLLIN as u64, false))?;
            let rev_ptr =
                unsafe { b.build_in_bounds_gep(i8, base, &[size.const_int(6, false)], "rev_ptr")? };
            b.build_store(rev_ptr, i16.const_zero())?;
            Ok(())
        };
        let read_revents = |index: u64| -> Result<IntValue<'ctx>, LlvmAdapterError> {
            let rev_ptr = unsafe {
                b.build_in_bounds_gep(i8, fds_slot, &[size.const_int(index * 8 + 6, false)], "rev")?
            };
            Ok(b.build_load(i16, rev_ptr, "revents")?.into_int_value())
        };

        b.position_at_end(poll_loop);
        let out_open = b
            .build_load(int, out_open_slot, "out_open")?
            .into_int_value();
        let err_open = b
            .build_load(int, err_open_slot, "err_open")?
            .into_int_value();
        let any_open = b.build_or(out_open, err_open, "any_open")?;
        let keep_going =
            b.build_int_compare(IntPredicate::NE, any_open, int.const_zero(), "keep_going")?;
        b.build_conditional_branch(keep_going, poll_call, wait_loop)?;

        b.position_at_end(poll_call);
        let out_fd_val = b
            .build_select(
                b.build_int_compare(IntPredicate::NE, out_open, int.const_zero(), "oo")?,
                out_r,
                self.constant(-1),
                "out_fd_val",
            )?
            .into_int_value();
        let err_fd_val = b
            .build_select(
                b.build_int_compare(IntPredicate::NE, err_open, int.const_zero(), "eo")?,
                err_r,
                self.constant(-1),
                "err_fd_val",
            )?
            .into_int_value();
        write_pollfd(0, out_fd_val)?;
        write_pollfd(1, err_fd_val)?;
        let prc = self
            .call(
                b,
                poll,
                &[
                    fds_slot.into(),
                    nfds.const_int(2, false).into(),
                    self.constant(-1).into(),
                ],
                "poll_rc",
            )?
            .into_int_value();
        let pneg = b.build_int_compare(IntPredicate::SLT, prc, int.const_zero(), "pneg")?;
        b.build_conditional_branch(pneg, poll_err, check_out)?;

        b.position_at_end(poll_err);
        let perrno = self.errno_value(b)?;
        let peintr = b.build_int_compare(
            IntPredicate::EQ,
            perrno,
            self.constant(libc::EINTR),
            "peintr",
        )?;
        let pcode = self.classify(b, perrno)?;
        b.build_store(fail_code_slot, pcode)?;
        b.build_conditional_branch(peintr, poll_loop, abort_kill)?;

        // 读取 stdout。
        b.position_at_end(check_out);
        let out_rev = read_revents(0)?;
        let out_ready = b.build_int_compare(IntPredicate::NE, out_rev, i16.const_zero(), "or")?;
        let out_is_open =
            b.build_int_compare(IntPredicate::NE, out_open, int.const_zero(), "oo2")?;
        let do_out = b.build_and(out_is_open, out_ready, "do_out")?;
        b.build_conditional_branch(do_out, read_out, check_err)?;

        b.position_at_end(read_out);
        let n_out = self
            .call(
                b,
                self.read,
                &[
                    out_r.into(),
                    chunk_slot.into(),
                    size.const_int(CHUNK_BYTES, false).into(),
                ],
                "n_out",
            )?
            .into_int_value();
        let out_pos = b.build_int_compare(IntPredicate::SGT, n_out, size.const_zero(), "op")?;
        b.build_conditional_branch(out_pos, out_got, out_nonpos)?;

        b.position_at_end(out_got);
        let o_len = b.build_load(size, out_len_slot, "o_len")?.into_int_value();
        let e_len = b.build_load(size, err_len_slot, "e_len")?.into_int_value();
        let cur_total = b.build_int_add(o_len, e_len, "cur_total")?;
        let new_total = b.build_int_add(cur_total, n_out, "new_total")?;
        let over_o = b.build_int_compare(IntPredicate::UGT, new_total, max_limit, "over_o")?;
        let out_append_ok = block("out_append_ok");
        b.build_store(fail_code_slot, self.constant(OVER_LIMIT))?;
        b.build_store(should_kill_slot, self.constant(1))?;
        b.build_conditional_branch(over_o, abort_kill, out_append_ok)?;

        b.position_at_end(out_append_ok);
        b.build_store(should_kill_slot, int.const_zero())?;
        let app_o = self
            .call(
                b,
                buf_append,
                &[
                    out_buf_slot.into(),
                    out_len_slot.into(),
                    out_cap_slot.into(),
                    chunk_slot.into(),
                    n_out.into(),
                ],
                "app_o",
            )?
            .into_int_value();
        let app_o_ok = b.build_int_compare(IntPredicate::EQ, app_o, int.const_zero(), "ao_ok")?;
        b.build_store(fail_code_slot, app_o)?;
        b.build_conditional_branch(app_o_ok, check_err, abort_kill)?;

        b.position_at_end(out_nonpos);
        let out_zero = b.build_int_compare(IntPredicate::EQ, n_out, size.const_zero(), "oz")?;
        b.build_conditional_branch(out_zero, out_eof, out_err)?;

        b.position_at_end(out_eof);
        self.call_void(b, self.close, &[out_r.into()])?;
        b.build_store(out_open_slot, int.const_zero())?;
        b.build_unconditional_branch(check_err)?;

        b.position_at_end(out_err);
        let oe = self.errno_value(b)?;
        let o_retry = b.build_or(
            b.build_int_compare(IntPredicate::EQ, oe, self.constant(libc::EINTR), "oe1")?,
            b.build_or(
                b.build_int_compare(IntPredicate::EQ, oe, self.constant(libc::EAGAIN), "oe2")?,
                b.build_int_compare(
                    IntPredicate::EQ,
                    oe,
                    self.constant(libc::EWOULDBLOCK),
                    "oe3",
                )?,
                "oe_blk",
            )?,
            "o_retry",
        )?;
        let oe_code = self.classify(b, oe)?;
        b.build_store(fail_code_slot, oe_code)?;
        b.build_conditional_branch(o_retry, check_err, abort_kill)?;

        // 读取 stderr。
        b.position_at_end(check_err);
        let err_rev = read_revents(1)?;
        let err_ready = b.build_int_compare(IntPredicate::NE, err_rev, i16.const_zero(), "er")?;
        let err_is_open =
            b.build_int_compare(IntPredicate::NE, err_open, int.const_zero(), "eo2")?;
        let do_err = b.build_and(err_is_open, err_ready, "do_err")?;
        b.build_conditional_branch(do_err, read_err, poll_loop)?;

        b.position_at_end(read_err);
        let n_err = self
            .call(
                b,
                self.read,
                &[
                    err_r.into(),
                    chunk_slot.into(),
                    size.const_int(CHUNK_BYTES, false).into(),
                ],
                "n_err",
            )?
            .into_int_value();
        let err_pos = b.build_int_compare(IntPredicate::SGT, n_err, size.const_zero(), "ep")?;
        b.build_conditional_branch(err_pos, err_got, err_nonpos)?;

        b.position_at_end(err_got);
        let o_len2 = b.build_load(size, out_len_slot, "o_len2")?.into_int_value();
        let e_len2 = b.build_load(size, err_len_slot, "e_len2")?.into_int_value();
        let cur_total2 = b.build_int_add(o_len2, e_len2, "cur_total2")?;
        let new_total2 = b.build_int_add(cur_total2, n_err, "new_total2")?;
        let over_e = b.build_int_compare(IntPredicate::UGT, new_total2, max_limit, "over_e")?;
        let err_append_ok = block("err_append_ok");
        b.build_store(fail_code_slot, self.constant(OVER_LIMIT))?;
        b.build_store(should_kill_slot, self.constant(1))?;
        b.build_conditional_branch(over_e, abort_kill, err_append_ok)?;

        b.position_at_end(err_append_ok);
        b.build_store(should_kill_slot, int.const_zero())?;
        let app_e = self
            .call(
                b,
                buf_append,
                &[
                    err_buf_slot.into(),
                    err_len_slot.into(),
                    err_cap_slot.into(),
                    chunk_slot.into(),
                    n_err.into(),
                ],
                "app_e",
            )?
            .into_int_value();
        let app_e_ok = b.build_int_compare(IntPredicate::EQ, app_e, int.const_zero(), "ae_ok")?;
        b.build_store(fail_code_slot, app_e)?;
        b.build_conditional_branch(app_e_ok, poll_loop, abort_kill)?;

        b.position_at_end(err_nonpos);
        let err_zero = b.build_int_compare(IntPredicate::EQ, n_err, size.const_zero(), "ez")?;
        b.build_conditional_branch(err_zero, err_eof, err_err)?;

        b.position_at_end(err_eof);
        self.call_void(b, self.close, &[err_r.into()])?;
        b.build_store(err_open_slot, int.const_zero())?;
        b.build_unconditional_branch(poll_loop)?;

        b.position_at_end(err_err);
        let ee = self.errno_value(b)?;
        let e_retry = b.build_or(
            b.build_int_compare(IntPredicate::EQ, ee, self.constant(libc::EINTR), "ee1")?,
            b.build_or(
                b.build_int_compare(IntPredicate::EQ, ee, self.constant(libc::EAGAIN), "ee2")?,
                b.build_int_compare(
                    IntPredicate::EQ,
                    ee,
                    self.constant(libc::EWOULDBLOCK),
                    "ee3",
                )?,
                "ee_blk",
            )?,
            "e_retry",
        )?;
        let ee_code = self.classify(b, ee)?;
        b.build_store(fail_code_slot, ee_code)?;
        b.build_conditional_branch(e_retry, poll_loop, abort_kill)?;

        // 异常中止：关闭仍打开的读端，超限时先 SIGKILL，然后 waitpid 回收僵尸进程。
        b.position_at_end(abort_kill);
        let oo_end = b.build_load(int, out_open_slot, "oo_end")?.into_int_value();
        let eo_end = b.build_load(int, err_open_slot, "eo_end")?.into_int_value();
        let close_out_b = block("close_out_abort");
        let after_out_b = block("after_out_abort");
        let close_err_b = block("close_err_abort");
        let after_err_b = block("after_err_abort");
        let do_kill_b = block("do_kill_abort");
        b.build_conditional_branch(
            b.build_int_compare(IntPredicate::NE, oo_end, int.const_zero(), "oo_c")?,
            close_out_b,
            after_out_b,
        )?;
        b.position_at_end(close_out_b);
        self.call_void(b, self.close, &[out_r.into()])?;
        b.build_unconditional_branch(after_out_b)?;
        b.position_at_end(after_out_b);
        b.build_conditional_branch(
            b.build_int_compare(IntPredicate::NE, eo_end, int.const_zero(), "eo_c")?,
            close_err_b,
            after_err_b,
        )?;
        b.position_at_end(close_err_b);
        self.call_void(b, self.close, &[err_r.into()])?;
        b.build_unconditional_branch(after_err_b)?;
        b.position_at_end(after_err_b);
        let sk = b.build_load(int, should_kill_slot, "sk")?.into_int_value();
        b.build_conditional_branch(
            b.build_int_compare(IntPredicate::NE, sk, int.const_zero(), "sk_ne")?,
            do_kill_b,
            abort_wait,
        )?;
        b.position_at_end(do_kill_b);
        let pid_k = b.build_load(int, pid_slot, "pid_k")?.into_int_value();
        self.call(
            b,
            kill,
            &[pid_k.into(), self.constant(libc::SIGKILL).into()],
            "killed",
        )?;
        b.build_unconditional_branch(abort_wait)?;

        b.position_at_end(abort_wait);
        let pid_aw = b.build_load(int, pid_slot, "pid_aw")?.into_int_value();
        let w_aw = self
            .call(
                b,
                waitpid,
                &[pid_aw.into(), status_slot.into(), int.const_zero().into()],
                "w_aw",
            )?
            .into_int_value();
        let w_aw_neg =
            b.build_int_compare(IntPredicate::SLT, w_aw, int.const_zero(), "w_aw_neg")?;
        let aw_retry_b = block("aw_retry_check");
        b.build_conditional_branch(w_aw_neg, aw_retry_b, abort_done)?;
        b.position_at_end(aw_retry_b);
        let aw_eintr = b.build_int_compare(
            IntPredicate::EQ,
            self.errno_value(b)?,
            self.constant(libc::EINTR),
            "aw_eintr",
        )?;
        b.build_conditional_branch(aw_eintr, abort_wait, abort_done)?;

        b.position_at_end(abort_done);
        let ob_free = b
            .build_load(pointer, out_buf_slot, "ob_free")?
            .into_pointer_value();
        let eb_free = b
            .build_load(pointer, err_buf_slot, "eb_free")?
            .into_pointer_value();
        self.call_void(b, self.free, &[ob_free.into()])?;
        self.call_void(b, self.free, &[eb_free.into()])?;
        let fc = b.build_load(int, fail_code_slot, "fc")?.into_int_value();
        self.return_status(b, fc)?;

        // 正常结束：waitpid 回收并打包结果句柄。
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
        let wneg = b.build_int_compare(IntPredicate::SLT, waited, int.const_zero(), "wneg")?;
        b.build_conditional_branch(wneg, wait_err, pack_result)?;

        b.position_at_end(wait_err);
        let we = self.errno_value(b)?;
        let weintr =
            b.build_int_compare(IntPredicate::EQ, we, self.constant(libc::EINTR), "weintr")?;
        let wcode = self.classify(b, we)?;
        b.build_store(fail_code_slot, wcode)?;
        b.build_conditional_branch(weintr, wait_loop, abort_done)?;

        b.position_at_end(pack_result);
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

        let final_out_len = b
            .build_load(size, out_len_slot, "final_out_len")?
            .into_int_value();
        let final_err_len = b
            .build_load(size, err_len_slot, "final_err_len")?
            .into_int_value();
        let payload_len = b.build_int_add(final_out_len, final_err_len, "payload_len")?;
        let total_len = b.build_int_add(payload_len, size.const_int(12, false), "total_len")?;
        let packed_out = self
            .call(b, self.malloc, &[total_len.into()], "packed_out")?
            .into_pointer_value();
        b.build_store(fail_code_slot, self.constant(ALLOCATION_FAILED))?;
        b.build_conditional_branch(
            b.build_is_null(packed_out, "packed_out_null")?,
            abort_done,
            pack_alloc_ok,
        )?;

        b.position_at_end(pack_alloc_ok);
        self.store_i32_le(b, packed_out, 0, final_code)?;
        self.store_i32_le(
            b,
            packed_out,
            4,
            b.build_int_truncate(final_out_len, int, "out_len_i32")?,
        )?;
        self.store_i32_le(
            b,
            packed_out,
            8,
            b.build_int_truncate(final_err_len, int, "err_len_i32")?,
        )?;
        let ob_src = b
            .build_load(pointer, out_buf_slot, "ob_src")?
            .into_pointer_value();
        let eb_src = b
            .build_load(pointer, err_buf_slot, "eb_src")?
            .into_pointer_value();
        let out_dest = unsafe {
            b.build_in_bounds_gep(i8, packed_out, &[size.const_int(12, false)], "out_dest")?
        };
        let copy_err_b = block("copy_err_payload");
        let finish_b = block("finish_output");
        let copy_out_b = block("copy_out_payload");
        b.build_conditional_branch(
            b.build_int_compare(
                IntPredicate::NE,
                final_out_len,
                size.const_zero(),
                "has_out",
            )?,
            copy_out_b,
            copy_err_b,
        )?;
        b.position_at_end(copy_out_b);
        self.call(
            b,
            self.memcpy,
            &[out_dest.into(), ob_src.into(), final_out_len.into()],
            "copy_out",
        )?;
        b.build_unconditional_branch(copy_err_b)?;
        b.position_at_end(copy_err_b);
        let err_dest =
            unsafe { b.build_in_bounds_gep(i8, out_dest, &[final_out_len], "err_dest")? };
        let copy_err_do = block("copy_err_do");
        b.build_conditional_branch(
            b.build_int_compare(
                IntPredicate::NE,
                final_err_len,
                size.const_zero(),
                "has_err",
            )?,
            copy_err_do,
            finish_b,
        )?;
        b.position_at_end(copy_err_do);
        self.call(
            b,
            self.memcpy,
            &[err_dest.into(), eb_src.into(), final_err_len.into()],
            "copy_err",
        )?;
        b.build_unconditional_branch(finish_b)?;
        b.position_at_end(finish_b);
        self.call_void(b, self.free, &[ob_src.into()])?;
        self.call_void(b, self.free, &[eb_src.into()])?;
        self.return_buffer_handle(b, function, packed_out, total_len)?;

        b.position_at_end(bad_input);
        self.return_status(b, self.constant(OTHER))?;
        b.position_at_end(oom);
        self.return_status(b, self.constant(ALLOCATION_FAILED))?;
        Ok(function)
    }
}
