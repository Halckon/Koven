//! SYS-TERM 第 2 步：作用域原始模式（`termios` 保存、进入 `cfmakeraw` 与恢复）。
//!
//! 原始模式是终端的进程级状态，这里按进程计数：嵌套或其他线程同时进入的作用域共用同一次切换。
//! 状态由 [`spin_lock`](super::spin_lock) 锁 [`RAW_LOCK`] 保护，都是 internal 全局：
//! 深度 [`RAW_DEPTH`]、静态保存区 [`RAW_SAVED`]（进程内从不释放）与登记标志 [`RAW_ACTIVE`]
//! （1 表示 [`RAW_SAVED`] 持有应在进程结束前写回的设置）。
//!
//! - `i64 koven.stream.raw_enter(i32 fd)`：持锁；深度为 0 时（登记为空才）`tcgetattr` 到保存区并
//!   以 release 写登记，再 `cfmakeraw`、`tcsetattr(TCSANOW)`，成功后深度为 1；深度非 0 时只加一。
//!   成功返回正句柄 1；非终端（`ENOTTY`/`EINVAL`/`EOPNOTSUPP`/`ENODEV`）返回 `-10`（Koven 侧映射为
//!   `InvalidInput`）；其余失败返回 `classify(errno)`，深度不变。
//! - `i32 koven.stream.raw_restore(i32 fd, i64 token)`：持锁；深度大于 1 时只减一；最后一层
//!   `tcsetattr(TCSANOW, 保存区)`，成功后才清除登记，失败保留登记（进程结束前仍会重试写回），
//!   深度都归零。成功返回 0，失败返回 `classify(errno)`。
//! - `void koven.stream.raw_emergency_restore()`：进程结束前调用（`exitProcess` 的 `_exit` 之前、
//!   abort 报告写出之前）。持锁把一次性的终止标志 [`RAW_FINAL`] 置 1；首次置位时登记非空就
//!   `tcsetattr(0, TCSANOW, 保存区)`，然后释放锁。此后 `raw_enter` 持锁看到终止标志即返回失败、
//!   不切换终端，`raw_restore` 不再写回（终端已恢复），所以进程结束前对终端的最后一次变更是这次
//!   写回；锁只在几个宿主调用期间持有，后续 abort 报告照常取锁、排队并结束进程。
//!
//! 锁内只有宿主终端调用、没有 Koven 代码，持锁期间不会发生 abort 或 `exitProcess`。线程模块的
//! abort（有报告与无报告）都先取 abort 轮次再调用紧急写回，取锁顺序一致。
//! 标准库只对 fd 0 使用这些 helper，紧急写回固定针对 fd 0。

use inkwell::{AtomicOrdering, values::PointerValue};

use super::*;

const TERMIOS_BYTES: u64 = std::mem::size_of::<libc::termios>() as u64;
const TERMIOS_ALIGN: u32 = std::mem::align_of::<libc::termios>() as u32;
const NOT_TERMINAL: i32 = -10;
const RAW_LOCK: &str = "koven.stream.raw_lock";
const RAW_DEPTH: &str = "koven.stream.raw_depth";
const RAW_ACTIVE: &str = "koven.stream.raw_active";
const RAW_SAVED: &str = "koven.stream.raw_saved";
const RAW_FINAL: &str = "koven.stream.raw_final";
/// 进程已开始结束：不再切换终端。Koven 侧按 Other 处理。
const TERMINATING: i32 = -5;
/// 进程结束前恢复终端的 helper；abort 报告在文件 runtime 之前定义，先按此名声明。
pub(crate) const RAW_EMERGENCY_RESTORE: &str = "koven.stream.raw_emergency_restore";

