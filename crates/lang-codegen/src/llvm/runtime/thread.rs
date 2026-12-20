//! SPEC-0918：受限线程的 POSIX 策略（ADR-0045 第 3 层）与单态启动包（第 2 层）。
//!
//! 启动包 `{T 结果槽, C 闭包}` 的结果槽位于偏移 0（`T` 为 Unit 时没有结果槽），因此 `join`
//! 与隐式 join 只需结果类型即可读取结果。每个闭包类型 `C` 有一份单态入口函数，指针只在
//! `pthread_create` 边界上不透明。
use super::*;
use inkwell::types::StructType;

/// 一个闭包类型的单态线程入口与启动包布局。
#[derive(Clone, Copy)]
pub(super) struct ThreadEntry<'ctx> {
    function: FunctionValue<'ctx>,
    packet: StructType<'ctx>,
    closure_index: u32,
    result: Option<SsaTypeId>,
    size: u64,
}

/// 平台线程原语。
#[derive(Clone, Copy)]
pub(super) struct ThreadPrimitives<'ctx> {
    create: FunctionValue<'ctx>,
    join: FunctionValue<'ctx>,
}

impl<'ctx> ThreadPrimitives<'ctx> {
    /// `int pthread_create(pthread_t *, const pthread_attr_t *, void *(*)(void *), void *)` 与
    /// `int pthread_join(pthread_t, void **)`；`pthread_t` 按 size_t 宽度传递。
    pub(super) fn declare(
        context: &'ctx Context,
        llvm: &LlvmModule<'ctx>,
        size_type: IntType<'ctx>,
    ) -> Self {
        let pointer = context.ptr_type(AddressSpace::default());
        let int = context.i32_type();
        // SPEC-1045：`koven.net.resolve_timed` 可能已在网络运行时里声明同名函数，复用而不另建符号。
        let declare = |name: &str, ty| {
            llvm.get_function(name)
                .unwrap_or_else(|| llvm.add_function(name, ty, None))
        };
        let create = declare(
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
        );
        let join = declare(
            "pthread_join",
            int.fn_type(&[size_type.into(), pointer.into()], false),
        );
        Self { create, join }
    }
}

/// thunk 返回 Unit 时启动包不含结果槽。
fn result_slot(module: &Module, result: SsaTypeId) -> Option<SsaTypeId> {
    (module.type_kind(result) != Some(&SsaTypeKind::Unit)).then_some(result)
}

/// 为每个被 spawn 的闭包类型确定启动包布局并声明入口函数（函数体由
/// [`RuntimeAbi::define_thread_entries`] 生成）。
pub(super) fn declare_entries<'ctx>(
    context: &'ctx Context,
    llvm: &LlvmModule<'ctx>,
    module: &Module,
    types: &TypeMap<'ctx>,
    target: &TargetData,
    closures: &BTreeSet<SsaTypeId>,
    max_buffer_bytes: u64,
) -> Result<BTreeMap<SsaTypeId, ThreadEntry<'ctx>>, LlvmAdapterError> {
    let pointer = context.ptr_type(AddressSpace::default());
    let mut entries = BTreeMap::new();
    for &closure in closures {
        let signature = module.callable_signature(closure).ok_or_else(|| {
            LlvmAdapterError::InvalidSsa("thread spawn 的闭包缺少 callable signature".to_owned())
        })?;
        let result = match signature.returns.as_slice() {
            [] => None,
            [returned] => result_slot(module, *returned),
            _ => {
                return Err(LlvmAdapterError::InvalidSsa(
                    "thread spawn 的闭包返回多个值".to_owned(),
                ));
            }
        };
        let mut fields = Vec::with_capacity(2);
        if let Some(result) = result {
            fields.push(types.basic_type(result)?);
        }
        let closure_index = u32::try_from(fields.len())
            .map_err(|_| LlvmAdapterError::Build("启动包字段数超出 u32".to_owned()))?;
        fields.push(types.basic_type(closure)?);
        let packet = context.struct_type(&fields, false);
        let size = target.get_store_size(&packet).max(1);
        if size > max_buffer_bytes {
            return Err(LlvmAdapterError::Unsupported(
                "thread start packet exceeds pointer index range".to_owned(),
            ));
        }
        let function = llvm.add_function(
            &format!("koven.thread.entry.t{}", closure.index()),
            pointer.fn_type(&[pointer.into()], false),
            Some(Linkage::Internal),
        );
        entries.insert(
            closure,
            ThreadEntry {
                function,
                packet,
                closure_index,
                result,
                size,
            },
        );
    }
    Ok(entries)
}

