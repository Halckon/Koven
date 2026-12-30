//! SPEC-1337：多线程 abort 报告的排队与收尾。只在模块会创建线程时定义。
//!
//! 两个 32 位计数器实现一个先到先得的队列：`next` 是下一个可领的号，`serving` 是正在写报告的号。
//!
//! - `koven.abort.begin()` 领号并等到叫号后返回；此后调用者独占 stderr 的报告输出。
//! - `koven.abort.end()` 不返回。若自己之后没有人领号，就用一次 CAS 把 `next` 从“自己的号 + 1”
//!   改为 [`CLOSED`]，成功者调用 `abort()`；否则叫下一个号，自己停在原地。
//!
//! CAS 使“没有人在等”与“不再接受新报告”成为同一个原子事件：领到号的线程必定写完，领到
//! `CLOSED` 之后的号的线程尚未开始报告，直接停下。`next` 只有一个修改全序，所以恰有一个线程调用
//! `abort()`。`serving` 的 release/acquire 使前一份报告的写入先于下一份。
//!
//! 等待只依赖号更小的线程写完报告；写报告时不持有其他锁、不分配、不调用用户代码，写失败即结束，
//! 因此不会形成环。读端一直不读时与单线程一样停在 `write`。

use inkwell::{AtomicOrdering, AtomicRMWBinOp, basic_block::BasicBlock, values::BasicValue};

use super::*;

/// `next` 达到该值后不再接受新报告；远大于任何进程能创建的线程数。
const CLOSED: u64 = 1 << 31;
/// 等待叫号的轮询间隔。只发生在进程已决定终止之后。
const WAIT_MILLISECONDS: u64 = 1;

pub(super) const BEGIN: &str = "koven.abort.begin";
pub(super) const END: &str = "koven.abort.end";

pub(super) fn define<'ctx>(
    context: &'ctx Context,
    llvm: &LlvmModule<'ctx>,
    abort: FunctionValue<'ctx>,
) -> Result<(FunctionValue<'ctx>, FunctionValue<'ctx>), LlvmAdapterError> {
    let int = context.i32_type();
    let pointer = context.ptr_type(AddressSpace::default());
    let counter = |name| {
        let global = llvm.add_global(int, None, name);
        global.set_linkage(Linkage::Internal);
        global.set_initializer(&int.const_zero());
        global.as_pointer_value()
    };
    let next = counter("koven.abort.next");
    let serving = counter("koven.abort.serving");
    // `nfds_t`：Linux 为 `unsigned long`，macOS 为 `unsigned int`。
    let nfds = if cfg!(target_os = "macos") {
        context.i32_type()
    } else {
        context.i64_type()
    };
    let poll = declare(
        llvm,
        "poll",
        int.fn_type(&[pointer.into(), nfds.into(), int.into()], false),
    )?;
    let pause = declare(llvm, "pause", int.fn_type(&[], false))?;
    let builder = &context.create_builder();
    let function = |name| {
        llvm.add_function(
            name,
            context.void_type().fn_type(&[], false),
            Some(Linkage::Internal),
        )
    };
    let load_serving = |ordering| -> Result<IntValue<'ctx>, LlvmAdapterError> {
        let value = builder.build_load(int, serving, "serving")?;
        value
            .as_instruction_value()
            .expect("load instruction")
            .set_atomic_ordering(ordering)
            .map_err(|error| LlvmAdapterError::Build(error.to_string()))?;
        Ok(value.into_int_value())
    };
    // `pause` 在信号处理函数返回后也会返回，所以停在循环里。
    let park_in = |block: BasicBlock<'ctx>| -> Result<(), LlvmAdapterError> {
        builder.position_at_end(block);
        call(builder, pause, &[])?;
        builder.build_unconditional_branch(block)?;
        Ok(())
    };

    let begin = function(BEGIN);
    let entry = context.append_basic_block(begin, "entry");
    let check = context.append_basic_block(begin, "check");
    let wait = context.append_basic_block(begin, "wait");
    let ready = context.append_basic_block(begin, "ready");
    let park = context.append_basic_block(begin, "park");
    builder.position_at_end(entry);
    let ticket = builder.build_atomicrmw(
        AtomicRMWBinOp::Add,
        next,
        int.const_int(1, false),
        AtomicOrdering::AcquireRelease,
    )?;
    let accepted = builder.build_int_compare(
        IntPredicate::ULT,
        ticket,
        int.const_int(CLOSED, false),
        "accepted",
    )?;
    builder.build_conditional_branch(accepted, check, park)?;
    builder.position_at_end(check);
    let called = builder.build_int_compare(
        IntPredicate::EQ,
        load_serving(AtomicOrdering::Acquire)?,
        ticket,
        "called",
    )?;
    builder.build_conditional_branch(called, ready, wait)?;
    builder.position_at_end(wait);
    call(
        builder,
        poll,
        &[
            pointer.const_null().into(),
            nfds.const_zero().into(),
            int.const_int(WAIT_MILLISECONDS, false).into(),
        ],
    )?;
    builder.build_unconditional_branch(check)?;
    builder.position_at_end(ready);
    builder.build_return(None)?;
    park_in(park)?;

    let end = function(END);
    add_noreturn_attribute(context, end);
    let entry = context.append_basic_block(end, "entry");
    let last = context.append_basic_block(end, "last");
    let hand_over = context.append_basic_block(end, "hand_over");
    let park = context.append_basic_block(end, "park");
    builder.position_at_end(entry);
    // 只有被叫到号的线程会改写 `serving`，这里读到的就是自己的号。
    let successor = builder.build_int_add(
        load_serving(AtomicOrdering::Monotonic)?,
        int.const_int(1, false),
        "successor",
    )?;
    let exchange = builder.build_cmpxchg(
        next,
        successor,
        int.const_int(CLOSED, false),
        AtomicOrdering::AcquireRelease,
        AtomicOrdering::Monotonic,
    )?;
    let closed = builder
        .build_extract_value(exchange, 1, "closed")?
        .into_int_value();
    builder.build_conditional_branch(closed, last, hand_over)?;
    builder.position_at_end(last);
    call(builder, abort, &[])?;
    builder.build_unreachable()?;
    builder.position_at_end(hand_over);
    builder
        .build_store(serving, successor)?
        .set_atomic_ordering(AtomicOrdering::Release)
        .map_err(|error| LlvmAdapterError::Build(error.to_string()))?;
    builder.build_unconditional_branch(park)?;
    park_in(park)?;
    Ok((begin, end))
}