impl<'ctx> Natives<'ctx> {
    /// 取得或创建静态保存区 [`RAW_SAVED`]。
    fn raw_saved(&self, llvm: &LlvmModule<'ctx>) -> PointerValue<'ctx> {
        if let Some(global) = llvm.get_global(RAW_SAVED) {
            return global.as_pointer_value();
        }
        let ty = self.context.i8_type().array_type(TERMIOS_BYTES as u32);
        let global = llvm.add_global(ty, None, RAW_SAVED);
        global.set_linkage(Linkage::Internal);
        global.set_initializer(&ty.const_zero());
        global.set_alignment(TERMIOS_ALIGN);
        global.as_pointer_value()
    }

    fn tcsetattr(&self, llvm: &LlvmModule<'ctx>) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, pointer) = (self.int, self.pointer);
        declare(
            llvm,
            "tcsetattr",
            int.fn_type(&[int.into(), int.into(), pointer.into()], false),
        )
    }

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
        let tcsetattr = self.tcsetattr(llvm)?;
        let (lock, unlock) = self.define_spin_lock(llvm, RAW_LOCK)?;
        let depth = self.zeroed_i32_global(llvm, RAW_DEPTH);
        let active = self.zeroed_i32_global(llvm, RAW_ACTIVE);
        let terminating = self.zeroed_i32_global(llvm, RAW_FINAL);
        let saved = self.raw_saved(llvm);
        let function = self.function(
            llvm,
            "koven.stream.raw_enter",
            long.fn_type(&[int.into()], false),
        );
        let descriptor = function.get_nth_param(0).expect("fd").into_int_value();

        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let nested = block("nested");
        let first = block("first");
        let do_get = block("do_get");
        let get_failed = block("get_failed");
        let not_tty = block("not_tty");
        let other_get_err = block("other_get_err");
        let publish = block("publish");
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
        b.build_call(lock, &[], "")?;
        let finished = b
            .build_load(int, terminating, "terminating")?
            .into_int_value();
        let live = block("live");
        let refused = block("refused");
        b.build_conditional_branch(
            b.build_int_compare(IntPredicate::NE, finished, int.const_zero(), "ending")?,
            refused,
            live,
        )?;

        // 进程已开始结束：不再切换终端。
        b.position_at_end(refused);
        b.build_call(unlock, &[], "")?;
        self.return_status(b, self.constant(TERMINATING))?;

        b.position_at_end(live);
        let levels = b.build_load(int, depth, "depth")?.into_int_value();
        let inside = b.build_int_compare(IntPredicate::SGT, levels, int.const_zero(), "inside")?;
        b.build_conditional_branch(inside, nested, first)?;

        // 终端已处于原始模式：只记一层。
        b.position_at_end(nested);
        let deeper = b.build_int_add(levels, int.const_int(1, false), "deeper")?;
        b.build_store(depth, deeper)?;
        b.build_call(unlock, &[], "")?;
        b.build_return(Some(&long.const_int(1, false)))?;

        // 最外层：登记为空才读取当前设置；上次写回失败时沿用保存区里的原始设置。
        b.position_at_end(first);
        let registered = b.build_load(int, active, "registered")?.into_int_value();
        let pending =
            b.build_int_compare(IntPredicate::NE, registered, int.const_zero(), "pending")?;
        b.build_conditional_branch(pending, enter_raw, do_get)?;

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
        b.build_conditional_branch(get_err, get_failed, publish)?;

        b.position_at_end(get_failed);
        let errno = self.errno_value(b)?;
        b.build_call(unlock, &[], "")?;
        let is = |code: i32, name: &str| {
            b.build_int_compare(IntPredicate::EQ, errno, self.constant(code), name)
        };
        let is_non_tty = b.build_or(
            b.build_or(
                is(libc::ENOTTY, "enotty")?,
                is(libc::EINVAL, "einval")?,
                "non_tty_1",
            )?,
            b.build_or(
                is(libc::EOPNOTSUPP, "eopnotsupp")?,
                is(libc::ENODEV, "enodev")?,
                "non_tty_2",
            )?,
            "is_non_tty",
        )?;
        b.build_conditional_branch(is_non_tty, not_tty, other_get_err)?;

        b.position_at_end(not_tty);
        self.return_status(b, self.constant(NOT_TERMINAL))?;

        b.position_at_end(other_get_err);
        let status = self.classify(b, errno)?;
        self.return_status(b, status)?;

        // 先登记再切换：切换前后任何时刻结束进程都写回原始设置。
        b.position_at_end(publish);
        self.atomic_store_i32(b, active, int.const_int(1, false), AtomicOrdering::Release)?;
        b.build_unconditional_branch(enter_raw)?;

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

        // 切换失败：深度仍为 0；登记保留，进程结束前写回同一份原始设置无害。
        b.position_at_end(set_failed);
        let set_status = self.classify(b, self.errno_value(b)?)?;
        b.build_call(unlock, &[], "")?;
        self.return_status(b, set_status)?;

        b.position_at_end(ok);
        b.build_store(depth, int.const_int(1, false))?;
        b.build_call(unlock, &[], "")?;
        b.build_return(Some(&long.const_int(1, false)))?;
        Ok(function)
    }

    pub(super) fn define_stream_raw_restore(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long) = (self.int, self.long);
        let tcsetattr = self.tcsetattr(llvm)?;
        let (lock, unlock) = self.define_spin_lock(llvm, RAW_LOCK)?;
        let depth = self.zeroed_i32_global(llvm, RAW_DEPTH);
        let active = self.zeroed_i32_global(llvm, RAW_ACTIVE);
        let terminating = self.zeroed_i32_global(llvm, RAW_FINAL);
        let saved = self.raw_saved(llvm);
        let function = self.function(
            llvm,
            "koven.stream.raw_restore",
            int.fn_type(&[int.into(), long.into()], false),
        );
        let descriptor = function.get_nth_param(0).expect("fd").into_int_value();
        let token = function.get_nth_param(1).expect("token").into_int_value();

        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let noop = block("noop");
        let locked = block("locked");
        let not_outer = block("not_outer");
        let leave_one = block("leave_one");
        let unbalanced = block("unbalanced");
        let last = block("last");
        let failed = block("failed");
        let ok = block("ok");

