//! SYS-PROC 第 3 步：`process_status_with` 与共享的 `packed` 解包辅助。
//!
//! 两个 `*_with` 原语共用紧凑的 `packed` 字节缓冲布局（保持原语形参 `<= 2`）：
//! - `[0..4)`：`i32` LE `argc`（`>= 1`）
//! - `[4..8)`：`i32` LE `has_cwd`（`0` 继承当前工作目录，`1` 使用紧随 args 的 1 个 NUL 结尾路径）
//! - `[8..12)`：`i32` LE `envc`（`-1` 继承当前进程 `environ`，`>= 0` 使用显式 `envc` 个 `"KEY=VALUE\0"`）
//! - `[12..)`：连续 NUL 结尾 C 字符串：`argc` 个 argv、可选 1 个 cwd、可选 `envc` 个 env。
//!
//! 工作目录切换通过 `posix_spawn_file_actions_addchdir_np` 完成（macOS 10.15+、Linux glibc 2.29+），
//! 当前进程自身不调用 `chdir` 或 `setenv`。

use super::process_pipes::FILE_ACTIONS_BYTES;
use super::*;

impl<'ctx> Natives<'ctx> {
    /// 读取小端 `i32`：`buf[offset..offset + 4)`。
    pub(super) fn load_i32_le(
        &self,
        b: &Builder<'ctx>,
        buf: PointerValue<'ctx>,
        offset: u64,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        let i8 = self.context.i8_type();
        let mut acc = self.int.const_zero();
        for shift in 0..4u64 {
            // SAFETY: caller verified packed_length >= 12.
            let slot = unsafe {
                b.build_in_bounds_gep(
                    i8,
                    buf,
                    &[self.size.const_int(offset + shift, false)],
                    "le_ptr",
                )?
            };
            let byte = b.build_load(i8, slot, "le_b")?.into_int_value();
            let wide = b.build_int_z_extend(byte, self.int, "le_z")?;
            let part = if shift == 0 {
                wide
            } else {
                b.build_left_shift(wide, self.constant((shift * 8) as i32), "le_shl")?
            };
            acc = b.build_or(acc, part, "le_acc")?;
        }
        Ok(acc)
    }

    /// 内部辅助：从 `packed[start..packed_len)` 解包 `count` 个 NUL 结尾 C 字符串为 NULL 结尾指针数组。
    /// 成功返回下一字节偏移（`>= 0`），并写入 `*out_ptrs_slot`；失败返回 `OTHER` 或 `ALLOCATION_FAILED`。
    pub(super) fn define_unpack_cstrs(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, size, pointer) = (self.int, self.size, self.pointer);
        let i8 = self.context.i8_type();
        let function = self.function(
            llvm,
            "koven.system.unpack_cstrs",
            self.long.fn_type(
                &[
                    pointer.into(),
                    size.into(),
                    size.into(),
                    int.into(),
                    pointer.into(),
                ],
                false,
            ),
        );
        let packed = function
            .get_nth_param(0)
            .expect("packed")
            .into_pointer_value();
        let packed_len = function
            .get_nth_param(1)
            .expect("packed_len")
            .into_int_value();
        let start = function.get_nth_param(2).expect("start").into_int_value();
        let count = function.get_nth_param(3).expect("count").into_int_value();
        let out_slot = function
            .get_nth_param(4)
            .expect("out_slot")
            .into_pointer_value();

        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let alloc = block("alloc");
        let loop_head = block("loop_head");
        let store_ptr = block("store_ptr");
        let scan_check = block("scan_check");
        let scan_step = block("scan_step");
        let next_item = block("next_item");
        let done = block("done");
        let fail_free = block("fail_free");
        let bad = block("bad");
        let oom = block("oom");

        b.position_at_end(entry);
        let count_ok = b.build_int_compare(IntPredicate::SGE, count, int.const_zero(), "c_ok")?;
        b.build_conditional_branch(count_ok, alloc, bad)?;

        b.position_at_end(alloc);
        let count_sz = b.build_int_z_extend(count, size, "count_sz")?;
        let ptr_count = b.build_int_add(count_sz, size.const_int(1, false), "ptr_count")?;
        let ptr_bytes = b.build_int_mul(ptr_count, size.const_int(8, false), "ptr_bytes")?;
        let arr = self
            .call(b, self.malloc, &[ptr_bytes.into()], "ptrs")?
            .into_pointer_value();
        b.build_conditional_branch(b.build_is_null(arr, "ptrs_null")?, oom, loop_head)?;

