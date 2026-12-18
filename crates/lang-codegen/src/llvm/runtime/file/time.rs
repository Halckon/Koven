//! L6b：`koven.time` 的宿主时钟与 sleep helper（Guide 13 时间与时长）。
//!
//! - `koven.time.monotonic_nanos(i32) -> i64`：读取 `CLOCK_MONOTONIC` 纳秒数。
//! - `koven.time.wall_nanos(i32) -> i64`：原子读取 `CLOCK_REALTIME` 自 Unix 纪元起的纳秒数。
//! - `koven.time.sleep_nanos(i64) -> i32`：非正时长立即返回；正时长基于 `CLOCK_MONOTONIC`
//!   截止时间循环调用 `nanosleep`，在 `EINTR` 或提前唤醒时继续睡足剩余单调时长。

use super::*;

#[allow(clippy::unnecessary_cast)]
const fn clock_id(id: libc::clockid_t) -> i32 {
    id as i32
}

const NANOS_PER_SECOND: i64 = 1_000_000_000;
/// `tv_sec` 在 `[-MAX_SAFE_SECONDS, MAX_SAFE_SECONDS - 1]` 范围内与 `0 <= tv_nsec < 1e9`
/// 合并为 `i64` 纳秒不会溢出（覆盖约 1677–2262 年，远超常规单调运行时间与当前墙钟）。
const MAX_SAFE_SECONDS: i64 = 9_223_372_036;