        b.position_at_end(entry);
        let valid = b.build_int_compare(IntPredicate::SGT, token, long.const_zero(), "valid")?;
        b.build_conditional_branch(valid, locked, noop)?;

        b.position_at_end(noop);
        b.build_return(Some(&int.const_zero()))?;

        b.position_at_end(locked);
        b.build_call(lock, &[], "")?;
        let finished = b
            .build_load(int, terminating, "terminating")?
            .into_int_value();
        let live = block("live");
        b.build_conditional_branch(
            b.build_int_compare(IntPredicate::NE, finished, int.const_zero(), "ending")?,
            unbalanced,
            live,
        )?;

        // 进程已开始结束时终端已写回，这里不再写（`unbalanced` 只释放锁并返回 0）。
        b.position_at_end(live);
        let levels = b.build_load(int, depth, "depth")?.into_int_value();
        let one = int.const_int(1, false);
        let outer = b.build_int_compare(IntPredicate::SGT, levels, one, "outer_scopes")?;
        b.build_conditional_branch(outer, leave_one, not_outer)?;
        b.position_at_end(not_outer);
        let is_last = b.build_int_compare(IntPredicate::EQ, levels, one, "last")?;
        b.build_conditional_branch(is_last, last, unbalanced)?;

        // 还有其他作用域：终端保持原始模式。
        b.position_at_end(leave_one);
        let shallower = b.build_int_sub(levels, one, "shallower")?;
        b.build_store(depth, shallower)?;
        b.build_call(unlock, &[], "")?;
        b.build_return(Some(&int.const_zero()))?;

        // 深度为 0 时不写回（标准库的配对调用不会走到这里）。
        b.position_at_end(unbalanced);
        b.build_call(unlock, &[], "")?;
        b.build_return(Some(&int.const_zero()))?;

        b.position_at_end(last);
        b.build_store(depth, int.const_zero())?;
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

        // 写回失败：保留登记，进程结束前仍尝试写回。
        b.position_at_end(failed);
        let status = self.classify(b, self.errno_value(b)?)?;
        b.build_call(unlock, &[], "")?;
        b.build_return(Some(&status))?;

        // 写回成功后才清除登记。
        b.position_at_end(ok);
        self.atomic_store_i32(b, active, int.const_zero(), AtomicOrdering::Release)?;
        b.build_call(unlock, &[], "")?;
        b.build_return(Some(&int.const_zero()))?;
        Ok(function)
    }

    /// `void koven.stream.raw_emergency_restore()`：进程即将结束时持锁置一次性终止标志，首次置位时
    /// 写回登记的原始设置，然后释放锁；不报告失败。abort 报告可能已先声明同名函数，此处补上函数体。
    pub(super) fn define_stream_raw_emergency_restore(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let int = self.int;
        let void = self.context.void_type();
        let tcsetattr = self.tcsetattr(llvm)?;
        let (lock, unlock) = self.define_spin_lock(llvm, RAW_LOCK)?;
        let active = self.zeroed_i32_global(llvm, RAW_ACTIVE);
        let terminating = self.zeroed_i32_global(llvm, RAW_FINAL);
        let saved = self.raw_saved(llvm);
        let function = llvm.get_function(RAW_EMERGENCY_RESTORE).unwrap_or_else(|| {
            llvm.add_function(
                RAW_EMERGENCY_RESTORE,
                void.fn_type(&[], false),
                Some(Linkage::Internal),
            )
        });
        if function.get_first_basic_block().is_some() {
            return Ok(function);
        }
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let first = block("first");
        let restore = block("restore");
        let done = block("done");
        b.position_at_end(entry);
        b.build_call(lock, &[], "")?;
        let finished = b
            .build_load(int, terminating, "terminating")?
            .into_int_value();
        b.build_conditional_branch(
            b.build_int_compare(IntPredicate::NE, finished, int.const_zero(), "already")?,
            done,
            first,
        )?;

        // 第一次：置终止标志，此后锁内不再有人切换终端。
        b.position_at_end(first);
        b.build_store(terminating, int.const_int(1, false))?;
        let registered = self.atomic_load_i32(b, active, AtomicOrdering::Acquire, "registered")?;
        let cooked =
            b.build_int_compare(IntPredicate::EQ, registered, int.const_zero(), "cooked")?;
        b.build_conditional_branch(cooked, done, restore)?;

        b.position_at_end(restore);
        self.call(
            b,
            tcsetattr,
            &[
                int.const_zero().into(),
                self.constant(libc::TCSANOW).into(),
                saved.into(),
            ],
            "tcsetattr_emergency",
        )?;
        b.build_unconditional_branch(done)?;

        b.position_at_end(done);
        b.build_call(unlock, &[], "")?;
        b.build_return(None)?;
        Ok(function)
    }
}
