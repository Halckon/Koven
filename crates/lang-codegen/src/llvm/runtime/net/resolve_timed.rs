//! SPEC-1045（NET3 解析超时）：带时限的主机名解析 helper。
//!
//! `i64 koven.net.resolve_timed(ptr host, i64 host_len, ptr raw, i64 raw_len, i64 deadline)`：
//! - 入口检查同 `koven.net.resolve`（[`Natives::resolve_rejected`]），先于读时钟；截止时间已过返回
//!   -11 TimedOut，不建线程、不调用 `getaddrinfo`。
//! - 未结束的放弃查询（调用方已到期返回、后台线程还没跑完）达到 [`PENDING_LIMIT`] 时返回内部状态
//!   [`RESOLVE_BUSY`]（`net.ko` 公开为 Other「too many pending host lookups」），不建线程。上限按进程计，
//!   读与增减之间不加锁：并发调用可能短暂越过上限几个，上限是防止线程无界堆积的软约束。
//! - 否则 `malloc` 一个共享块（布局见下）、`pipe` 一对描述符（两端设 `FD_CLOEXEC`），复制主机名并补
//!   NUL，引用计数置 2，`pthread_create` 起后台线程 `koven.net.resolve_worker` 后立即 `pthread_detach`。
//!   分配、`pipe` 或 `pthread_create` 失败时释放已取得的资源并返回 Other（`pipe` 按 errno 分类）。
//! - 调用方用 SPEC-1034 的等待循环（[`Natives::emit_wait`]，EINTR 与提前返回 0 按剩余时间继续）在管道
//!   读端上等到截止时间。后台线程先写结果（EAI 码与链表），再以原子交换把状态由 RUNNING 改为 DONE，
//!   随后向管道写一个字节；调用方见到可读且状态为 DONE 时把结果交给 `koven.net.resolve_finish`（与无时限
//!   `resolve` 同一编码，恰好一次 `freeaddrinfo`），再放下自己的引用。
//! - 到期（或等待本身失败）时调用方以 CAS 把 RUNNING 改为 ABANDONED：成功即放弃——放弃计数加一、放下引用、
//!   返回 -11（等待失败时返回按 errno 分类的状态），数组不变；CAS 失败说明后台线程恰好已完成，照常取结果。
//!   后台线程交换出 ABANDONED 时自己释放链表（成功且非空时一次 `freeaddrinfo`）并把放弃计数减一。
//! - 两方各持一个引用，原子减到 0 的一方关闭两个描述符并 `free` 共享块。进程在后台线程仍阻塞于
//!   `getaddrinfo` 时退出，共享块经该线程的实参与栈仍可达（LSan、macOS `leaks` 均扫描线程栈与寄存器）。
//!
//! 共享块布局（字节偏移）：0 引用计数 i64；8 状态 i32；12 EAI 码 i32；16 链表指针；24 管道读端 i32；
//! 28 管道写端 i32；32 主机名（[`HOST_BUFFER`] 字节，含 NUL）。

use super::resolve::{ADDRINFO_SIZE, HOST_BUFFER, HOST_LIMIT};
use super::*;
use inkwell::{
    AtomicOrdering, AtomicRMWBinOp, basic_block::BasicBlock, types::IntType, values::BasicValue,
};

/// 内部状态：未结束的放弃查询已达上限；`net.ko` 公开为 Other（「too many pending host lookups」）。
pub(super) const RESOLVE_BUSY: i32 = -17;
/// 同时存在的放弃查询上限（用户决定 3，取 A）。
pub(super) const PENDING_LIMIT: u64 = 64;
/// 进程级放弃计数（内部链接的 i64 全局变量）。
const PENDING_GLOBAL: &str = "koven.net.resolve_pending";

const BLOCK_REFS: u64 = 0;
const BLOCK_STATE: u64 = 8;
const BLOCK_STATUS: u64 = 12;
const BLOCK_LIST: u64 = 16;
const BLOCK_READ_FD: u64 = 24;
const BLOCK_WRITE_FD: u64 = 28;
const BLOCK_NAME: u64 = 32;
const BLOCK_SIZE: u64 = BLOCK_NAME + HOST_BUFFER as u64;
const _: () = assert!(HOST_LIMIT < HOST_BUFFER as u64);

const RUNNING: u64 = 0;
const DONE: u64 = 1;
const ABANDONED: u64 = 2;