        b.position_at_end(loop_head);
        let idx = b.build_phi(size, "idx")?;
        let off = b.build_phi(size, "off")?;
        idx.add_incoming(&[(&size.const_zero(), alloc)]);
        off.add_incoming(&[(&start, alloc)]);
        let idx_v = idx.as_basic_value().into_int_value();
        let off_v = off.as_basic_value().into_int_value();
        let more = b.build_int_compare(IntPredicate::ULT, idx_v, count_sz, "more")?;
        b.build_conditional_branch(more, store_ptr, done)?;

        b.position_at_end(store_ptr);
        let in_b = b.build_int_compare(IntPredicate::ULT, off_v, packed_len, "in_b")?;
        let do_store = block("do_store");
        b.build_conditional_branch(in_b, do_store, fail_free)?;

        b.position_at_end(do_store);
        // SAFETY: off_v < packed_len and idx_v < count_sz.
        let str_ptr = unsafe { b.build_in_bounds_gep(i8, packed, &[off_v], "str_ptr")? };
        let slot = unsafe { b.build_in_bounds_gep(pointer, arr, &[idx_v], "slot")? };
        b.build_store(slot, str_ptr)?;
        b.build_unconditional_branch(scan_check)?;

        b.position_at_end(scan_check);
        let cur = b.build_phi(size, "cur")?;
        cur.add_incoming(&[(&off_v, do_store)]);
        let cur_v = cur.as_basic_value().into_int_value();
        let cur_ok = b.build_int_compare(IntPredicate::ULT, cur_v, packed_len, "cur_ok")?;
        b.build_conditional_branch(cur_ok, scan_step, fail_free)?;

        b.position_at_end(scan_step);
        // SAFETY: cur_v < packed_len.
        let byte_ptr = unsafe { b.build_in_bounds_gep(i8, packed, &[cur_v], "bp")? };
        let byte_v = b.build_load(i8, byte_ptr, "bv")?.into_int_value();
        let is_nul = b.build_int_compare(IntPredicate::EQ, byte_v, i8.const_zero(), "is_nul")?;
        let next_pos = b.build_int_add(cur_v, size.const_int(1, false), "next_pos")?;
        cur.add_incoming(&[(&next_pos, scan_step)]);
        b.build_conditional_branch(is_nul, next_item, scan_check)?;

        b.position_at_end(next_item);
        let next_idx = b.build_int_add(idx_v, size.const_int(1, false), "next_idx")?;
        idx.add_incoming(&[(&next_idx, next_item)]);
        off.add_incoming(&[(&next_pos, next_item)]);
        b.build_unconditional_branch(loop_head)?;

        b.position_at_end(done);
        // SAFETY: count_sz == ptr_count - 1.
        let term_slot = unsafe { b.build_in_bounds_gep(pointer, arr, &[count_sz], "term_slot")? };
        b.build_store(term_slot, pointer.const_null())?;
        b.build_store(out_slot, arr)?;
        b.build_return(Some(&off_v))?;

        b.position_at_end(fail_free);
        self.call_void(b, self.free, &[arr.into()])?;
        b.build_unconditional_branch(bad)?;

