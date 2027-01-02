//! SYS-PROC 第 3 步：支持子进程可选 `cwd` 与 `env` 的 `posix_spawnp` 原语。
//!
//! 两个原语共用紧凑的 `packed` 字节缓冲布局（保持原语形参 `<= 2`）：
//! - `[0..4)`：`i32` LE `argc`（`>= 1`）
//! - `[4..8)`：`i32` LE `has_cwd`（`0` 继承当前工作目录，`1` 使用紧随 args 的 1 个 NUL 结尾路径）
//! - `[8..12)`：`i32` LE `envc`（`-1` 继承当前进程 `environ`，`>= 0` 使用显式 `envc` 个 `"KEY=VALUE\0"`）
//! - `[12..)`：连续 NUL 结尾 C 字符串：`argc` 个 argv、可选 1 个 cwd、可选 `envc` 个 env。
//!
//! 工作目录切换通过 `posix_spawn_file_actions_addchdir_np` 完成（macOS 10.15+、Linux glibc 2.29+），
//! 当前进程自身不调用 `chdir` 或 `setenv`。

use super::*;

const FILE_ACTIONS_BYTES: u64 = 128;
const CHUNK_BYTES: u64 = 4096;
const POLLFD_ALIGN: u32 = std::mem::align_of::<libc::pollfd>() as u32;
const NFDS_BITS: u32 = (std::mem::size_of::<libc::nfds_t>() * 8) as u32;