/// `resolve_timed` 额外用到的宿主接口（同名声明复用）。
struct Hosts<'ctx> {
    malloc: FunctionValue<'ctx>,
    free: FunctionValue<'ctx>,
    pipe: FunctionValue<'ctx>,
    write: FunctionValue<'ctx>,
    create: FunctionValue<'ctx>,
    detach: FunctionValue<'ctx>,
}

impl<'ctx> Natives<'ctx> {
    fn resolve_hosts(&self, llvm: &LlvmModule<'ctx>) -> Result<Hosts<'ctx>, LlvmAdapterError> {
        let (int, long) = (self.int, self.long);
        let pointer = self.context.ptr_type(AddressSpace::default());
        Ok(Hosts {
            malloc: declare(llvm, "malloc", pointer.fn_type(&[long.into()], false))?,
            free: declare(
                llvm,
                "free",
                self.context.void_type().fn_type(&[pointer.into()], false),
            )?,
            pipe: declare(llvm, "pipe", int.fn_type(&[pointer.into()], false))?,
            write: declare(
                llvm,
                "write",
                long.fn_type(&[int.into(), pointer.into(), long.into()], false),
            )?,
            // 同 SPEC-0918 `ThreadPrimitives`：`pthread_t` 按 64 位整数传递。
            create: declare(
                llvm,
                "pthread_create",
                int.fn_type(
                    &[
                        pointer.into(),
                        pointer.into(),
                        pointer.into(),
                        pointer.into(),
                    ],
                    false,
                ),
            )?,
            detach: declare(llvm, "pthread_detach", int.fn_type(&[long.into()], false))?,
        })
    }

    /// 进程级放弃计数；首次使用时定义为内部链接、初值 0。
    fn pending_counter(&self, llvm: &LlvmModule<'ctx>) -> PointerValue<'ctx> {
        if let Some(global) = llvm.get_global(PENDING_GLOBAL) {
            return global.as_pointer_value();
        }
        let global = llvm.add_global(self.long, None, PENDING_GLOBAL);
        global.set_linkage(Linkage::Internal);
        global.set_initializer(&self.long.const_zero());
        global.set_alignment(8);
        global.as_pointer_value()
    }

    /// 原子读改写；`ordering` 同时用于读与写。
    fn atomic(
        &self,
        b: &Builder<'ctx>,
        op: AtomicRMWBinOp,
        target: PointerValue<'ctx>,
        value: IntValue<'ctx>,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        Ok(b.build_atomicrmw(op, target, value, AtomicOrdering::AcquireRelease)?)
    }

    /// 带获取语义的原子读。
    fn atomic_load(
        &self,
        b: &Builder<'ctx>,
        ty: IntType<'ctx>,
        target: PointerValue<'ctx>,
        name: &str,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        let value = b.build_load(ty, target, name)?;
        let instruction = value.as_instruction_value().expect("load");
        instruction
            .set_alignment(ty.get_bit_width() / 8)
            .map_err(|error| LlvmAdapterError::Build(error.to_string()))?;
        instruction
            .set_atomic_ordering(AtomicOrdering::Acquire)
            .map_err(|error| LlvmAdapterError::Build(error.to_string()))?;
        Ok(value.into_int_value())
    }

    /// 关闭共享块的两个管道描述符并释放共享块。
    fn free_block(
        &self,
        b: &Builder<'ctx>,
        hosts: &Hosts<'ctx>,
        block: PointerValue<'ctx>,
    ) -> Result<(), LlvmAdapterError> {
        for offset in [BLOCK_READ_FD, BLOCK_WRITE_FD] {
            let fd = b
                .build_load(self.int, self.byte_slot(b, block, offset)?, "pipe_fd")?
                .into_int_value();
            b.build_call(self.close, &[fd.into()], "")?;
        }
        b.build_call(hosts.free, &[block.into()], "")?;
        Ok(())
    }

    /// 放下一个引用；减到 0 时释放共享块。返回时 builder 位于其后的公共块。
    fn release_block(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        hosts: &Hosts<'ctx>,
        block: PointerValue<'ctx>,
    ) -> Result<(), LlvmAdapterError> {
        let last = self.context.append_basic_block(function, "last_reference");
        let done = self.context.append_basic_block(function, "released");
        let before = self.atomic(
            b,
            AtomicRMWBinOp::Sub,
            self.byte_slot(b, block, BLOCK_REFS)?,
            self.long.const_int(1, false),
        )?;
        let was_last = b.build_int_compare(
            IntPredicate::EQ,
            before,
            self.long.const_int(1, false),
            "was_last",
        )?;
        b.build_conditional_branch(was_last, last, done)?;
        b.position_at_end(last);
        self.free_block(b, hosts, block)?;
        b.build_unconditional_branch(done)?;
        b.position_at_end(done);
        Ok(())
    }

    /// `ptr koven.net.resolve_worker(ptr block)`：后台线程入口。
    fn define_resolve_worker(
        &self,
        llvm: &LlvmModule<'ctx>,
        hosts: &Hosts<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long, byte) = (self.int, self.long, self.byte);
        let pointer = self.context.ptr_type(AddressSpace::default());
        let (getaddrinfo, freeaddrinfo) = self.addrinfo_functions(llvm)?;
        let counter = self.pending_counter(llvm);
        let function = self.function(
            llvm,
            "koven.net.resolve_worker",
            pointer.fn_type(&[pointer.into()], false),
        );
        let shared = function
            .get_nth_param(0)
            .expect("worker parameter")
            .into_pointer_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let abandoned = block("abandoned");
        let free_list = block("free_list");
        let uncounted = block("uncount");
        let waiting = block("caller_waiting");
        let release = block("release");

        b.position_at_end(entry);
        let hints = entry_alloca(b, byte.array_type(ADDRINFO_SIZE), "hints")?;
        let signal = entry_alloca(b, byte, "signal")?;
        let list = self.byte_slot(b, shared, BLOCK_LIST)?;
        let status = self.emit_lookup(
            b,
            getaddrinfo,
            self.byte_slot(b, shared, BLOCK_NAME)?,
            hints,
            list,
        )?;
        b.build_store(self.byte_slot(b, shared, BLOCK_STATUS)?, status)?;
        // 交换的释放语义发布 EAI 码与链表；获取语义看到调用方的 ABANDONED。
        let previous = self.atomic(
            b,
            AtomicRMWBinOp::Xchg,
            self.byte_slot(b, shared, BLOCK_STATE)?,
            int.const_int(DONE, false),
        )?;
        let gave_up = b.build_int_compare(
            IntPredicate::EQ,
            previous,
            int.const_int(ABANDONED, false),
            "caller_gave_up",
        )?;
        b.build_conditional_branch(gave_up, abandoned, waiting)?;

        // 调用方已放弃：链表无人接收，由本线程释放（失败或空链表时宿主未分配，不释放）。
        b.position_at_end(abandoned);
        let head = b
            .build_load(pointer, list, "abandoned_list")?
            .into_pointer_value();
        let succeeded =
            b.build_int_compare(IntPredicate::EQ, status, self.constant(0), "gai_ok")?;
        let present = b.build_is_not_null(head, "has_list")?;
        let owned = b.build_and(succeeded, present, "owns_list")?;
        b.build_conditional_branch(owned, free_list, uncounted)?;
        b.position_at_end(free_list);
        b.build_call(freeaddrinfo, &[head.into()], "")?;
        b.build_unconditional_branch(uncounted)?;
        b.position_at_end(uncounted);
        self.atomic(b, AtomicRMWBinOp::Sub, counter, long.const_int(1, false))?;
        b.build_unconditional_branch(release)?;

        // 调用方还在等：写一个字节唤醒它（管道刚建、容量足够，不会阻塞；失败也无妨，调用方到期后照常
        // 经 CAS 发现 DONE）。
        b.position_at_end(waiting);
        b.build_store(signal, byte.const_int(1, false))?;
        let write_fd = b
            .build_load(int, self.byte_slot(b, shared, BLOCK_WRITE_FD)?, "write_fd")?
            .into_int_value();
        b.build_call(
            hosts.write,
            &[
                write_fd.into(),
                signal.into(),
                long.const_int(1, false).into(),
            ],
            "",
        )?;
        b.build_unconditional_branch(release)?;

        b.position_at_end(release);
        self.release_block(b, function, hosts, shared)?;
        b.build_return(Some(&pointer.const_null()))?;
        Ok(function)
    }

    /// `i64 koven.net.resolve_timed(ptr host, i64 host_len, ptr raw, i64 raw_len, i64 deadline)`。
    pub(super) fn define_resolve_timed(
        &self,
        llvm: &LlvmModule<'ctx>,
        finish: FunctionValue<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long) = (self.int, self.long);
        let pointer = self.context.ptr_type(AddressSpace::default());
        let hosts = self.resolve_hosts(llvm)?;
        let worker = self.define_resolve_worker(llvm, &hosts)?;
        let counter = self.pending_counter(llvm);
        let function = self.function(
            llvm,
            "koven.net.resolve_timed",
            long.fn_type(
                &[
                    pointer.into(),
                    long.into(),
                    pointer.into(),
                    long.into(),
                    long.into(),
                ],
                false,
            ),
        );
        let param = |index: u32| function.get_nth_param(index).expect("resolve parameter");
        let host = param(0).into_pointer_value();
        let host_length = param(1).into_int_value();
        let raw = param(2).into_pointer_value();
        let raw_length = param(3).into_int_value();
        let deadline = param(4).into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let invalid = block("invalid");
        let clock = block("clock");
        let clock_failed = block("clock_failed");
        let expired = block("already_expired");
        let capacity = block("capacity");
        let busy = block("busy");
        let allocate = block("allocate");
        let no_memory = block("no_memory");
        let piped = block("piped");
        let pipe_failed = block("pipe_failed");
        let spawn = block("spawn");
        let spawn_failed = block("spawn_failed");
        let started = block("started");
        let timed_out = block("timed_out");
        let wait_failed = block("wait_failed");
        let complete = block("complete");

        // 入口检查先于时钟：越界不调用宿主、不写数组。
        b.position_at_end(entry);
        let thread = entry_alloca(b, long, "thread")?;
        let rejected = self.resolve_rejected(b, host_length, raw_length)?;
        b.build_conditional_branch(rejected, invalid, clock)?;
        b.position_at_end(invalid);
        self.return_status(b, self.constant(INVALID_INPUT))?;

        // 截止时间已过：不建线程、不查询。
        b.position_at_end(clock);
        let now = self.monotonic_now(b, function, clock_failed)?;
        let passed = b.build_int_compare(IntPredicate::SGE, now, deadline, "passed")?;
        b.build_conditional_branch(passed, expired, capacity)?;
        b.position_at_end(expired);
        self.return_status(b, self.constant(TIMED_OUT))?;
        b.position_at_end(clock_failed);
        self.return_status(b, self.constant(OTHER))?;

        // 放弃查询已达上限：不建线程。
        b.position_at_end(capacity);
        let pending = self.atomic_load(b, long, counter, "pending")?;
        let full = b.build_int_compare(
            IntPredicate::SGE,
            pending,
            long.const_int(PENDING_LIMIT, false),
            "pending_full",
        )?;
        b.build_conditional_branch(full, busy, allocate)?;
        b.position_at_end(busy);
        self.return_status(b, self.constant(RESOLVE_BUSY))?;

        b.position_at_end(allocate);
        let shared =
            self.call_pointer(b, hosts.malloc, &[long.const_int(BLOCK_SIZE, false).into()])?;
        let missing = b.build_is_null(shared, "no_block")?;
        b.build_conditional_branch(missing, no_memory, piped)?;
        b.position_at_end(no_memory);
        self.return_status(b, self.constant(OTHER))?;

        b.position_at_end(piped);
        let fds = self.byte_slot(b, shared, BLOCK_READ_FD)?;
        let made = self.call(b, hosts.pipe, &[fds.into()], "pipe")?;
        let pipe_error =
            b.build_int_compare(IntPredicate::SLT, made, self.constant(0), "pipe_error")?;
        b.build_conditional_branch(pipe_error, pipe_failed, spawn)?;
        b.position_at_end(pipe_failed);
        let status = self.status_from_errno(b)?;
        b.build_call(hosts.free, &[shared.into()], "")?;
        self.return_status(b, status)?;

        // 两端设 FD_CLOEXEC（失败不影响本次查询），填好共享块后起线程。
        b.position_at_end(spawn);
        for offset in [BLOCK_READ_FD, BLOCK_WRITE_FD] {
            let fd = b
                .build_load(int, self.byte_slot(b, shared, offset)?, "pipe_fd")?
                .into_int_value();
            self.call(
                b,
                self.fcntl,
                &[
                    fd.into(),
                    self.constant(libc::F_SETFD).into(),
                    self.constant(libc::FD_CLOEXEC).into(),
                ],
                "cloexec",
            )?;
        }
        b.build_store(
            self.byte_slot(b, shared, BLOCK_REFS)?,
            long.const_int(2, false),
        )?;
        b.build_store(
            self.byte_slot(b, shared, BLOCK_STATE)?,
            int.const_int(RUNNING, false),
        )?;
        b.build_store(self.byte_slot(b, shared, BLOCK_STATUS)?, self.constant(0))?;
        b.build_store(self.byte_slot(b, shared, BLOCK_LIST)?, pointer.const_null())?;
        self.copy_host_name(b, self.byte_slot(b, shared, BLOCK_NAME)?, host, host_length)?;
        let created = self.call(
            b,
            hosts.create,
            &[
                thread.into(),
                pointer.const_null().into(),
                worker.as_global_value().as_pointer_value().into(),
                shared.into(),
            ],
            "pthread_create",
        )?;
        let create_failed =
            b.build_int_compare(IntPredicate::NE, created, self.constant(0), "create_failed")?;
        b.build_conditional_branch(create_failed, spawn_failed, started)?;
        b.position_at_end(spawn_failed);
        self.free_block(b, &hosts, shared)?;
        self.return_status(b, self.constant(OTHER))?;

        // 等管道读端可读；就绪但状态还不是 DONE（不应出现）时回到等待。
        b.position_at_end(started);
        let tid = b.build_load(long, thread, "thread_id")?.into_int_value();
        b.build_call(hosts.detach, &[tid.into()], "")?;
        let read_fd = b
            .build_load(int, self.byte_slot(b, shared, BLOCK_READ_FD)?, "read_fd")?
            .into_int_value();
        let start = b.get_insert_block().expect("start block");
        let head = self.emit_wait(
            b,
            function,
            read_fd,
            libc::POLLIN,
            Some(deadline),
            (timed_out, wait_failed),
        )?;
        let state = self.atomic_load(b, int, self.byte_slot(b, shared, BLOCK_STATE)?, "state")?;
        let finished = b.build_int_compare(
            IntPredicate::EQ,
            state,
            int.const_int(DONE, false),
            "finished",
        )?;
        b.build_conditional_branch(finished, complete, head)?;
        b.position_at_end(start);
        b.build_unconditional_branch(head)?;

        // 到期或等待失败：CAS 成功即放弃；失败说明后台线程已完成，照常取结果。
        let abandon = |from: BasicBlock<'ctx>, status: IntValue<'ctx>| {
            b.position_at_end(from);
            let exchanged = b.build_cmpxchg(
                self.byte_slot(b, shared, BLOCK_STATE)?,
                int.const_int(RUNNING, false),
                int.const_int(ABANDONED, false),
                AtomicOrdering::AcquireRelease,
                AtomicOrdering::Acquire,
            )?;
            let won = b
                .build_extract_value(exchanged, 1, "abandoned")?
                .into_int_value();
            let left = self.context.append_basic_block(function, "left");
            b.build_conditional_branch(won, left, complete)?;
            b.position_at_end(left);
            self.atomic(b, AtomicRMWBinOp::Add, counter, long.const_int(1, false))?;
            self.release_block(b, function, &hosts, shared)?;
            self.return_status(b, status)
        };
        abandon(timed_out, self.constant(TIMED_OUT))?;
        b.position_at_end(wait_failed);
        let status = self.status_from_errno(b)?;
        abandon(wait_failed, status)?;

        b.position_at_end(complete);
        let status = b
            .build_load(int, self.byte_slot(b, shared, BLOCK_STATUS)?, "gai_status")?
            .into_int_value();
        let head = b.build_load(pointer, self.byte_slot(b, shared, BLOCK_LIST)?, "list")?;
        let result = self.call(
            b,
            finish,
            &[status.into(), head.into(), raw.into(), raw_length.into()],
            "resolved",
        )?;
        self.release_block(b, function, &hosts, shared)?;
        b.build_return(Some(&result))?;
        Ok(function)
    }

    /// 调用返回指针的宿主函数。
    fn call_pointer(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        arguments: &[BasicMetadataValueEnum<'ctx>],
    ) -> Result<PointerValue<'ctx>, LlvmAdapterError> {
        match b
            .build_call(function, arguments, "block")?
            .try_as_basic_value()
        {
            ValueKind::Basic(BasicValueEnum::PointerValue(value)) => Ok(value),
            _ => Err(LlvmAdapterError::Build(
                "malloc did not return a pointer".into(),
            )),
        }
    }
}

#[cfg(test)]
#[path = "resolve_timed_tests.rs"]
mod tests;
