//! SYS-PROC 共享底层辅助：小端写入、输出缓冲追加、管道 fd 提升（`>= 3`）与 `file_actions` 返回码检查。

use super::*;

/// 每次 `read` 使用的栈上临时缓冲字节数。
pub(super) const CHUNK_BYTES: u64 = 4096;
/// 可扩容输出缓冲的初始字节数（不超过 `max_bytes + 1`）。
pub(super) const INITIAL_CAPTURE_BYTES: u64 = 256;
/// `posix_spawn_file_actions_t` 在 macOS (8B) 与 Linux (80B) 上的安全上界。
pub(super) const FILE_ACTIONS_BYTES: u64 = 128;
pub(super) const POLLFD_ALIGN: u32 = std::mem::align_of::<libc::pollfd>() as u32;
pub(super) const NFDS_BITS: u32 = (std::mem::size_of::<libc::nfds_t>() * 8) as u32;
/// macOS 建管道与启动子进程共用的锁（见 [`Natives::define_cloexec_pipe`]）。
#[cfg(not(target_os = "linux"))]
const SPAWN_LOCK: &str = "koven.system.spawn_lock";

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

    /// 检查 `posix_spawn_file_actions_*` 返回值（POSIX 返回 `0` 或正 `errno`）。
    /// 非零时将分类码写入 `fail_code_slot` 并跳转至 `fail_block`，否则落入新建后继块。
    pub(super) fn check_fa_rc(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        rc: IntValue<'ctx>,
        fail_code_slot: PointerValue<'ctx>,
        fail_block: BasicBlock<'ctx>,
        next_name: &str,
    ) -> Result<(), LlvmAdapterError> {
        let ok = b.build_int_compare(IntPredicate::EQ, rc, self.int.const_zero(), "fa_ok")?;
        let fail_store = self.context.append_basic_block(function, "fa_fail_store");
        let next = self.context.append_basic_block(function, next_name);
        b.build_conditional_branch(ok, next, fail_store)?;
        b.position_at_end(fail_store);
        b.build_store(fail_code_slot, self.classify(b, rc)?)?;
        b.build_unconditional_branch(fail_block)?;
        b.position_at_end(next);
        Ok(())
    }

    /// 内部辅助：`i32 koven.system.cloexec_pipe(ptr fds)`，返回值与 errno 同 `pipe`。
    ///
    /// 两端都带 close-on-exec：另一线程同时启动的子进程不会继承本次捕获的管道端，否则那个子进程
    /// 持有写端时读端等不到 EOF。Linux 用 `pipe2(O_CLOEXEC)` 原子设置。macOS 没有 `pipe2`：
    /// 持 [`SPAWN_LOCK`] 建管道并 `fcntl(F_SETFD, FD_CLOEXEC)`，Koven 的每次启动也持同一把锁
    /// （见 [`Self::define_spawnp`]），所以不会有 Koven 子进程落在两步之间；`fcntl` 失败时关闭两端、
    /// 保留其 errno 并返回 -1。写端经 `posix_spawn_file_actions_adddup2` 放到子进程的 1／2 时，
    /// `dup2` 得到的新描述符不带该标志，子进程照常继承。
    pub(super) fn define_cloexec_pipe(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        const NAME: &str = "koven.system.cloexec_pipe";
        if let Some(function) = llvm.get_function(NAME) {
            return Ok(function);
        }
        let (int, pointer) = (self.int, self.pointer);
        let function = self.function(llvm, NAME, int.fn_type(&[pointer.into()], false));
        let fds = function.get_nth_param(0).expect("fds").into_pointer_value();
        let b = &self.context.create_builder();
        b.position_at_end(self.context.append_basic_block(function, "entry"));
        #[cfg(target_os = "linux")]
        {
            let pipe2 = declare(
                llvm,
                "pipe2",
                int.fn_type(&[pointer.into(), int.into()], false),
            )?;
            let rc = self
                .call(
                    b,
                    pipe2,
                    &[fds.into(), self.constant(libc::O_CLOEXEC).into()],
                    "pipe2",
                )?
                .into_int_value();
            b.build_return(Some(&rc))?;
        }
        #[cfg(not(target_os = "linux"))]
        {
            let pipe = declare(llvm, "pipe", int.fn_type(&[pointer.into()], false))?;
            let fcntl = declare(llvm, "fcntl", int.fn_type(&[int.into(), int.into()], true))?;
            let (lock, unlock) = self.define_spin_lock(llvm, SPAWN_LOCK)?;
            b.build_call(lock, &[], "")?;
            let rc = self.call(b, pipe, &[fds.into()], "pipe")?.into_int_value();
            let made = self.context.append_basic_block(function, "made");
            let failed = self.context.append_basic_block(function, "failed");
            b.build_conditional_branch(
                b.build_int_compare(IntPredicate::EQ, rc, int.const_zero(), "pipe_ok")?,
                made,
                failed,
            )?;
            b.position_at_end(failed);
            b.build_call(unlock, &[], "")?;
            b.build_return(Some(&rc))?;

            b.position_at_end(made);
            let end = |index: u64| -> Result<IntValue<'ctx>, LlvmAdapterError> {
                // SAFETY: the caller passes at least two i32 slots.
                let slot = unsafe {
                    b.build_in_bounds_gep(int, fds, &[int.const_int(index, false)], "pipe_end")?
                };
                Ok(b.build_load(int, slot, "pipe_fd")?.into_int_value())
            };
            let (read_end, write_end) = (end(0)?, end(1)?);
            let mut next = made;
            let cleanup = self.context.append_basic_block(function, "cloexec_failed");
            for (index, fd) in [read_end, write_end].into_iter().enumerate() {
                b.position_at_end(next);
                let set = self
                    .call(
                        b,
                        fcntl,
                        &[
                            fd.into(),
                            self.constant(libc::F_SETFD).into(),
                            self.constant(libc::FD_CLOEXEC).into(),
                        ],
                        "cloexec",
                    )?
                    .into_int_value();
                next = self
                    .context
                    .append_basic_block(function, &format!("cloexec_{index}_ok"));
                b.build_conditional_branch(
                    b.build_int_compare(IntPredicate::SLT, set, int.const_zero(), "cloexec_err")?,
                    cleanup,
                    next,
                )?;
            }
            b.position_at_end(next);
            b.build_call(unlock, &[], "")?;
            b.build_return(Some(&int.const_zero()))?;

            // 设置失败：关闭两端，把 fcntl 的 errno 留给调用者。
            b.position_at_end(cleanup);
            let errno = self.errno_value(b)?;
            self.call_void(b, self.close, &[read_end.into()])?;
            self.call_void(b, self.close, &[write_end.into()])?;
            let address = self
                .call(b, self.errno, &[], "errno_address")?
                .into_pointer_value();
            b.build_store(address, errno)?;
            b.build_call(unlock, &[], "")?;
            b.build_return(Some(&self.constant(-1)))?;
        }
        Ok(function)
    }

    /// 内部辅助：`i32 koven.system.spawnp(...)`，参数与返回值同 `posix_spawnp`。
    /// macOS 上持 [`SPAWN_LOCK`] 启动，与 [`Self::define_cloexec_pipe`] 的两步互斥；Linux 直接转调。
    pub(super) fn define_spawnp(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        const NAME: &str = "koven.system.spawnp";
        if let Some(function) = llvm.get_function(NAME) {
            return Ok(function);
        }
        let (int, pointer) = (self.int, self.pointer);
        let ty = int.fn_type(&[pointer.into(); 6], false);
        let posix_spawnp = declare(llvm, "posix_spawnp", ty)?;
        let function = self.function(llvm, NAME, ty);
        let b = &self.context.create_builder();
        b.position_at_end(self.context.append_basic_block(function, "entry"));
        let arguments: Vec<BasicMetadataValueEnum<'ctx>> = function
            .get_param_iter()
            .map(|parameter| parameter.into())
            .collect();
        #[cfg(not(target_os = "linux"))]
        let (lock, unlock) = self.define_spin_lock(llvm, SPAWN_LOCK)?;
        #[cfg(not(target_os = "linux"))]
        b.build_call(lock, &[], "")?;
        let rc = self
            .call(b, posix_spawnp, &arguments, "spawn_rc")?
            .into_int_value();
        #[cfg(not(target_os = "linux"))]
        b.build_call(unlock, &[], "")?;
        b.build_return(Some(&rc))?;
        Ok(function)
    }

    /// 内部辅助：`i32 koven.system.buf_append(ptr buf_slot, ptr len_slot, ptr cap_slot, ptr chunk, i64 n)`。
    /// 成功返回 0，分配失败返回 `ALLOCATION_FAILED`。
    pub(super) fn define_buf_append(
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

    /// 内部辅助：`i32 koven.system.lift_pipe_fds(ptr fds)`。
    ///
    /// 当调用进程的标准流（0/1/2）已关闭时，`pipe()` 可能返回 0/1/2。
    /// 若直接执行 `dup2(out_w, 1)` / `dup2(err_w, 2)` 再 `close(fd)`，会误关刚重定向的标准流或覆盖另一管道端。
    /// 本函数把 `fds[0..4]` 中所有 `< 3` 的描述符通过 `fcntl(fd, F_DUPFD_CLOEXEC, 3)` 规范到 `>= 3`，
    /// 然后在统一收尾阶段关闭被替换的原始 `< 3` 描述符。
    /// 成功返回 `0`；失败返回负分类码，且 `fds[0..4]` 仍恰好持有 4 个待调用方关闭的有效描述符。
    pub(super) fn define_lift_pipe_fds(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, pointer) = (self.int, self.pointer);
        let fcntl = declare(llvm, "fcntl", int.fn_type(&[int.into(), int.into()], true))?;
        let function = self.function(
            llvm,
            "koven.system.lift_pipe_fds",
            int.fn_type(&[pointer.into()], false),
        );
        let fds = function.get_nth_param(0).expect("fds").into_pointer_value();

        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let loop_head = block("loop_head");
        let loop_body = block("loop_body");
        let do_dup = block("do_dup");
        let dup_ok = block("dup_ok");
        let dup_fail = block("dup_fail");
        let loop_next = block("loop_next");
        let close_loop = block("close_loop");
        let close_body = block("close_body");
        let do_close = block("do_close");
        let close_next = block("close_next");
        let done = block("done");

        b.position_at_end(entry);
        let idx_slot = b.build_alloca(int, "idx")?;
        let rc_slot = b.build_alloca(int, "rc")?;
        let orig_fds = b.build_array_alloca(int, int.const_int(4, false), "orig_fds")?;
        for i in 0..4u64 {
            // SAFETY: orig_fds has 4 i32 slots.
            let slot = unsafe {
                b.build_in_bounds_gep(int, orig_fds, &[int.const_int(i, false)], "orig_init")?
            };
            b.build_store(slot, self.constant(-1))?;
        }
        b.build_store(idx_slot, int.const_zero())?;
        b.build_store(rc_slot, int.const_zero())?;
        b.build_unconditional_branch(loop_head)?;

        b.position_at_end(loop_head);
        let i = b.build_load(int, idx_slot, "i")?.into_int_value();
        let more = b.build_int_compare(IntPredicate::ULT, i, int.const_int(4, false), "more")?;
        b.build_conditional_branch(more, loop_body, close_loop)?;

        b.position_at_end(loop_body);
        // SAFETY: i < 4 and caller passes a 4-element i32 array.
        let fd_ptr = unsafe { b.build_in_bounds_gep(int, fds, &[i], "fd_ptr")? };
        let fd = b.build_load(int, fd_ptr, "fd")?.into_int_value();
        let is_low = b.build_int_compare(IntPredicate::SLT, fd, self.constant(3), "is_low")?;
        b.build_conditional_branch(is_low, do_dup, loop_next)?;

        b.position_at_end(do_dup);
        let new_fd = self
            .call(
                b,
                fcntl,
                &[
                    fd.into(),
                    self.constant(libc::F_DUPFD_CLOEXEC).into(),
                    self.constant(3).into(),
                ],
                "new_fd",
            )?
            .into_int_value();
        let ok = b.build_int_compare(IntPredicate::SGE, new_fd, self.constant(3), "dup_ok_cmp")?;
        b.build_conditional_branch(ok, dup_ok, dup_fail)?;

        b.position_at_end(dup_ok);
        // SAFETY: i < 4.
        let orig_ptr = unsafe { b.build_in_bounds_gep(int, orig_fds, &[i], "orig_ptr")? };
        b.build_store(orig_ptr, fd)?;
        b.build_store(fd_ptr, new_fd)?;
        b.build_unconditional_branch(loop_next)?;

        b.position_at_end(dup_fail);
        let err = self.classify(b, self.errno_value(b)?)?;
        b.build_store(rc_slot, err)?;
        b.build_store(idx_slot, int.const_zero())?;
        b.build_unconditional_branch(close_loop)?;

        b.position_at_end(loop_next);
        let next_i = b.build_int_add(i, int.const_int(1, false), "next_i")?;
        b.build_store(idx_slot, next_i)?;
        b.build_unconditional_branch(loop_head)?;

        b.position_at_end(close_loop);
        let ci = b.build_phi(int, "ci")?;
        ci.add_incoming(&[
            (&int.const_zero(), loop_head),
            (&int.const_zero(), dup_fail),
        ]);
        let ci_val = ci.as_basic_value().into_int_value();
        let c_more =
            b.build_int_compare(IntPredicate::ULT, ci_val, int.const_int(4, false), "cm")?;
        b.build_conditional_branch(c_more, close_body, done)?;

        b.position_at_end(close_body);
        // SAFETY: ci_val < 4.
        let orig_c_ptr = unsafe { b.build_in_bounds_gep(int, orig_fds, &[ci_val], "orig_c_ptr")? };
        let orig_c = b.build_load(int, orig_c_ptr, "orig_c")?.into_int_value();
        let has_orig = b.build_int_compare(IntPredicate::SGE, orig_c, int.const_zero(), "ho")?;
        b.build_conditional_branch(has_orig, do_close, close_next)?;

        b.position_at_end(do_close);
        self.call_void(b, self.close, &[orig_c.into()])?;
        b.build_unconditional_branch(close_next)?;

        b.position_at_end(close_next);
        let next_ci = b.build_int_add(ci_val, int.const_int(1, false), "next_ci")?;
        ci.add_incoming(&[(&next_ci, close_next)]);
        b.build_unconditional_branch(close_loop)?;

        b.position_at_end(done);
        let rc = b.build_load(int, rc_slot, "ret_rc")?.into_int_value();
        b.build_return(Some(&rc))?;
        Ok(function)
    }

    /// 初始化 `file_actions` 并添加 stdout/stderr 的 `dup2` 与 4 个管道 fd 的 `close` 动作。
    /// 任一步骤返回非零 `errno` 时写入 `fail_code_slot` 并跳转至对应失败块：
    /// - `fa_init` 失败跳至 `init_fail_block`（不调用 `fa_destroy`）
    /// - `adddup2` / `addclose` 失败跳至 `destroy_fail_block`（先 `fa_destroy` 再释放资源）
    #[allow(clippy::too_many_arguments)]
    pub(super) fn setup_pipe_file_actions(
        &self,
        llvm: &LlvmModule<'ctx>,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        fa_slot: PointerValue<'ctx>,
        fds: [IntValue<'ctx>; 4],
        fail_code_slot: PointerValue<'ctx>,
        init_fail_block: BasicBlock<'ctx>,
        destroy_fail_block: BasicBlock<'ctx>,
    ) -> Result<(), LlvmAdapterError> {
        let memset = declare(
            llvm,
            "memset",
            self.pointer.fn_type(
                &[self.pointer.into(), self.int.into(), self.size.into()],
                false,
            ),
        )?;
        let fa_init = declare(
            llvm,
            "posix_spawn_file_actions_init",
            self.int.fn_type(&[self.pointer.into()], false),
        )?;
        let fa_dup2 = declare(
            llvm,
            "posix_spawn_file_actions_adddup2",
            self.int.fn_type(
                &[self.pointer.into(), self.int.into(), self.int.into()],
                false,
            ),
        )?;
        let fa_close = declare(
            llvm,
            "posix_spawn_file_actions_addclose",
            self.int
                .fn_type(&[self.pointer.into(), self.int.into()], false),
        )?;
        let [out_r, out_w, err_r, err_w] = fds;
        self.call(
            b,
            memset,
            &[
                fa_slot.into(),
                self.int.const_zero().into(),
                self.size.const_int(FILE_ACTIONS_BYTES, false).into(),
            ],
            "fa_zero",
        )?;
        let fa_init_rc = self
            .call(b, fa_init, &[fa_slot.into()], "fa_init")?
            .into_int_value();
        self.check_fa_rc(
            b,
            function,
            fa_init_rc,
            fail_code_slot,
            init_fail_block,
            "fa_inited",
        )?;
        let dup_out_rc = self
            .call(
                b,
                fa_dup2,
                &[fa_slot.into(), out_w.into(), self.constant(1).into()],
                "dup_out",
            )?
            .into_int_value();
        self.check_fa_rc(
            b,
            function,
            dup_out_rc,
            fail_code_slot,
            destroy_fail_block,
            "dup_out_ok",
        )?;
        let dup_err_rc = self
            .call(
                b,
                fa_dup2,
                &[fa_slot.into(), err_w.into(), self.constant(2).into()],
                "dup_err",
            )?
            .into_int_value();
        self.check_fa_rc(
            b,
            function,
            dup_err_rc,
            fail_code_slot,
            destroy_fail_block,
            "dup_err_ok",
        )?;
        for (i, fd) in [out_r, out_w, err_r, err_w].into_iter().enumerate() {
            let close_rc = self
                .call(b, fa_close, &[fa_slot.into(), fd.into()], "fa_close")?
                .into_int_value();
            self.check_fa_rc(
                b,
                function,
                close_rc,
                fail_code_slot,
                destroy_fail_block,
                &format!("fa_close_{i}_ok"),
            )?;
        }
        Ok(())
    }
}