impl<'ctx> Natives<'ctx> {
    fn timespec_type(&self) -> inkwell::types::StructType<'ctx> {
        self.context
            .struct_type(&[self.long.into(), self.long.into()], false)
    }

    /// `i64 koven.time.monotonic_nanos(i32 unused)`
    pub(super) fn define_time_monotonic_nanos(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        self.define_clock_nanos(
            llvm,
            "koven.time.monotonic_nanos",
            clock_id(libc::CLOCK_MONOTONIC),
        )
    }

    /// `i64 koven.time.wall_nanos(i32 unused)`
    pub(super) fn define_time_wall_nanos(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        self.define_clock_nanos(
            llvm,
            "koven.time.wall_nanos",
            clock_id(libc::CLOCK_REALTIME),
        )
    }

    fn define_clock_nanos(
        &self,
        llvm: &LlvmModule<'ctx>,
        name: &str,
        clock_id: i32,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long, pointer) = (self.int, self.long, self.pointer);
        let void = self.context.void_type();
        let clock_gettime = declare(
            llvm,
            "clock_gettime",
            int.fn_type(&[int.into(), pointer.into()], false),
        )?;
        let abort = declare(llvm, "abort", void.fn_type(&[], false))?;
        let function = self.function(llvm, name, long.fn_type(&[int.into()], false));
        let b = &self.context.create_builder();
        let block = |label| self.context.append_basic_block(function, label);
        let entry = block("entry");
        let check_range = block("check_range");
        let compute = block("compute");
        let fail = block("fail");

        b.position_at_end(entry);
        let ts_ty = self.timespec_type();
        let ts = b.build_alloca(ts_ty, "ts")?;
        let status = self
            .call(
                b,
                clock_gettime,
                &[self.constant(clock_id).into(), ts.into()],
                "clock_status",
            )?
            .into_int_value();
        let ok = b.build_int_compare(IntPredicate::EQ, status, self.constant(0), "clock_ok")?;
        b.build_conditional_branch(ok, check_range, fail)?;

        b.position_at_end(check_range);
        let sec_ptr = b.build_struct_gep(ts_ty, ts, 0, "sec_ptr")?;
        let nsec_ptr = b.build_struct_gep(ts_ty, ts, 1, "nsec_ptr")?;
        let sec = b.build_load(long, sec_ptr, "sec")?.into_int_value();
        let nsec = b.build_load(long, nsec_ptr, "nsec")?.into_int_value();
        let too_high = b.build_int_compare(
            IntPredicate::SGE,
            sec,
            long.const_int(MAX_SAFE_SECONDS as u64, true),
            "too_high",
        )?;
        let too_low = b.build_int_compare(
            IntPredicate::SLT,
            sec,
            long.const_int((-MAX_SAFE_SECONDS) as u64, true),
            "too_low",
        )?;
        let out_of_range = b.build_or(too_high, too_low, "out_of_range")?;
        b.build_conditional_branch(out_of_range, fail, compute)?;

        b.position_at_end(compute);
        let scaled = b.build_int_mul(
            sec,
            long.const_int(NANOS_PER_SECOND as u64, true),
            "sec_nanos",
        )?;
        let total = b.build_int_add(scaled, nsec, "total_nanos")?;
        b.build_return(Some(&total))?;

        b.position_at_end(fail);
        b.build_call(abort, &[], "")?;
        b.build_unreachable()?;
        Ok(function)
    }

    /// `i32 koven.time.sleep_nanos(i64 nanos)`
    pub(super) fn define_time_sleep_nanos(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long, pointer) = (self.int, self.long, self.pointer);
        let void = self.context.void_type();
        let clock_gettime = declare(
            llvm,
            "clock_gettime",
            int.fn_type(&[int.into(), pointer.into()], false),
        )?;
        let nanosleep = declare(
            llvm,
            "nanosleep",
            int.fn_type(&[pointer.into(), pointer.into()], false),
        )?;
        let abort = declare(llvm, "abort", void.fn_type(&[], false))?;
        let function = self.function(
            llvm,
            "koven.time.sleep_nanos",
            int.fn_type(&[long.into()], false),
        );
        let nanos = function.get_nth_param(0).expect("nanos").into_int_value();
        let b = &self.context.create_builder();
        let block = |label| self.context.append_basic_block(function, label);
        let entry = block("entry");
        let setup = block("setup");
        let setup_body = block("setup_body");
        let loop_head = block("sleep_loop");
        let loop_body = block("loop_body");
        let do_sleep = block("do_sleep");
        let check_errno = block("check_errno");
        let done = block("done");
        let fail = block("fail");

        let zero_i64 = long.const_zero();
        let bil = long.const_int(NANOS_PER_SECOND as u64, true);
        let mono_clock = self.constant(clock_id(libc::CLOCK_MONOTONIC));

        b.position_at_end(entry);
        let ts_ty = self.timespec_type();
        let ts = b.build_alloca(ts_ty, "ts")?;
        let req = b.build_alloca(ts_ty, "req")?;
        let non_positive =
            b.build_int_compare(IntPredicate::SLE, nanos, zero_i64, "non_positive")?;
        b.build_conditional_branch(non_positive, done, setup)?;

        b.position_at_end(setup);
        let start_status = self
            .call(
                b,
                clock_gettime,
                &[mono_clock.into(), ts.into()],
                "start_status",
            )?
            .into_int_value();
        let start_ok =
            b.build_int_compare(IntPredicate::EQ, start_status, self.constant(0), "start_ok")?;
        b.build_conditional_branch(start_ok, setup_body, fail)?;

        b.position_at_end(setup_body);
        let ts_sec_ptr = b.build_struct_gep(ts_ty, ts, 0, "ts_sec_ptr")?;
        let ts_nsec_ptr = b.build_struct_gep(ts_ty, ts, 1, "ts_nsec_ptr")?;
        let start_sec = b
            .build_load(long, ts_sec_ptr, "start_sec")?
            .into_int_value();
        let start_nsec = b
            .build_load(long, ts_nsec_ptr, "start_nsec")?
            .into_int_value();
        let add_sec = b.build_int_signed_div(nanos, bil, "add_sec")?;
        let add_nsec = b.build_int_signed_rem(nanos, bil, "add_nsec")?;
        let raw_nsec = b.build_int_add(start_nsec, add_nsec, "raw_nsec")?;
        let has_carry = b.build_int_compare(IntPredicate::SGE, raw_nsec, bil, "has_carry")?;
        let carry = b.build_int_z_extend(has_carry, long, "carry")?;
        let carry_ns = b.build_int_mul(carry, bil, "carry_ns")?;
        let deadline_nsec = b.build_int_sub(raw_nsec, carry_ns, "deadline_nsec")?;
        let deadline_sec_base = b.build_int_add(start_sec, add_sec, "deadline_sec_base")?;
        let deadline_sec = b.build_int_add(deadline_sec_base, carry, "deadline_sec")?;
        b.build_unconditional_branch(loop_head)?;

        b.position_at_end(loop_head);
        let now_status = self
            .call(
                b,
                clock_gettime,
                &[mono_clock.into(), ts.into()],
                "now_status",
            )?
            .into_int_value();
        let now_ok =
            b.build_int_compare(IntPredicate::EQ, now_status, self.constant(0), "now_ok")?;
        b.build_conditional_branch(now_ok, loop_body, fail)?;

        b.position_at_end(loop_body);
        let now_sec = b.build_load(long, ts_sec_ptr, "now_sec")?.into_int_value();
        let now_nsec = b
            .build_load(long, ts_nsec_ptr, "now_nsec")?
            .into_int_value();
        let diff_sec = b.build_int_sub(deadline_sec, now_sec, "diff_sec")?;
        let diff_nsec = b.build_int_sub(deadline_nsec, now_nsec, "diff_nsec")?;
        let need_borrow =
            b.build_int_compare(IntPredicate::SLT, diff_nsec, zero_i64, "need_borrow")?;
        let borrow = b.build_int_z_extend(need_borrow, long, "borrow")?;
        let rem_sec = b.build_int_sub(diff_sec, borrow, "rem_sec")?;
        let borrow_ns = b.build_int_mul(borrow, bil, "borrow_ns")?;
        let rem_nsec = b.build_int_add(diff_nsec, borrow_ns, "rem_nsec")?;
        let sec_neg = b.build_int_compare(IntPredicate::SLT, rem_sec, zero_i64, "sec_neg")?;
        let sec_zero = b.build_int_compare(IntPredicate::EQ, rem_sec, zero_i64, "sec_zero")?;
        let nsec_le_zero =
            b.build_int_compare(IntPredicate::SLE, rem_nsec, zero_i64, "nsec_le_zero")?;
        let reached_exact = b.build_and(sec_zero, nsec_le_zero, "reached_exact")?;
        let reached = b.build_or(sec_neg, reached_exact, "reached")?;
        b.build_conditional_branch(reached, done, do_sleep)?;

        b.position_at_end(do_sleep);
        let req_sec_ptr = b.build_struct_gep(ts_ty, req, 0, "req_sec_ptr")?;
        let req_nsec_ptr = b.build_struct_gep(ts_ty, req, 1, "req_nsec_ptr")?;
        b.build_store(req_sec_ptr, rem_sec)?;
        b.build_store(req_nsec_ptr, rem_nsec)?;
        let ret = self
            .call(
                b,
                nanosleep,
                &[req.into(), pointer.const_null().into()],
                "nanosleep_ret",
            )?
            .into_int_value();
        let sleep_ok = b.build_int_compare(IntPredicate::EQ, ret, self.constant(0), "sleep_ok")?;
        // 正常醒来也回到 loop_head 复查单调时钟，确保至少前进 duration。
        b.build_conditional_branch(sleep_ok, loop_head, check_errno)?;

        b.position_at_end(check_errno);
        let errno = self.errno_value(b)?;
        let interrupted = b.build_int_compare(
            IntPredicate::EQ,
            errno,
            self.constant(libc::EINTR),
            "sleep_eintr",
        )?;
        b.build_conditional_branch(interrupted, loop_head, fail)?;

        b.position_at_end(done);
        b.build_return(Some(&self.constant(0)))?;

        b.position_at_end(fail);
        b.build_call(abort, &[], "")?;
        b.build_unreachable()?;
        Ok(function)
    }
}
