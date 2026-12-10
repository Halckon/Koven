//! SPEC-0919：受限 channel 的 POSIX 策略（ADR-0045 切片 3）。
//!
//! 共享状态 `{互斥锁, 条件变量, 发送端计数, 接收端存活, 队首, 队尾}` 与 `T` 无关；队列节点
//! `{next, T}` 的 `next` 位于偏移 0，因此入队、出队、计数与关闭都由与 `T` 无关的内部辅助函数完成。
//! 只有节点的分配与读写、`send` 被拒时的值析构和接收端析构时的排空按元素类型单态化。
//! 互斥锁与条件变量按 64 字节不透明存储预留，覆盖 macOS 与 Linux glibc 的 `pthread_mutex_t`、
//! `pthread_cond_t`。
use super::*;
use inkwell::types::StructType;

/// `pthread_mutex_t`/`pthread_cond_t` 的预留存储（`[8 x i64]`，8 字节对齐）。
const LOCK_WORDS: u32 = 8;
const MUTEX: u32 = 0;
const COND: u32 = 1;
const SENDERS: u32 = 2;
const ALIVE: u32 = 3;
const HEAD: u32 = 4;
const TAIL: u32 = 5;

/// channel 共享状态布局与与 `T` 无关的辅助函数。
#[derive(Clone, Copy)]
pub(super) struct ChannelRuntime<'ctx> {
    state: StructType<'ctx>,
    init: FunctionValue<'ctx>,
    push: FunctionValue<'ctx>,
    pop: FunctionValue<'ctx>,
    retain: FunctionValue<'ctx>,
    release: FunctionValue<'ctx>,
    close: FunctionValue<'ctx>,
}

/// 平台互斥与条件变量原语（默认属性）。
struct ChannelPrimitives<'ctx> {
    mutex_init: FunctionValue<'ctx>,
    mutex_lock: FunctionValue<'ctx>,
    mutex_unlock: FunctionValue<'ctx>,
    mutex_destroy: FunctionValue<'ctx>,
    cond_init: FunctionValue<'ctx>,
    cond_wait: FunctionValue<'ctx>,
    cond_signal: FunctionValue<'ctx>,
    cond_broadcast: FunctionValue<'ctx>,
    cond_destroy: FunctionValue<'ctx>,
}

impl<'ctx> ChannelPrimitives<'ctx> {
    fn declare(context: &'ctx Context, llvm: &LlvmModule<'ctx>) -> Self {
        let pointer = context.ptr_type(AddressSpace::default());
        let int = context.i32_type();
        let unary = int.fn_type(&[pointer.into()], false);
        let binary = int.fn_type(&[pointer.into(), pointer.into()], false);
        let declare = |name: &str, ty| {
            llvm.get_function(name)
                .unwrap_or_else(|| llvm.add_function(name, ty, None))
        };
        Self {
            mutex_init: declare("pthread_mutex_init", binary),
            mutex_lock: declare("pthread_mutex_lock", unary),
            mutex_unlock: declare("pthread_mutex_unlock", unary),
            mutex_destroy: declare("pthread_mutex_destroy", unary),
            cond_init: declare("pthread_cond_init", binary),
            cond_wait: declare("pthread_cond_wait", binary),
            cond_signal: declare("pthread_cond_signal", unary),
            cond_broadcast: declare("pthread_cond_broadcast", unary),
            cond_destroy: declare("pthread_cond_destroy", unary),
        }
    }
}

