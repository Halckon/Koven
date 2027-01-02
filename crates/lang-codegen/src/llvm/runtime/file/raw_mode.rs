//! SYS-TERM 第 2 步：作用域原始模式（`termios` 保存、进入 `cfmakeraw` 与恢复）。
//!
//! - `i64 koven.stream.raw_enter(i32 fd)`：分配 `size_of::<libc::termios>()` 字节的堆缓冲保存原状态，
//!   调用 `tcgetattr(fd, saved)`、`memcpy` 到栈缓冲、`cfmakeraw(&raw)`、`tcsetattr(fd, TCSANOW, &raw)`。
//!   成功返回正句柄（`saved` 指针）；非终端（`ENOTTY`/`EINVAL`/`EOPNOTSUPP`/`ENODEV`）返回 `-10`
//!   （Koven 侧映射为 `InvalidInput`）；其余失败返回 `classify(errno)`；分配失败返回 [`ALLOCATION_FAILED`]。
//! - `i32 koven.stream.raw_restore(i32 fd, i64 saved)`：用 `tcsetattr(fd, TCSANOW, saved)` 恢复并
//!   `free(saved)`。成功返回 0，失败返回 `classify(errno)`。

use super::*;

const TERMIOS_BYTES: u64 = std::mem::size_of::<libc::termios>() as u64;
const TERMIOS_ALIGN: u32 = std::mem::align_of::<libc::termios>() as u32;
const NOT_TERMINAL: i32 = -10;

impl<'ctx> Natives<'ctx> {
    pub(super) fn define_stream_raw_enter(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long, size, pointer) = (self.int, self.long, self.size, self.pointer);
        let void = self.context.void_type();
        let tcgetattr = declare(
            llvm,
            "tcgetattr",
            int.fn_type(&[int.into(), pointer.into()], false),
        )?;
        let cfmakeraw = declare(llvm, "cfmakeraw", void.fn_type(&[pointer.into()], false))?;
        let tcsetattr = declare(
            llvm,
            "tcsetattr",
            int.fn_type(&[int.into(), int.into(), pointer.into()], false),
        )?;
        let function = self.function(
            llvm,
            "koven.stream.raw_enter",
            long.fn_type(&[int.into()], false),
        );
        let descriptor = function.get_nth_param(0).expect("fd").into_int_value();

        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let oom = block("oom");
        let do_get = block("do_get");
        let get_failed = block("get_failed");
        let not_tty = block("not_tty");
        let other_get_err = block("other_get_err");
        let enter_raw = block("enter_raw");
        let set_failed = block("set_failed");
        let ok = block("ok");

        b.position_at_end(entry);
        let raw_slot = b.build_array_alloca(
            self.context.i8_type(),
            size.const_int(TERMIOS_BYTES, false),
            "raw_termios",
        )?;
        raw_slot
            .as_instruction()
            .expect("alloca is an instruction")
            .set_alignment(TERMIOS_ALIGN)
            .map_err(|error| LlvmAdapterError::Build(error.to_string()))?;
        let saved = self
            .call(
                b,
                self.malloc,
                &[size.const_int(TERMIOS_BYTES, false).into()],
                "saved_termios",
            )?
            .into_pointer_value();
        b.build_conditional_branch(b.build_is_null(saved, "saved_null")?, oom, do_get)?;

        b.position_at_end(oom);
        self.return_status(b, self.constant(ALLOCATION_FAILED))?;

        b.position_at_end(do_get);
        let get_rc = self
            .call(
                b,
                tcgetattr,
                &[descriptor.into(), saved.into()],
                "tcgetattr",
            )?
            .into_int_value();
        let get_err =
            b.build_int_compare(IntPredicate::SLT, get_rc, int.const_zero(), "get_err")?;
        b.build_conditional_branch(get_err, get_failed, enter_raw)?;