        b.position_at_end(bad);
        self.return_status(b, self.constant(OTHER))?;
        b.position_at_end(oom);
        self.return_status(b, self.constant(ALLOCATION_FAILED))?;
        Ok(function)
    }

    pub(super) fn current_environ(
        &self,
        llvm: &LlvmModule<'ctx>,
        b: &Builder<'ctx>,
    ) -> Result<PointerValue<'ctx>, LlvmAdapterError> {
        #[cfg(target_os = "macos")]
        {
            let get_environ = declare(llvm, "_NSGetEnviron", self.pointer.fn_type(&[], false))?;
            let env_ptr_ptr = self
                .call(b, get_environ, &[], "environ_ptr_ptr")?
                .into_pointer_value();
            Ok(b.build_load(self.pointer, env_ptr_ptr, "parent_envp")?
                .into_pointer_value())
        }
        #[cfg(target_os = "linux")]
        {
            let environ_global = llvm
                .get_global("environ")
                .unwrap_or_else(|| llvm.add_global(self.pointer, None, "environ"));
            Ok(b.build_load(
                self.pointer,
                environ_global.as_pointer_value(),
                "parent_envp",
            )?
            .into_pointer_value())
        }
    }

    /// `i32 koven.system.process_status_with(ptr packed, i64 packed_length)`
    pub(super) fn define_process_status_with(
        &self,
        llvm: &LlvmModule<'ctx>,
        unpack_cstrs: FunctionValue<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, size, pointer) = (self.int, self.size, self.pointer);
        let i8 = self.context.i8_type();
        let memset = declare(
            llvm,
            "memset",
            pointer.fn_type(&[pointer.into(), int.into(), size.into()], false),
        )?;
        let fa_init = declare(
            llvm,
            "posix_spawn_file_actions_init",
            int.fn_type(&[pointer.into()], false),
        )?;
        let fa_chdir = declare(
            llvm,
            "posix_spawn_file_actions_addchdir_np",
            int.fn_type(&[pointer.into(), pointer.into()], false),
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

        let function = self.function(
            llvm,
            "koven.system.process_status_with",
            int.fn_type(&[pointer.into(), size.into()], false),
        );
        let packed = function
            .get_nth_param(0)
            .expect("packed")
            .into_pointer_value();
        let packed_len = function
            .get_nth_param(1)
            .expect("packed_len")
            .into_int_value();

        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let parse_header = block("parse_header");
        let unpack_cwd = block("unpack_cwd");
        let cwd_branch = block("cwd_branch");
        let check_env = block("check_env");
        let unpack_env = block("unpack_env");
        let do_spawn = block("do_spawn");
        let add_chdir = block("add_chdir");
        let fa_fail_destroy = block("fa_fail_destroy");
        let call_spawn = block("call_spawn");
        let spawn_failed = block("spawn_failed");
        let wait_loop = block("wait_loop");
        let wait_error = block("wait_error");
        let decode_status = block("decode_status");
        let cleanup_fail = block("cleanup_fail");
        let bad_input = block("bad_input");

        b.position_at_end(entry);
        let pid_slot = b.build_alloca(int, "pid")?;
        let status_slot = b.build_alloca(int, "wait_status")?;
        let argv_slot = b.build_alloca(pointer, "argv_slot")?;
        let cwd_arr_slot = b.build_alloca(pointer, "cwd_arr_slot")?;
        let env_arr_slot = b.build_alloca(pointer, "env_arr_slot")?;
        let offset_slot = b.build_alloca(size, "offset_slot")?;
        let fail_slot = b.build_alloca(int, "fail_slot")?;
        let fa_slot = b.build_array_alloca(
            i8,
            size.const_int(FILE_ACTIONS_BYTES, false),
            "file_actions",
        )?;
        b.build_store(argv_slot, pointer.const_null())?;
        b.build_store(cwd_arr_slot, pointer.const_null())?;
        b.build_store(env_arr_slot, pointer.const_null())?;
        let hdr_ok = b.build_int_compare(
            IntPredicate::UGE,
            packed_len,
            size.const_int(12, false),
            "hdr_ok",
        )?;
        b.build_conditional_branch(hdr_ok, parse_header, bad_input)?;

        b.position_at_end(parse_header);
        let argc = self.load_i32_le(b, packed, 0)?;
        let has_cwd = self.load_i32_le(b, packed, 4)?;
        let envc = self.load_i32_le(b, packed, 8)?;
        let argc_ok = b.build_int_compare(IntPredicate::SGT, argc, int.const_zero(), "argc_ok")?;
        let cwd_ok = b.build_or(
            b.build_int_compare(IntPredicate::EQ, has_cwd, int.const_zero(), "cwd0")?,
            b.build_int_compare(IntPredicate::EQ, has_cwd, self.constant(1), "cwd1")?,
            "cwd_ok",
        )?;
        let env_ok = b.build_int_compare(IntPredicate::SGE, envc, self.constant(-1), "env_ok")?;
        let meta_ok = b.build_and(argc_ok, b.build_and(cwd_ok, env_ok, "ce")?, "meta_ok")?;
        b.build_conditional_branch(meta_ok, unpack_cwd, bad_input)?;

        b.position_at_end(unpack_cwd);
        let off1 = self
            .call(
                b,
                unpack_cstrs,
                &[
                    packed.into(),
                    packed_len.into(),
                    size.const_int(12, false).into(),
                    argc.into(),
                    argv_slot.into(),
                ],
                "off1",
            )?
            .into_int_value();
        let off1_ok =
            b.build_int_compare(IntPredicate::SGE, off1, self.long.const_zero(), "off1_ok")?;
        b.build_store(fail_slot, b.build_int_truncate(off1, int, "off1_code")?)?;
        b.build_store(offset_slot, off1)?;
        b.build_conditional_branch(off1_ok, cwd_branch, cleanup_fail)?;

        b.position_at_end(cwd_branch);
        let need_cwd =
            b.build_int_compare(IntPredicate::NE, has_cwd, int.const_zero(), "need_cwd")?;
        let do_unpack_cwd = block("do_unpack_cwd");
        b.build_conditional_branch(need_cwd, do_unpack_cwd, check_env)?;

        b.position_at_end(do_unpack_cwd);
        let cur_off_c = b
            .build_load(size, offset_slot, "cur_off_c")?
            .into_int_value();
        let off2 = self
            .call(
                b,
                unpack_cstrs,
                &[
                    packed.into(),
                    packed_len.into(),
                    cur_off_c.into(),
                    self.constant(1).into(),
                    cwd_arr_slot.into(),
                ],
                "off2",
            )?
            .into_int_value();
        let off2_ok =
            b.build_int_compare(IntPredicate::SGE, off2, self.long.const_zero(), "off2_ok")?;
        b.build_store(fail_slot, b.build_int_truncate(off2, int, "off2_code")?)?;
        b.build_store(offset_slot, off2)?;
        b.build_conditional_branch(off2_ok, check_env, cleanup_fail)?;

        b.position_at_end(check_env);
        let need_env =
            b.build_int_compare(IntPredicate::SGE, envc, int.const_zero(), "need_env")?;
        b.build_conditional_branch(need_env, unpack_env, do_spawn)?;

        b.position_at_end(unpack_env);
        let cur_off_e = b
            .build_load(size, offset_slot, "cur_off_e")?
            .into_int_value();
        let off3 = self
            .call(
                b,
                unpack_cstrs,
                &[
                    packed.into(),
                    packed_len.into(),
                    cur_off_e.into(),
                    envc.into(),
                    env_arr_slot.into(),
                ],
                "off3",
            )?
            .into_int_value();
        let off3_ok =
            b.build_int_compare(IntPredicate::SGE, off3, self.long.const_zero(), "off3_ok")?;
        b.build_store(fail_slot, b.build_int_truncate(off3, int, "off3_code")?)?;
        b.build_conditional_branch(off3_ok, do_spawn, cleanup_fail)?;

        b.position_at_end(do_spawn);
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
        let fa_init_rc = self
            .call(b, fa_init, &[fa_slot.into()], "fa_init")?
            .into_int_value();
        self.check_fa_rc(
            b,
            function,
            fa_init_rc,
            fail_slot,
            cleanup_fail,
            "fa_inited",
        )?;
        b.build_conditional_branch(need_cwd, add_chdir, call_spawn)?;

        b.position_at_end(add_chdir);
        let cwd_arr = b
            .build_load(pointer, cwd_arr_slot, "cwd_arr")?
            .into_pointer_value();
        let cwd_ptr = b
            .build_load(pointer, cwd_arr, "cwd_ptr")?
            .into_pointer_value();
        let chdir_rc = self
            .call(b, fa_chdir, &[fa_slot.into(), cwd_ptr.into()], "fa_chdir")?
            .into_int_value();
        self.check_fa_rc(
            b,
            function,
            chdir_rc,
            fail_slot,
            fa_fail_destroy,
            "chdir_ok",
        )?;
        b.build_unconditional_branch(call_spawn)?;

        b.position_at_end(fa_fail_destroy);
        self.call(b, fa_destroy, &[fa_slot.into()], "fa_destroy_err")?;
        b.build_unconditional_branch(cleanup_fail)?;

        b.position_at_end(call_spawn);
        let argv = b
            .build_load(pointer, argv_slot, "argv")?
            .into_pointer_value();
        let program_ptr = b
            .build_load(pointer, argv, "program_ptr")?
            .into_pointer_value();
        let parent_env = self.current_environ(llvm, b)?;
        let custom_env = b
            .build_load(pointer, env_arr_slot, "custom_env")?
            .into_pointer_value();
        let envp = b
            .build_select(need_env, custom_env, parent_env, "envp")?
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
        let spawn_ok =
            b.build_int_compare(IntPredicate::EQ, spawn_rc, int.const_zero(), "spawn_ok")?;
        b.build_conditional_branch(spawn_ok, wait_loop, spawn_failed)?;

        b.position_at_end(spawn_failed);
        b.build_store(fail_slot, self.classify(b, spawn_rc)?)?;
        b.build_unconditional_branch(cleanup_fail)?;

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
        b.build_conditional_branch(wneg, wait_error, decode_status)?;

        b.position_at_end(wait_error);
        let errno = self.errno_value(b)?;
        let eintr = b.build_int_compare(
            IntPredicate::EQ,
            errno,
            self.constant(libc::EINTR),
            "w_eintr",
        )?;
        b.build_store(fail_slot, self.classify(b, errno)?)?;
        b.build_conditional_branch(eintr, wait_loop, cleanup_fail)?;

        b.position_at_end(decode_status);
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
        b.build_store(fail_slot, final_code)?;
        b.build_unconditional_branch(cleanup_fail)?;

        b.position_at_end(cleanup_fail);
        for slot in [argv_slot, cwd_arr_slot, env_arr_slot] {
            let p = b.build_load(pointer, slot, "p_free")?.into_pointer_value();
            self.call_void(b, self.free, &[p.into()])?;
        }
        let fc = b.build_load(int, fail_slot, "fc")?.into_int_value();
        b.build_return(Some(&fc))?;

        b.position_at_end(bad_input);
        b.build_return(Some(&self.constant(OTHER)))?;
        Ok(function)
    }
}