impl<'ctx> ChannelRuntime<'ctx> {
    /// 声明共享状态布局与内部辅助函数（函数体由 [`RuntimeAbi::define_channel_helpers`] 生成）。
    pub(super) fn declare(
        context: &'ctx Context,
        llvm: &LlvmModule<'ctx>,
        size_type: IntType<'ctx>,
    ) -> Self {
        let pointer = context.ptr_type(AddressSpace::default());
        let lock = context.i64_type().array_type(LOCK_WORDS);
        let state = context.struct_type(
            &[
                lock.into(),
                lock.into(),
                size_type.into(),
                context.i8_type().into(),
                pointer.into(),
                pointer.into(),
            ],
            false,
        );
        let internal = |name: &str, ty| llvm.add_function(name, ty, Some(Linkage::Internal));
        let bool_type = context.bool_type();
        let void = context.void_type();
        Self {
            state,
            init: internal(
                "koven.channel.init",
                bool_type.fn_type(&[pointer.into()], false),
            ),
            push: internal(
                "koven.channel.push",
                bool_type.fn_type(&[pointer.into(), pointer.into()], false),
            ),
            pop: internal(
                "koven.channel.pop",
                pointer.fn_type(&[pointer.into()], false),
            ),
            retain: internal(
                "koven.channel.retain",
                void.fn_type(&[pointer.into()], false),
            ),
            release: internal(
                "koven.channel.release",
                void.fn_type(&[pointer.into()], false),
            ),
            close: internal(
                "koven.channel.close",
                pointer.fn_type(&[pointer.into()], false),
            ),
        }
    }
}

/// 在辅助函数体内构建代码的小工具：持有 builder、函数与状态指针。
struct HelperBody<'a, 'ctx> {
    context: &'ctx Context,
    builder: Builder<'ctx>,
    function: FunctionValue<'ctx>,
    state_type: StructType<'ctx>,
    state: PointerValue<'ctx>,
    primitives: &'a ChannelPrimitives<'ctx>,
}

impl<'ctx> HelperBody<'_, 'ctx> {
    fn field(&self, index: u32, name: &str) -> Result<PointerValue<'ctx>, LlvmAdapterError> {
        Ok(self
            .builder
            .build_struct_gep(self.state_type, self.state, index, name)?)
    }

    fn call(
        &self,
        callee: FunctionValue<'ctx>,
        arguments: &[BasicMetadataValueEnum<'ctx>],
    ) -> Result<Option<BasicValueEnum<'ctx>>, LlvmAdapterError> {
        Ok(
            match self
                .builder
                .build_call(callee, arguments, "")?
                .try_as_basic_value()
            {
                ValueKind::Basic(value) => Some(value),
                _ => None,
            },
        )
    }

    fn lock(&self) -> Result<(), LlvmAdapterError> {
        let mutex = self.field(MUTEX, "mutex")?;
        self.call(self.primitives.mutex_lock, &[mutex.into()])?;
        Ok(())
    }

    fn unlock(&self) -> Result<(), LlvmAdapterError> {
        let mutex = self.field(MUTEX, "mutex")?;
        self.call(self.primitives.mutex_unlock, &[mutex.into()])?;
        Ok(())
    }

    fn load(
        &self,
        ty: impl inkwell::types::BasicType<'ctx>,
        index: u32,
        name: &str,
    ) -> Result<BasicValueEnum<'ctx>, LlvmAdapterError> {
        let field = self.field(index, name)?;
        Ok(self.builder.build_load(ty, field, name)?)
    }

    fn store(
        &self,
        index: u32,
        value: impl inkwell::values::BasicValue<'ctx>,
    ) -> Result<(), LlvmAdapterError> {
        let field = self.field(index, "field")?;
        self.builder.build_store(field, value)?;
        Ok(())
    }

    fn block(&self, name: &str) -> inkwell::basic_block::BasicBlock<'ctx> {
        self.context.append_basic_block(self.function, name)
    }

    /// 销毁同步原语并释放共享状态（调用方已解锁，且确认自己是最后一个端点）。
    fn destroy_and_free(&self, free: FunctionValue<'ctx>) -> Result<(), LlvmAdapterError> {
        let mutex = self.field(MUTEX, "mutex")?;
        let cond = self.field(COND, "cond")?;
        self.call(self.primitives.mutex_destroy, &[mutex.into()])?;
        self.call(self.primitives.cond_destroy, &[cond.into()])?;
        self.call(free, &[self.state.into()])?;
        Ok(())
    }
}