        b.position_at_end(get_failed);
        let errno = self.errno_value(b)?;
        self.call_void(b, self.free, &[saved.into()])?;
        let is_enotty = b.build_int_compare(
            IntPredicate::EQ,
            errno,
            self.constant(libc::ENOTTY),
            "enotty",
        )?;
        let is_einval = b.build_int_compare(
            IntPredicate::EQ,
            errno,
            self.constant(libc::EINVAL),
            "einval",
        )?;
        let is_eopnotsupp = b.build_int_compare(
            IntPredicate::EQ,
            errno,
            self.constant(libc::EOPNOTSUPP),
            "eopnotsupp",
        )?;
        let is_enodev = b.build_int_compare(
            IntPredicate::EQ,
            errno,
            self.constant(libc::ENODEV),
            "enodev",
        )?;
        let is_non_tty = b.build_or(
            b.build_or(is_enotty, is_einval, "non_tty_1")?,
            b.build_or(is_eopnotsupp, is_enodev, "non_tty_2")?,
            "is_non_tty",
        )?;
        b.build_conditional_branch(is_non_tty, not_tty, other_get_err)?;

        b.position_at_end(not_tty);
        self.return_status(b, self.constant(NOT_TERMINAL))?;

        b.position_at_end(other_get_err);
        let status = self.classify(b, errno)?;
        self.return_status(b, status)?;

        b.position_at_end(enter_raw);
        self.call(
            b,
            self.memcpy,
            &[
                raw_slot.into(),
                saved.into(),
                size.const_int(TERMIOS_BYTES, false).into(),
            ],
            "copy_termios",
        )?;
        self.call_void(b, cfmakeraw, &[raw_slot.into()])?;
        let set_rc = self
            .call(
                b,
                tcsetattr,
                &[
                    descriptor.into(),
                    self.constant(libc::TCSANOW).into(),
                    raw_slot.into(),
                ],
                "tcsetattr_raw",
            )?
            .into_int_value();
        let set_err =
            b.build_int_compare(IntPredicate::SLT, set_rc, int.const_zero(), "set_err")?;
        b.build_conditional_branch(set_err, set_failed, ok)?;

        b.position_at_end(set_failed);
        let set_status = self.classify(b, self.errno_value(b)?)?;
        self.call_void(b, self.free, &[saved.into()])?;
        self.return_status(b, set_status)?;

        b.position_at_end(ok);
        let token = b.build_ptr_to_int(saved, long, "saved_token")?;
        b.build_return(Some(&token))?;
        Ok(function)
    }

    pub(super) fn define_stream_raw_restore(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long, pointer) = (self.int, self.long, self.pointer);
        let tcsetattr = declare(
            llvm,
            "tcsetattr",
            int.fn_type(&[int.into(), int.into(), pointer.into()], false),
        )?;
        let function = self.function(
            llvm,
            "koven.stream.raw_restore",
            int.fn_type(&[int.into(), long.into()], false),
        );
        let descriptor = function.get_nth_param(0).expect("fd").into_int_value();
        let token = function.get_nth_param(1).expect("saved").into_int_value();

        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let noop = block("noop");
        let restore = block("restore");
        let failed = block("failed");
        let ok = block("ok");

        b.position_at_end(entry);
        let valid = b.build_int_compare(IntPredicate::SGT, token, long.const_zero(), "valid")?;
        b.build_conditional_branch(valid, restore, noop)?;

        b.position_at_end(noop);
        b.build_return(Some(&int.const_zero()))?;

        b.position_at_end(restore);
        let saved = b.build_int_to_ptr(token, pointer, "saved_ptr")?;
        let rc = self
            .call(
                b,
                tcsetattr,
                &[
                    descriptor.into(),
                    self.constant(libc::TCSANOW).into(),
                    saved.into(),
                ],
                "tcsetattr_restore",
            )?
            .into_int_value();
        let is_err = b.build_int_compare(IntPredicate::SLT, rc, int.const_zero(), "is_err")?;
        b.build_conditional_branch(is_err, failed, ok)?;

        b.position_at_end(failed);
        let status = self.classify(b, self.errno_value(b)?)?;
        self.call_void(b, self.free, &[saved.into()])?;
        b.build_return(Some(&status))?;

        b.position_at_end(ok);
        self.call_void(b, self.free, &[saved.into()])?;
        b.build_return(Some(&int.const_zero()))?;
        Ok(function)
    }
}
