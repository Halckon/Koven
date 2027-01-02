//! SYS-PROC 第 3 步：`process_output_with`（带可选 `cwd` / `env` 的双管道有界输出捕获）。

use super::process_pipes::{CHUNK_BYTES, FILE_ACTIONS_BYTES, NFDS_BITS, POLLFD_ALIGN};
use super::*;

impl<'ctx> Natives<'ctx> {
    /// `i64 koven.system.process_output_with(ptr packed, i64 packed_length, i32 max_bytes)`
    pub(super) fn define_process_output_with(
        &self,
        llvm: &LlvmModule<'ctx>,
        unpack_cstrs: FunctionValue<'ctx>,
        buf_append: FunctionValue<'ctx>,
        lift_pipe_fds: FunctionValue<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long, size, pointer) = (self.int, self.long, self.size, self.pointer);
        let i8 = self.context.i8_type();
        let i16 = self.context.i16_type();

        let pipe = declare(llvm, "pipe", int.fn_type(&[pointer.into()], false))?;
        let fcntl = declare(llvm, "fcntl", int.fn_type(&[int.into(), int.into()], true))?;
        let nfds = if NFDS_BITS == 64 { self.long } else { int };
        let poll = declare(
            llvm,
            "poll",
            int.fn_type(&[pointer.into(), nfds.into(), int.into()], false),
        )?;
        let kill = declare(llvm, "kill", int.fn_type(&[int.into(), int.into()], false))?;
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
        let lift_pipes = block("lift_pipes");
        let do_spawn = block("do_spawn");
        let add_chdir = block("add_chdir");
        let fa_fail_destroy = block("fa_fail_destroy");
        let close_all_pipes_fail = block("close_all_pipes_fail");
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
        let pipe_fds = b.build_array_alloca(int, int.const_int(4, false), "pipe_fds")?;
        // SAFETY: pipe_fds has 4 i32 slots: [out_r, out_w, err_r, err_w].
        let err_fds =
            unsafe { b.build_in_bounds_gep(int, pipe_fds, &[int.const_int(2, false)], "err_fds")? };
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
            .call(b, pipe, &[pipe_fds.into()], "pipe_out")?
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
        b.build_conditional_branch(p_err_ok, lift_pipes, pipe_err_failed)?;

        b.position_at_end(pipe_err_failed);
        b.build_store(fail_code_slot, self.classify(b, self.errno_value(b)?)?)?;
        let out_r0 = b.build_load(int, pipe_fds, "out_r0")?.into_int_value();
        let out_w0_ptr = unsafe {
            b.build_in_bounds_gep(int, pipe_fds, &[int.const_int(1, false)], "out_w0_ptr")?
        };
        let out_w0 = b.build_load(int, out_w0_ptr, "out_w0")?.into_int_value();
        self.call_void(b, self.close, &[out_r0.into()])?;
        self.call_void(b, self.close, &[out_w0.into()])?;
        b.build_unconditional_branch(free_ptrs_fail)?;

        // P1: 把所有 < 3 的管道 fd 规范到 >= 3，避免 dup2/close 误关重定向后的标准流。
        b.position_at_end(lift_pipes);
        let lift_rc = self
            .call(b, lift_pipe_fds, &[pipe_fds.into()], "lift_rc")?
            .into_int_value();
        b.build_store(fail_code_slot, lift_rc)?;
        b.build_conditional_branch(
            b.build_int_compare(IntPredicate::EQ, lift_rc, int.const_zero(), "lift_ok")?,
            do_spawn,
            close_all_pipes_fail,
        )?;

        b.position_at_end(do_spawn);
        let load_fd = |index: u64, name: &str| -> Result<IntValue<'ctx>, LlvmAdapterError> {
            let ptr = unsafe {
                b.build_in_bounds_gep(int, pipe_fds, &[int.const_int(index, false)], "fd_p")?
            };
            Ok(b.build_load(int, ptr, name)?.into_int_value())
        };
        let out_r = load_fd(0, "out_r")?;
        let out_w = load_fd(1, "out_w")?;
        let err_r = load_fd(2, "err_r")?;
        let err_w = load_fd(3, "err_w")?;

        self.setup_pipe_file_actions(
            llvm,
            b,
            function,
            fa_slot,
            [out_r, out_w, err_r, err_w],
            fail_code_slot,
            close_all_pipes_fail,
            fa_fail_destroy,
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
            fail_code_slot,
            fa_fail_destroy,
            "chdir_ok",
        )?;
        b.build_unconditional_branch(call_spawn)?;

        b.position_at_end(fa_fail_destroy);
        self.call(b, fa_destroy, &[fa_slot.into()], "fa_destroy_err")?;
        b.build_unconditional_branch(close_all_pipes_fail)?;

        b.position_at_end(close_all_pipes_fail);
        for i in 0..4u64 {
            let ptr = unsafe {
                b.build_in_bounds_gep(int, pipe_fds, &[int.const_int(i, false)], "cp_ptr")?
            };
            let fd = b.build_load(int, ptr, "cp_fd")?.into_int_value();
            self.call_void(b, self.close, &[fd.into()])?;
        }
        b.build_unconditional_branch(free_ptrs_fail)?;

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