impl<'ctx> RuntimeAbi<'ctx> {
    fn thread_primitives(&self) -> Result<ThreadPrimitives<'ctx>, LlvmAdapterError> {
        self.threads
            .ok_or_else(|| LlvmAdapterError::Build("pthread 原语未声明".to_owned()))
    }

    /// 入口函数：取出闭包、调用、写结果槽、析构闭包环境，返回 null。
    pub(in crate::llvm) fn define_thread_entries(
        &self,
        module: &Module,
        types: &TypeMap<'ctx>,
    ) -> Result<(), LlvmAdapterError> {
        for (&closure, entry) in &self.thread_entries {
            let block = self.context.append_basic_block(entry.function, "entry");
            let builder = self.context.create_builder();
            builder.position_at_end(block);
            let packet = entry
                .function
                .get_first_param()
                .ok_or_else(|| LlvmAdapterError::Build("线程入口缺少启动包参数".to_owned()))?
                .into_pointer_value();
            let slot = builder.build_struct_gep(
                entry.packet,
                packet,
                entry.closure_index,
                "closure.slot",
            )?;
            let callable = builder.build_load(types.basic_type(closure)?, slot, "closure")?;
            let prepared =
                super::super::closure::prepare(&builder, module, types, closure, callable, "body")?;
            let value =
                super::super::closure::invoke_prepared(&builder, &prepared, &[], "body.result")?;
            if entry.result.is_some() {
                let value = value.ok_or_else(|| {
                    LlvmAdapterError::InvalidSsa("线程 thunk 未返回结果".to_owned())
                })?;
                let target = builder.build_struct_gep(entry.packet, packet, 0, "result.slot")?;
                builder.build_store(target, value)?;
            }
            if module.type_ownership(closure) == Some(Ownership::MoveOnly) {
                self.emit_drop(&builder, closure, callable)?;
            }
            builder.build_return(Some(
                &self.context.ptr_type(AddressSpace::default()).const_null(),
            ))?;
        }
        Ok(())
    }

    /// 分配并填充启动包，启动平台线程；返回 `{句柄, 启动包}`。分配或创建失败按 Abort 合同终止。
    /// `handle_slot` 必须位于函数入口块：循环中的 spawn 复用同一槽，栈不随迭代增长。
    #[allow(clippy::too_many_arguments)]
    pub(in crate::llvm) fn emit_thread_spawn(
        &self,
        builder: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        types: &TypeMap<'ctx>,
        closure: SsaTypeId,
        thread: SsaTypeId,
        callable: BasicValueEnum<'ctx>,
        handle_slot: PointerValue<'ctx>,
        name: &str,
    ) -> Result<BasicValueEnum<'ctx>, LlvmAdapterError> {
        let entry = self.thread_entries.get(&closure).copied().ok_or_else(|| {
            LlvmAdapterError::InvalidSsa("thread spawn 的闭包类型缺少入口函数".to_owned())
        })?;
        let primitives = self.thread_primitives()?;
        let malloc = self
            .malloc
            .ok_or_else(|| LlvmAdapterError::Build("malloc 未声明".to_owned()))?;
        let packet = match builder
            .build_call(
                malloc,
                &[BasicMetadataValueEnum::from(
                    self.size_type.const_int(entry.size, false),
                )],
                &format!("{name}.packet"),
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
        let failed = builder.build_is_null(packet, &format!("{name}.packet.failed"))?;
        self.abort_if(
            builder,
            function,
            failed,
            &format!("{name}.packet"),
            AbortMessage::Text("allocation failed"),
        )?;
        let slot = builder.build_struct_gep(
            entry.packet,
            packet,
            entry.closure_index,
            &format!("{name}.closure.slot"),
        )?;
        builder.build_store(slot, callable)?;
        let pointer = self.context.ptr_type(AddressSpace::default());
        let status = builder
            .build_call(
                primitives.create,
                &[
                    handle_slot.into(),
                    pointer.const_null().into(),
                    entry.function.as_global_value().as_pointer_value().into(),
                    packet.into(),
                ],
                &format!("{name}.status"),
            )?
            .try_as_basic_value();
        let ValueKind::Basic(BasicValueEnum::IntValue(status)) = status else {
            return Err(LlvmAdapterError::Build(
                "pthread_create 未返回整数状态".to_owned(),
            ));
        };
        let failed = builder.build_int_compare(
            IntPredicate::NE,
            status,
            status.get_type().const_zero(),
            &format!("{name}.create.failed"),
        )?;
        self.abort_if(
            builder,
            function,
            failed,
            &format!("{name}.create"),
            AbortMessage::Text("thread creation failed"),
        )?;
        let handle = builder.build_load(self.size_type, handle_slot, &format!("{name}.handle"))?;
        let handle_type = types.basic_type(thread)?.into_struct_type();
        let value = builder.build_insert_value(
            handle_type.const_zero(),
            handle,
            0,
            &format!("{name}.with_handle"),
        )?;
        let value = builder.build_insert_value(value, packet, 1, name)?;
        Ok(value.into_struct_value().into())
    }

    /// 等待线程结束，读取结果（Unit 时为 `None`），释放启动包。
    #[allow(clippy::too_many_arguments)]
    pub(in crate::llvm) fn emit_thread_join(
        &self,
        module: &Module,
        builder: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        types: &TypeMap<'ctx>,
        result: SsaTypeId,
        thread: BasicValueEnum<'ctx>,
        name: &str,
    ) -> Result<Option<BasicValueEnum<'ctx>>, LlvmAdapterError> {
        let primitives = self.thread_primitives()?;
        let thread = thread.into_struct_value();
        let handle = builder.build_extract_value(thread, 0, &format!("{name}.handle"))?;
        let packet = builder
            .build_extract_value(thread, 1, &format!("{name}.packet"))?
            .into_pointer_value();
        let status = builder
            .build_call(
                primitives.join,
                &[
                    handle.into(),
                    self.context
                        .ptr_type(AddressSpace::default())
                        .const_null()
                        .into(),
                ],
                &format!("{name}.status"),
            )?
            .try_as_basic_value();
        let ValueKind::Basic(BasicValueEnum::IntValue(status)) = status else {
            return Err(LlvmAdapterError::Build(
                "pthread_join 未返回整数状态".to_owned(),
            ));
        };
        let failed = builder.build_int_compare(
            IntPredicate::NE,
            status,
            status.get_type().const_zero(),
            &format!("{name}.join.failed"),
        )?;
        self.abort_if(
            builder,
            function,
            failed,
            &format!("{name}.join"),
            AbortMessage::Text("thread join failed"),
        )?;
        // 结果槽位于启动包偏移 0。
        let value = result_slot(module, result)
            .map(|result| -> Result<_, LlvmAdapterError> {
                Ok(builder.build_load(
                    types.basic_type(result)?,
                    packet,
                    &format!("{name}.result"),
                )?)
            })
            .transpose()?;
        let free = self
            .free
            .ok_or_else(|| LlvmAdapterError::Build("free 未声明".to_owned()))?;
        builder.build_call(free, &[packet.into()], "")?;
        Ok(value)
    }

    /// 隐式 join：等待线程结束，析构结果并释放启动包。
    pub(super) fn define_thread_drop(
        &self,
        module: &Module,
        types: &TypeMap<'ctx>,
        builder: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        result: SsaTypeId,
        thread: BasicValueEnum<'ctx>,
    ) -> Result<(), LlvmAdapterError> {
        let value =
            self.emit_thread_join(module, builder, function, types, result, thread, "implicit")?;
        if let Some(value) = value
            && module.type_ownership(result) == Some(Ownership::MoveOnly)
        {
            self.emit_drop(builder, result, value)?;
        }
        Ok(())
    }
}