impl<'ctx> Natives<'ctx> {
    /// 读取小端 `i32`：`buf[offset..offset + 4)`。
    fn load_i32_le(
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

    fn current_environ(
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
        self.call(b, fa_init, &[fa_slot.into()], "fa_init")?;
        b.build_conditional_branch(need_cwd, add_chdir, call_spawn)?;

        b.position_at_end(add_chdir);
        let cwd_arr = b
            .build_load(pointer, cwd_arr_slot, "cwd_arr")?
            .into_pointer_value();
        let cwd_ptr = b
            .build_load(pointer, cwd_arr, "cwd_ptr")?
            .into_pointer_value();
        self.call(b, fa_chdir, &[fa_slot.into(), cwd_ptr.into()], "fa_chdir")?;
        b.build_unconditional_branch(call_spawn)?;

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

    /// `i64 koven.system.process_output_with(ptr packed, i64 packed_length, i32 max_bytes)`
    pub(super) fn define_process_output_with(
        &self,
        llvm: &LlvmModule<'ctx>,
        unpack_cstrs: FunctionValue<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long, size, pointer) = (self.int, self.long, self.size, self.pointer);
        let i8 = self.context.i8_type();
        let i16 = self.context.i16_type();
        let buf_append = llvm
            .get_function("koven.system.buf_append")
            .ok_or_else(|| LlvmAdapterError::Build("buf_append helper not defined".into()))?;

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
            "koven.system.process_output_with",
            long.fn_type(&[pointer.into(), size.into(), int.into()], false),
        );
        let packed = function
            .get_nth_param(0)
            .expect("packed")
            .into_pointer_value();
        let packed_len = function
            .get_nth_param(1)
            .expect("packed_len")
            .into_int_value();
        let max_bytes = function
            .get_nth_param(2)
            .expect("max_bytes")
            .into_int_value();

        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let parse_header = block("parse_header");
        let unpack_args = block("unpack_args");
        let cwd_branch = block("cwd_branch");
        let do_unpack_cwd = block("do_unpack_cwd");
        let check_env = block("check_env");
        let unpack_env = block("unpack_env");
        let make_pipes = block("make_pipes");
        let make_err_pipe = block("make_err_pipe");
        let pipe_out_failed = block("pipe_out_failed");
        let pipe_err_failed = block("pipe_err_failed");
        let do_spawn = block("do_spawn");
        let add_chdir = block("add_chdir");
        let call_spawn = block("call_spawn");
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
        let free_ptrs_fail = block("free_ptrs_fail");
        let bad_input = block("bad_input");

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
        let argv_slot = b.build_alloca(pointer, "argv_slot")?;
        let cwd_arr_slot = b.build_alloca(pointer, "cwd_arr_slot")?;
        let env_arr_slot = b.build_alloca(pointer, "env_arr_slot")?;
        let offset_slot = b.build_alloca(size, "offset_slot")?;
        let fail_code_slot = b.build_alloca(int, "fail_code")?;
        let should_kill_slot = b.build_alloca(int, "should_kill")?;

        for slot in [
            out_buf_slot,
            err_buf_slot,
            argv_slot,
            cwd_arr_slot,
            env_arr_slot,
        ] {
            b.build_store(slot, pointer.const_null())?;
        }
        for slot in [out_len_slot, out_cap_slot, err_len_slot, err_cap_slot] {
            b.build_store(slot, size.const_zero())?;
        }
        b.build_store(should_kill_slot, int.const_zero())?;

        let hdr_ok = b.build_int_compare(
            IntPredicate::UGE,
            packed_len,
            size.const_int(12, false),
            "hdr_ok",
        )?;
        let max_ok =
            b.build_int_compare(IntPredicate::SGE, max_bytes, int.const_zero(), "max_ok")?;
        b.build_conditional_branch(
            b.build_and(hdr_ok, max_ok, "hm_ok")?,
            parse_header,
            bad_input,
        )?;

        b.position_at_end(parse_header);
        let max_limit = b.build_int_z_extend(max_bytes, size, "max_limit")?;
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
        b.build_conditional_branch(meta_ok, unpack_args, bad_input)?;

        b.position_at_end(unpack_args);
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
        let off1_ok = b.build_int_compare(IntPredicate::SGE, off1, long.const_zero(), "off1_ok")?;
        b.build_store(
            fail_code_slot,
            b.build_int_truncate(off1, int, "off1_code")?,
        )?;
        b.build_store(offset_slot, off1)?;
        b.build_conditional_branch(off1_ok, cwd_branch, free_ptrs_fail)?;

        b.position_at_end(cwd_branch);
        let need_cwd =
            b.build_int_compare(IntPredicate::NE, has_cwd, int.const_zero(), "need_cwd")?;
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
        let off2_ok = b.build_int_compare(IntPredicate::SGE, off2, long.const_zero(), "off2_ok")?;
        b.build_store(
            fail_code_slot,
            b.build_int_truncate(off2, int, "off2_code")?,
        )?;
        b.build_store(offset_slot, off2)?;
        b.build_conditional_branch(off2_ok, check_env, free_ptrs_fail)?;

        b.position_at_end(check_env);
        let need_env =
            b.build_int_compare(IntPredicate::SGE, envc, int.const_zero(), "need_env")?;
        b.build_conditional_branch(need_env, unpack_env, make_pipes)?;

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
        let off3_ok = b.build_int_compare(IntPredicate::SGE, off3, long.const_zero(), "off3_ok")?;
        b.build_store(
            fail_code_slot,
            b.build_int_truncate(off3, int, "off3_code")?,
        )?;
        b.build_conditional_branch(off3_ok, make_pipes, free_ptrs_fail)?;

        b.position_at_end(make_pipes);
        let p_out = self
            .call(b, pipe, &[out_fds.into()], "pipe_out")?
            .into_int_value();
        let p_out_ok =
            b.build_int_compare(IntPredicate::EQ, p_out, int.const_zero(), "p_out_ok")?;
        b.build_conditional_branch(p_out_ok, make_err_pipe, pipe_out_failed)?;

        b.position_at_end(pipe_out_failed);
        b.build_store(fail_code_slot, self.classify(b, self.errno_value(b)?)?)?;
        b.build_unconditional_branch(free_ptrs_fail)?;

        b.position_at_end(make_err_pipe);
        let p_err = self
            .call(b, pipe, &[err_fds.into()], "pipe_err")?
            .into_int_value();
        let p_err_ok =
            b.build_int_compare(IntPredicate::EQ, p_err, int.const_zero(), "p_err_ok")?;
        b.build_conditional_branch(p_err_ok, do_spawn, pipe_err_failed)?;

        b.position_at_end(pipe_err_failed);
        b.build_store(fail_code_slot, self.classify(b, self.errno_value(b)?)?)?;
        let out_r0 = b.build_load(int, out_fds, "out_r0")?.into_int_value();
        let out_w0_ptr = unsafe {
            b.build_in_bounds_gep(int, out_fds, &[int.const_int(1, false)], "out_w0_ptr")?
        };
        let out_w0 = b.build_load(int, out_w0_ptr, "out_w0")?.into_int_value();
        self.call_void(b, self.close, &[out_r0.into()])?;
        self.call_void(b, self.close, &[out_w0.into()])?;
        b.build_unconditional_branch(free_ptrs_fail)?;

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
        b.build_conditional_branch(need_cwd, add_chdir, call_spawn)?;

        b.position_at_end(add_chdir);
        let cwd_arr = b
            .build_load(pointer, cwd_arr_slot, "cwd_arr")?
            .into_pointer_value();
        let cwd_ptr = b
            .build_load(pointer, cwd_arr, "cwd_ptr")?
            .into_pointer_value();
        self.call(b, fa_chdir, &[fa_slot.into(), cwd_ptr.into()], "fa_chdir")?;
        b.build_unconditional_branch(call_spawn)?;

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
        self.call_void(b, self.close, &[out_w.into()])?;
        self.call_void(b, self.close, &[err_w.into()])?;
        for slot in [argv_slot, cwd_arr_slot, env_arr_slot] {
            let p = b.build_load(pointer, slot, "p_free")?.into_pointer_value();
            self.call_void(b, self.free, &[p.into()])?;
            b.build_store(slot, pointer.const_null())?;
        }
        let spawn_ok =
            b.build_int_compare(IntPredicate::EQ, spawn_rc, int.const_zero(), "spawn_ok")?;
        b.build_conditional_branch(spawn_ok, setup_poll, spawn_failed)?;

        b.position_at_end(spawn_failed);
        self.call_void(b, self.close, &[out_r.into()])?;
        self.call_void(b, self.close, &[err_r.into()])?;
        let spawn_status = self.classify(b, spawn_rc)?;
        self.return_status(b, spawn_status)?;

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
        b.build_store(fail_code_slot, self.classify(b, perrno)?)?;
        b.build_conditional_branch(peintr, poll_loop, abort_kill)?;

        b.position_at_end(check_out);
        let out_rev = read_revents(0)?;
        let do_out = b.build_and(
            b.build_int_compare(IntPredicate::NE, out_open, int.const_zero(), "oo2")?,
            b.build_int_compare(IntPredicate::NE, out_rev, i16.const_zero(), "or")?,
            "do_out",
        )?;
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
        b.build_conditional_branch(
            b.build_int_compare(IntPredicate::SGT, n_out, size.const_zero(), "op")?,
            out_got,
            out_nonpos,
        )?;

        b.position_at_end(out_got);
        let o_len = b.build_load(size, out_len_slot, "o_len")?.into_int_value();
        let e_len = b.build_load(size, err_len_slot, "e_len")?.into_int_value();
        let new_total = b.build_int_add(b.build_int_add(o_len, e_len, "ct")?, n_out, "nt")?;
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
        b.build_store(fail_code_slot, app_o)?;
        b.build_conditional_branch(
            b.build_int_compare(IntPredicate::EQ, app_o, int.const_zero(), "ao_ok")?,
            check_err,
            abort_kill,
        )?;

        b.position_at_end(out_nonpos);
        b.build_conditional_branch(
            b.build_int_compare(IntPredicate::EQ, n_out, size.const_zero(), "oz")?,
            out_eof,
            out_err,
        )?;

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
        b.build_store(fail_code_slot, self.classify(b, oe)?)?;
        b.build_conditional_branch(o_retry, check_err, abort_kill)?;

        b.position_at_end(check_err);
        let err_rev = read_revents(1)?;
        let do_err = b.build_and(
            b.build_int_compare(IntPredicate::NE, err_open, int.const_zero(), "eo2")?,
            b.build_int_compare(IntPredicate::NE, err_rev, i16.const_zero(), "er")?,
            "do_err",
        )?;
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
        b.build_conditional_branch(
            b.build_int_compare(IntPredicate::SGT, n_err, size.const_zero(), "ep")?,
            err_got,
            err_nonpos,
        )?;

        b.position_at_end(err_got);
        let o_len2 = b.build_load(size, out_len_slot, "o_len2")?.into_int_value();
        let e_len2 = b.build_load(size, err_len_slot, "e_len2")?.into_int_value();
        let new_total2 = b.build_int_add(b.build_int_add(o_len2, e_len2, "ct2")?, n_err, "nt2")?;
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
        b.build_store(fail_code_slot, app_e)?;
        b.build_conditional_branch(
            b.build_int_compare(IntPredicate::EQ, app_e, int.const_zero(), "ae_ok")?,
            poll_loop,
            abort_kill,
        )?;

        b.position_at_end(err_nonpos);
        b.build_conditional_branch(
            b.build_int_compare(IntPredicate::EQ, n_err, size.const_zero(), "ez")?,
            err_eof,
            err_err,
        )?;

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
        b.build_store(fail_code_slot, self.classify(b, ee)?)?;
        b.build_conditional_branch(e_retry, poll_loop, abort_kill)?;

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
        let aw_retry_b = block("aw_retry_check");
        b.build_conditional_branch(
            b.build_int_compare(IntPredicate::SLT, w_aw, int.const_zero(), "w_aw_neg")?,
            aw_retry_b,
            abort_done,
        )?;
        b.position_at_end(aw_retry_b);
        b.build_conditional_branch(
            b.build_int_compare(
                IntPredicate::EQ,
                self.errno_value(b)?,
                self.constant(libc::EINTR),
                "aw_eintr",
            )?,
            abort_wait,
            abort_done,
        )?;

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
        b.build_conditional_branch(
            b.build_int_compare(IntPredicate::SLT, waited, int.const_zero(), "wneg")?,
            wait_err,
            pack_result,
        )?;

        b.position_at_end(wait_err);
        let we = self.errno_value(b)?;
        b.build_store(fail_code_slot, self.classify(b, we)?)?;
        b.build_conditional_branch(
            b.build_int_compare(IntPredicate::EQ, we, self.constant(libc::EINTR), "weintr")?,
            wait_loop,
            abort_done,
        )?;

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
        let total_len = b.build_int_add(
            b.build_int_add(final_out_len, final_err_len, "payload_len")?,
            size.const_int(12, false),
            "total_len",
        )?;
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
        let copy_out_b = block("copy_out_payload");
        let copy_err_b = block("copy_err_payload");
        let copy_err_do = block("copy_err_do");
        let finish_b = block("finish_output");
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

        b.position_at_end(free_ptrs_fail);
        for slot in [argv_slot, cwd_arr_slot, env_arr_slot] {
            let p = b.build_load(pointer, slot, "p_free")?.into_pointer_value();
            self.call_void(b, self.free, &[p.into()])?;
        }
        let fc2 = b.build_load(int, fail_code_slot, "fc2")?.into_int_value();
        self.return_status(b, fc2)?;

        b.position_at_end(bad_input);
        self.return_status(b, self.constant(OTHER))?;
        Ok(function)
    }
}