impl<'ctx> RuntimeAbi<'ctx> {
    fn channel_runtime(&self) -> Result<ChannelRuntime<'ctx>, LlvmAdapterError> {
        self.channels
            .ok_or_else(|| LlvmAdapterError::Build("channel 运行时未声明".to_owned()))
    }

    fn channel_free(&self) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        self.free
            .ok_or_else(|| LlvmAdapterError::Build("free 未声明".to_owned()))
    }

    /// 生成与 `T` 无关的辅助函数体。
    pub(in crate::llvm) fn define_channel_helpers(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<(), LlvmAdapterError> {
        let Some(channel) = self.channels else {
            return Ok(());
        };
        let primitives = ChannelPrimitives::declare(self.context, llvm);
        let free = self.channel_free()?;
        let pointer = self.context.ptr_type(AddressSpace::default());
        let body =
            |function: FunctionValue<'ctx>| -> Result<HelperBody<'_, 'ctx>, LlvmAdapterError> {
                let builder = self.context.create_builder();
                builder.position_at_end(self.context.append_basic_block(function, "entry"));
                let state = function
                    .get_first_param()
                    .ok_or_else(|| {
                        LlvmAdapterError::Build("channel 辅助函数缺少状态参数".to_owned())
                    })?
                    .into_pointer_value();
                Ok(HelperBody {
                    context: self.context,
                    builder,
                    function,
                    state_type: channel.state,
                    state,
                    primitives: &primitives,
                })
            };
        let zero = self.size_type.const_zero();
        let one = self.size_type.const_int(1, false);

        // init：初始化锁与条件变量，发送端计数 1、接收端存活、队列为空；返回是否失败。
        let h = body(channel.init)?;
        let null = pointer.const_null();
        let mutex = h.field(MUTEX, "mutex")?;
        let cond = h.field(COND, "cond")?;
        let mutex_status = h
            .call(primitives.mutex_init, &[mutex.into(), null.into()])?
            .ok_or_else(|| LlvmAdapterError::Build("pthread_mutex_init 未返回状态".to_owned()))?
            .into_int_value();
        let cond_status = h
            .call(primitives.cond_init, &[cond.into(), null.into()])?
            .ok_or_else(|| LlvmAdapterError::Build("pthread_cond_init 未返回状态".to_owned()))?
            .into_int_value();
        h.store(SENDERS, one)?;
        h.store(ALIVE, self.context.i8_type().const_int(1, false))?;
        h.store(HEAD, null)?;
        h.store(TAIL, null)?;
        let status = h.builder.build_or(mutex_status, cond_status, "status")?;
        let failed = h.builder.build_int_compare(
            IntPredicate::NE,
            status,
            status.get_type().const_zero(),
            "failed",
        )?;
        h.builder.build_return(Some(&failed))?;

        // push：接收端已析构时返回 false（节点仍归调用方）；否则把节点挂到队尾并唤醒接收端。
        let h = body(channel.push)?;
        let node = h
            .function
            .get_nth_param(1)
            .ok_or_else(|| LlvmAdapterError::Build("push 缺少节点参数".to_owned()))?
            .into_pointer_value();
        h.builder.build_store(node, null)?;
        h.lock()?;
        let alive = h
            .load(self.context.i8_type(), ALIVE, "alive")?
            .into_int_value();
        let closed = h.builder.build_int_compare(
            IntPredicate::EQ,
            alive,
            alive.get_type().const_zero(),
            "closed",
        )?;
        let rejected = h.block("rejected");
        let accepted = h.block("accepted");
        h.builder
            .build_conditional_branch(closed, rejected, accepted)?;
        h.builder.position_at_end(rejected);
        h.unlock()?;
        h.builder
            .build_return(Some(&self.context.bool_type().const_zero()))?;
        h.builder.position_at_end(accepted);
        let tail = h.load(pointer, TAIL, "tail")?.into_pointer_value();
        let empty = h.builder.build_is_null(tail, "empty")?;
        let first = h.block("first");
        let append = h.block("append");
        let linked = h.block("linked");
        h.builder.build_conditional_branch(empty, first, append)?;
        h.builder.position_at_end(first);
        h.store(HEAD, node)?;
        h.builder.build_unconditional_branch(linked)?;
        h.builder.position_at_end(append);
        h.builder.build_store(tail, node)?;
        h.builder.build_unconditional_branch(linked)?;
        h.builder.position_at_end(linked);
        h.store(TAIL, node)?;
        let cond = h.field(COND, "cond")?;
        h.call(primitives.cond_signal, &[cond.into()])?;
        h.unlock()?;
        h.builder
            .build_return(Some(&self.context.bool_type().const_int(1, false)))?;

        // pop：队列非空时取出队首；否则全部发送端已析构时返回 null，其余情况等待。
        let h = body(channel.pop)?;
        h.lock()?;
        let check = h.block("check");
        h.builder.build_unconditional_branch(check)?;
        h.builder.position_at_end(check);
        let head = h.load(pointer, HEAD, "head")?.into_pointer_value();
        let empty = h.builder.build_is_null(head, "empty")?;
        let take = h.block("take");
        let idle = h.block("idle");
        h.builder.build_conditional_branch(empty, idle, take)?;
        h.builder.position_at_end(take);
        let next = h
            .builder
            .build_load(pointer, head, "next")?
            .into_pointer_value();
        h.store(HEAD, next)?;
        let last = h.builder.build_is_null(next, "last")?;
        let clear = h.block("clear");
        let taken = h.block("taken");
        h.builder.build_conditional_branch(last, clear, taken)?;
        h.builder.position_at_end(clear);
        h.store(TAIL, null)?;
        h.builder.build_unconditional_branch(taken)?;
        h.builder.position_at_end(taken);
        h.unlock()?;
        h.builder.build_return(Some(&head))?;
        h.builder.position_at_end(idle);
        let senders = h.load(self.size_type, SENDERS, "senders")?.into_int_value();
        let finished = h
            .builder
            .build_int_compare(IntPredicate::EQ, senders, zero, "finished")?;
        let done = h.block("done");
        let wait = h.block("wait");
        h.builder.build_conditional_branch(finished, done, wait)?;
        h.builder.position_at_end(done);
        h.unlock()?;
        h.builder.build_return(Some(&null))?;
        h.builder.position_at_end(wait);
        let cond = h.field(COND, "cond")?;
        let mutex = h.field(MUTEX, "mutex")?;
        h.call(primitives.cond_wait, &[cond.into(), mutex.into()])?;
        h.builder.build_unconditional_branch(check)?;

        // retain：`Sender.clone()` 增加发送端计数。
        let h = body(channel.retain)?;
        h.lock()?;
        let senders = h.load(self.size_type, SENDERS, "senders")?.into_int_value();
        let senders = h.builder.build_int_add(senders, one, "senders.next")?;
        h.store(SENDERS, senders)?;
        h.unlock()?;
        h.builder.build_return(None)?;

        // release：发送端析构。最后一个发送端唤醒等待的接收端；两端都已析构时释放状态。
        let h = body(channel.release)?;
        h.lock()?;
        let senders = h.load(self.size_type, SENDERS, "senders")?.into_int_value();
        let senders = h.builder.build_int_sub(senders, one, "senders.next")?;
        h.store(SENDERS, senders)?;
        let none_left =
            h.builder
                .build_int_compare(IntPredicate::EQ, senders, zero, "none_left")?;
        let wake = h.block("wake");
        let decided = h.block("decided");
        h.builder
            .build_conditional_branch(none_left, wake, decided)?;
        h.builder.position_at_end(wake);
        let cond = h.field(COND, "cond")?;
        h.call(primitives.cond_broadcast, &[cond.into()])?;
        h.builder.build_unconditional_branch(decided)?;
        h.builder.position_at_end(decided);
        let alive = h
            .load(self.context.i8_type(), ALIVE, "alive")?
            .into_int_value();
        let receiver_gone = h.builder.build_int_compare(
            IntPredicate::EQ,
            alive,
            alive.get_type().const_zero(),
            "receiver_gone",
        )?;
        let last = h.builder.build_and(none_left, receiver_gone, "last")?;
        h.unlock()?;
        let destroy = h.block("destroy");
        let exit = h.block("exit");
        h.builder.build_conditional_branch(last, destroy, exit)?;
        h.builder.position_at_end(destroy);
        h.destroy_and_free(free)?;
        h.builder.build_unconditional_branch(exit)?;
        h.builder.position_at_end(exit);
        h.builder.build_return(None)?;

        // close：接收端析构。拒绝后续 send，摘下剩余节点交给调用方排空；没有发送端时释放状态。
        let h = body(channel.close)?;
        h.lock()?;
        h.store(ALIVE, self.context.i8_type().const_zero())?;
        let list = h.load(pointer, HEAD, "list")?.into_pointer_value();
        h.store(HEAD, null)?;
        h.store(TAIL, null)?;
        let senders = h.load(self.size_type, SENDERS, "senders")?.into_int_value();
        let last = h
            .builder
            .build_int_compare(IntPredicate::EQ, senders, zero, "last")?;
        h.unlock()?;
        let destroy = h.block("destroy");
        let exit = h.block("exit");
        h.builder.build_conditional_branch(last, destroy, exit)?;
        h.builder.position_at_end(destroy);
        h.destroy_and_free(free)?;
        h.builder.build_unconditional_branch(exit)?;
        h.builder.position_at_end(exit);
        h.builder.build_return(Some(&list))?;
        Ok(())
    }

    /// 分配并初始化共享状态，返回 `Channel<T>` 聚合 `{state, state}`。失败按 Abort 合同终止。
    pub(in crate::llvm) fn emit_channel_open(
        &self,
        builder: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        types: &TypeMap<'ctx>,
        channel_type: SsaTypeId,
        name: &str,
    ) -> Result<BasicValueEnum<'ctx>, LlvmAdapterError> {
        let channel = self.channel_runtime()?;
        let state = self.emit_channel_allocation(builder, function, channel.state, name)?;
        let failed = builder
            .build_call(channel.init, &[state.into()], &format!("{name}.init"))?
            .try_as_basic_value();
        let ValueKind::Basic(BasicValueEnum::IntValue(failed)) = failed else {
            return Err(LlvmAdapterError::Build(
                "channel init 未返回状态".to_owned(),
            ));
        };
        self.abort_if(
            builder,
            function,
            failed,
            &format!("{name}.init"),
            AbortMessage::Text("channel creation failed"),
        )?;
        let aggregate = types.basic_type(channel_type)?.into_struct_type();
        let value = builder.build_insert_value(
            aggregate.const_zero(),
            state,
            0,
            &format!("{name}.sender"),
        )?;
        let value = builder.build_insert_value(value, state, 1, name)?;
        Ok(value.into_struct_value().into())
    }

    /// `malloc(sizeof(layout))`，失败按 Abort 合同终止。
    fn emit_channel_allocation(
        &self,
        builder: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        layout: StructType<'ctx>,
        name: &str,
    ) -> Result<PointerValue<'ctx>, LlvmAdapterError> {
        let malloc = self
            .malloc
            .ok_or_else(|| LlvmAdapterError::Build("malloc 未声明".to_owned()))?;
        let size = layout
            .size_of()
            .ok_or_else(|| LlvmAdapterError::Build("channel 布局没有确定大小".to_owned()))?;
        let size = builder.build_int_cast(size, self.size_type, &format!("{name}.size"))?;
        let allocated = match builder
            .build_call(
                malloc,
                &[BasicMetadataValueEnum::from(size)],
                &format!("{name}.allocation"),
            )?
            .try_as_basic_value()
        {
            ValueKind::Basic(BasicValueEnum::PointerValue(pointer)) => pointer,
            _ => {
                return Err(LlvmAdapterError::Build(
                    "malloc 未返回 LLVM pointer".to_owned(),
                ));
            }
        };
        let failed = builder.build_is_null(allocated, &format!("{name}.allocation.failed"))?;
        self.abort_if(
            builder,
            function,
            failed,
            &format!("{name}.allocation"),
            AbortMessage::Text("allocation failed"),
        )?;
        Ok(allocated)
    }

    /// 队列节点 `{next, T}`。
    fn channel_node(
        &self,
        types: &TypeMap<'ctx>,
        element: SsaTypeId,
    ) -> Result<StructType<'ctx>, LlvmAdapterError> {
        Ok(self.context.struct_type(
            &[
                self.context.ptr_type(AddressSpace::default()).into(),
                types.basic_type(element)?,
            ],
            false,
        ))
    }

    /// 把值放进新节点并入队；接收端已析构时析构值、释放节点。返回是否送达（i1）。
    #[allow(clippy::too_many_arguments)]
    pub(in crate::llvm) fn emit_channel_send(
        &self,
        module: &Module,
        builder: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        types: &TypeMap<'ctx>,
        element: SsaTypeId,
        state: PointerValue<'ctx>,
        value: BasicValueEnum<'ctx>,
        name: &str,
    ) -> Result<BasicValueEnum<'ctx>, LlvmAdapterError> {
        let channel = self.channel_runtime()?;
        let node_type = self.channel_node(types, element)?;
        let node =
            self.emit_channel_allocation(builder, function, node_type, &format!("{name}.node"))?;
        let slot = builder.build_struct_gep(node_type, node, 1, &format!("{name}.slot"))?;
        builder.build_store(slot, value)?;
        let delivered = builder
            .build_call(channel.push, &[state.into(), node.into()], name)?
            .try_as_basic_value();
        let ValueKind::Basic(BasicValueEnum::IntValue(delivered)) = delivered else {
            return Err(LlvmAdapterError::Build(
                "channel push 未返回状态".to_owned(),
            ));
        };
        let rejected = self
            .context
            .append_basic_block(function, &format!("{name}.rejected"));
        let done = self
            .context
            .append_basic_block(function, &format!("{name}.done"));
        builder.build_conditional_branch(delivered, done, rejected)?;
        builder.position_at_end(rejected);
        if module.type_ownership(element) == Some(Ownership::MoveOnly) {
            let value =
                builder.build_load(types.basic_type(element)?, slot, &format!("{name}.back"))?;
            self.emit_drop(builder, element, value)?;
        }
        builder.build_call(self.channel_free()?, &[node.into()], "")?;
        builder.build_unconditional_branch(done)?;
        builder.position_at_end(done);
        Ok(delivered.into())
    }

    /// `Sender.clone()`：增加计数，返回同一状态指针。
    pub(in crate::llvm) fn emit_sender_clone(
        &self,
        builder: &Builder<'ctx>,
        state: PointerValue<'ctx>,
    ) -> Result<BasicValueEnum<'ctx>, LlvmAdapterError> {
        builder.build_call(self.channel_runtime()?.retain, &[state.into()], "")?;
        Ok(state.into())
    }

    /// 阻塞取出一个节点；`None` 表示全部发送端已析构且队列为空。返回 `(是否收到, 值)` 所在的块与值，
    /// 由调用方包装为 `T?`。
    #[allow(clippy::too_many_arguments)]
    pub(in crate::llvm) fn emit_channel_receive(
        &self,
        builder: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        types: &TypeMap<'ctx>,
        element: SsaTypeId,
        state: PointerValue<'ctx>,
        wrap: impl FnOnce(BasicValueEnum<'ctx>) -> Result<BasicValueEnum<'ctx>, LlvmAdapterError>,
        null: BasicValueEnum<'ctx>,
        name: &str,
    ) -> Result<BasicValueEnum<'ctx>, LlvmAdapterError> {
        let channel = self.channel_runtime()?;
        let node = builder
            .build_call(channel.pop, &[state.into()], &format!("{name}.node"))?
            .try_as_basic_value();
        let ValueKind::Basic(BasicValueEnum::PointerValue(node)) = node else {
            return Err(LlvmAdapterError::Build(
                "channel pop 未返回节点指针".to_owned(),
            ));
        };
        let empty = builder.build_is_null(node, &format!("{name}.empty"))?;
        let before = builder
            .get_insert_block()
            .ok_or_else(|| LlvmAdapterError::Build("receive 缺少插入块".to_owned()))?;
        let present = self
            .context
            .append_basic_block(function, &format!("{name}.present"));
        let merge = self
            .context
            .append_basic_block(function, &format!("{name}.merge"));
        builder.build_conditional_branch(empty, merge, present)?;
        builder.position_at_end(present);
        let node_type = self.channel_node(types, element)?;
        let slot = builder.build_struct_gep(node_type, node, 1, &format!("{name}.slot"))?;
        let value =
            builder.build_load(types.basic_type(element)?, slot, &format!("{name}.value"))?;
        builder.build_call(self.channel_free()?, &[node.into()], "")?;
        let wrapped = wrap(value)?;
        let present_end = builder
            .get_insert_block()
            .ok_or_else(|| LlvmAdapterError::Build("receive 缺少插入块".to_owned()))?;
        builder.build_unconditional_branch(merge)?;
        builder.position_at_end(merge);
        let phi = builder.build_phi(null.get_type(), name)?;
        phi.add_incoming(&[(&null, before), (&wrapped, present_end)]);
        Ok(phi.as_basic_value())
    }

    /// 端点析构：发送端递减计数；接收端关闭 channel 并按元素类型排空剩余值。
    #[allow(clippy::too_many_arguments)]
    pub(super) fn define_channel_endpoint_drop(
        &self,
        module: &Module,
        types: &TypeMap<'ctx>,
        builder: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        element: SsaTypeId,
        end: crate::ssa::model::ChannelEnd,
        endpoint: BasicValueEnum<'ctx>,
    ) -> Result<(), LlvmAdapterError> {
        let channel = self.channel_runtime()?;
        let state = endpoint.into_pointer_value();
        if end == crate::ssa::model::ChannelEnd::Sender {
            builder.build_call(channel.release, &[state.into()], "")?;
            return Ok(());
        }
        let list = builder
            .build_call(channel.close, &[state.into()], "list")?
            .try_as_basic_value();
        let ValueKind::Basic(BasicValueEnum::PointerValue(list)) = list else {
            return Err(LlvmAdapterError::Build(
                "channel close 未返回节点链".to_owned(),
            ));
        };
        let pointer = self.context.ptr_type(AddressSpace::default());
        let entry = builder
            .get_insert_block()
            .ok_or_else(|| LlvmAdapterError::Build("receiver drop 缺少插入块".to_owned()))?;
        let check = self.context.append_basic_block(function, "drain.check");
        let body = self.context.append_basic_block(function, "drain.body");
        let exit = self.context.append_basic_block(function, "drain.exit");
        builder.build_unconditional_branch(check)?;
        builder.position_at_end(check);
        let node = builder.build_phi(pointer, "node")?;
        let current = node.as_basic_value().into_pointer_value();
        let finished = builder.build_is_null(current, "finished")?;
        builder.build_conditional_branch(finished, exit, body)?;
        builder.position_at_end(body);
        let next = builder.build_load(pointer, current, "next")?;
        if module.type_ownership(element) == Some(Ownership::MoveOnly) {
            let node_type = self.channel_node(types, element)?;
            let slot = builder.build_struct_gep(node_type, current, 1, "slot")?;
            let value = builder.build_load(types.basic_type(element)?, slot, "value")?;
            self.emit_drop(builder, element, value)?;
        }
        builder.build_call(self.channel_free()?, &[current.into()], "")?;
        let body_end = builder
            .get_insert_block()
            .ok_or_else(|| LlvmAdapterError::Build("receiver drop 缺少插入块".to_owned()))?;
        builder.build_unconditional_branch(check)?;
        node.add_incoming(&[(&list, entry), (&next, body_end)]);
        builder.position_at_end(exit);
        Ok(())
    }
}
