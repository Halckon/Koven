//! 进程级自旋锁：保护只持有几个系统调用的短临界区（原始模式登记、macOS 建管道与启动子进程）。
//!
//! 锁是一个 internal `i32` 全局（0 空闲、1 持有）：`lock` 以 acquire 的 cmpxchg 抢占，失败时
//! `sched_yield` 后重试；`unlock` 以 release 的原子写归零。全局零初始化，不依赖宿主
//! `PTHREAD_MUTEX_INITIALIZER` 的布局；不可重入，临界区内不得再次取同一把锁。

use inkwell::{
    AtomicOrdering,
    values::{BasicValue, PointerValue},
};

use super::*;

impl<'ctx> Natives<'ctx> {
    /// 取得或创建名为 `global` 的锁与 `{global}.lock`／`{global}.unlock` 两个 helper。
    pub(super) fn define_spin_lock(
        &self,
        llvm: &LlvmModule<'ctx>,
        global: &str,
    ) -> Result<(FunctionValue<'ctx>, FunctionValue<'ctx>), LlvmAdapterError> {
        let lock_name = format!("{global}.lock");
        let unlock_name = format!("{global}.unlock");
        if let (Some(lock), Some(unlock)) = (
            llvm.get_function(&lock_name),
            llvm.get_function(&unlock_name),
        ) {
            return Ok((lock, unlock));
        }
        let int = self.int;
        let void = self.context.void_type();
        let word = self.zeroed_i32_global(llvm, global);
        let sched_yield = declare(llvm, "sched_yield", int.fn_type(&[], false))?;
        let b = &self.context.create_builder();

        let lock = self.function(llvm, &lock_name, void.fn_type(&[], false));
        let entry = self.context.append_basic_block(lock, "entry");
        let retry = self.context.append_basic_block(lock, "retry");
        let held = self.context.append_basic_block(lock, "held");
        b.position_at_end(entry);
        b.build_unconditional_branch(retry)?;
        b.position_at_end(retry);
        let exchanged = b.build_cmpxchg(
            word,
            int.const_zero(),
            int.const_int(1, false),
            AtomicOrdering::Acquire,
            AtomicOrdering::Monotonic,
        )?;
        let won = b.build_extract_value(exchanged, 1, "won")?.into_int_value();
        let busy = self.context.append_basic_block(lock, "busy");
        b.build_conditional_branch(won, held, busy)?;
        b.position_at_end(busy);
        self.call(b, sched_yield, &[], "yield")?;
        b.build_unconditional_branch(retry)?;
        b.position_at_end(held);
        b.build_return(None)?;

        let unlock = self.function(llvm, &unlock_name, void.fn_type(&[], false));
        b.position_at_end(self.context.append_basic_block(unlock, "entry"));
        self.atomic_store_i32(b, word, int.const_zero(), AtomicOrdering::Release)?;
        b.build_return(None)?;
        Ok((lock, unlock))
    }

    /// 取得或创建零初始化、4 字节对齐的 internal `i32` 全局。
    pub(super) fn zeroed_i32_global(
        &self,
        llvm: &LlvmModule<'ctx>,
        name: &str,
    ) -> PointerValue<'ctx> {
        if let Some(global) = llvm.get_global(name) {
            return global.as_pointer_value();
        }
        let global = llvm.add_global(self.int, None, name);
        global.set_linkage(Linkage::Internal);
        global.set_initializer(&self.int.const_zero());
        global.set_alignment(4);
        global.as_pointer_value()
    }

    /// 对 `i32` 全局做带 `ordering` 的原子写。
    pub(super) fn atomic_store_i32(
        &self,
        b: &Builder<'ctx>,
        target: PointerValue<'ctx>,
        value: IntValue<'ctx>,
        ordering: AtomicOrdering,
    ) -> Result<(), LlvmAdapterError> {
        let store = b.build_store(target, value)?;
        store
            .set_alignment(4)
            .map_err(|error| LlvmAdapterError::Build(error.to_string()))?;
        store
            .set_atomic_ordering(ordering)
            .map_err(|error| LlvmAdapterError::Build(error.to_string()))?;
        Ok(())
    }

    /// 对 `i32` 全局做带 `ordering` 的原子读。
    pub(super) fn atomic_load_i32(
        &self,
        b: &Builder<'ctx>,
        target: PointerValue<'ctx>,
        ordering: AtomicOrdering,
        name: &str,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        let value = b.build_load(self.int, target, name)?;
        let instruction = value.as_instruction_value().expect("load");
        instruction
            .set_alignment(4)
            .map_err(|error| LlvmAdapterError::Build(error.to_string()))?;
        instruction
            .set_atomic_ordering(ordering)
            .map_err(|error| LlvmAdapterError::Build(error.to_string()))?;
        Ok(value.into_int_value())
    }
}
