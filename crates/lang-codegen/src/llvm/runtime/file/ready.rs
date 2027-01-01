//! SPEC-1597：标准输入的可读就绪等待（Guide 13 非阻塞标准输入）。
//!
//! `i32 koven.stream.wait_readable(i32 fd)`：对继承的标准流做一次 `poll(POLLIN)`，无超时，
//! 阻塞到宿主报告可读、挂断（写端全部关闭）或错误为止；EINTR 重试。返回 0 表示调用方应再读
//! 一次（真实结果——字节、EOF 或错误——由那次读取给出）；`poll` 自身失败返回负分类码。
//! 不改变描述符的阻塞标志，不读取字节，也不循环重读：`stdin.awaitBytes` 在 Koven 侧只在读取报告
//! [`WOULD_BLOCK`](super::WOULD_BLOCK) 之后调用本函数，因此不会空转。

use super::*;

/// `struct pollfd { int fd; short events; short revents; }`：以同形的 LLVM 结构体分配，并显式按宿主
/// `align_of::<libc::pollfd>()` 对齐；下列断言确认字段偏移与大小和宿主一致。
const POLLFD_ALIGN: u32 = std::mem::align_of::<libc::pollfd>() as u32;
const _: () = assert!(std::mem::offset_of!(libc::pollfd, fd) == 0);
const _: () = assert!(std::mem::offset_of!(libc::pollfd, events) == 4);
const _: () = assert!(std::mem::offset_of!(libc::pollfd, revents) == 6);
const _: () = assert!(std::mem::size_of::<libc::pollfd>() == 8);
const NFDS_BITS: u32 = (std::mem::size_of::<libc::nfds_t>() * 8) as u32;

impl<'ctx> Natives<'ctx> {
    pub(super) fn define_stream_wait_readable(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, pointer) = (self.int, self.pointer);
        let short = self.context.i16_type();
        let nfds = if NFDS_BITS == 64 { self.long } else { int };
        let poll = declare(
            llvm,
            "poll",
            int.fn_type(&[pointer.into(), nfds.into(), int.into()], false),
        )?;
        let function = self.function(
            llvm,
            "koven.stream.wait_readable",
            int.fn_type(&[int.into()], false),
        );
        let descriptor = function.get_nth_param(0).expect("fd").into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let attempt = block("poll_attempt");
        let ready = block("poll_ready");
        let poll_errno = block("poll_errno");
        let failed = block("poll_failed");
        b.position_at_end(entry);
        let pollfd = self
            .context
            .struct_type(&[int.into(), short.into(), short.into()], false);
        let slot = b.build_alloca(pollfd, "pollfd")?;
        slot.as_instruction()
            .expect("alloca is an instruction")
            .set_alignment(POLLFD_ALIGN)
            .map_err(|error| LlvmAdapterError::Build(error.to_string()))?;
        let field = |index: u32, name: &str| b.build_struct_gep(pollfd, slot, index, name);
        b.build_store(field(0, "fd")?, descriptor)?;
        b.build_store(
            field(1, "events")?,
            short.const_int(libc::POLLIN as u64, false),
        )?;
        b.build_unconditional_branch(attempt)?;

        b.position_at_end(attempt);
        b.build_store(field(2, "revents")?, short.const_zero())?;
        let count = self
            .call(
                b,
                poll,
                &[
                    slot.into(),
                    nfds.const_int(1, false).into(),
                    int.const_all_ones().into(),
                ],
                "poll",
            )?
            .into_int_value();
        let positive =
            b.build_int_compare(IntPredicate::SGT, count, self.constant(0), "positive")?;
        b.build_conditional_branch(positive, ready, poll_errno)?;

        b.position_at_end(ready);
        b.build_return(Some(&self.constant(0)))?;

        // 无超时时 poll 不返回 0；若宿主仍返回 0，按失败路径读 errno 而不是立刻重试，避免空转。
        b.position_at_end(poll_errno);
        let errno = self.errno_value(b)?;
        let interrupted =
            b.build_int_compare(IntPredicate::EQ, errno, self.constant(libc::EINTR), "eintr")?;
        let retry = b.build_and(
            interrupted,
            b.build_int_compare(IntPredicate::SLT, count, self.constant(0), "negative")?,
            "retry",
        )?;
        b.build_conditional_branch(retry, attempt, failed)?;
        b.position_at_end(failed);
        let status = self.classify(b, errno)?;
        b.build_return(Some(&status))?;
        Ok(function)
    }
}
