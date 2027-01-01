//! Koven heap owner 的系统分配 ABI 与类型定向 drop glue。
pub(crate) mod abort;
mod buffer;
pub(in crate::llvm) use abort::AbortMessage;
pub(crate) mod inline_nullable;
pub(crate) mod map_result;
mod requirements;
use requirements::RuntimeRequirements;
#[cfg(test)]
mod narrow_tests;
#[cfg(test)]
mod output_tests;
mod stdout_write;
pub(in crate::llvm) use stdout_write::StandardStream;
mod channel;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod file;
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(in crate::llvm) use file::ALLOCATION_FAILED as FILE_ALLOCATION_FAILED;
pub(crate) use file::EXIT_MARKER_VARIABLE;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod net;
pub(crate) mod string;
mod thread;

use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
};

use inkwell::{
    AddressSpace, IntPredicate,
    attributes::{Attribute, AttributeLoc},
    builder::Builder,
    context::Context,
    module::{Linkage, Module as LlvmModule},
    targets::TargetData,
    types::IntType,
    values::{
        BasicMetadataValueEnum, BasicValueEnum, FunctionValue, GlobalValue, PointerValue, ValueKind,
    },
};

use crate::ssa::model::{
    ClosureCaptureMode, EntityId, EntityType, FunctionId, Module, Operation, Ownership, SsaTypeId,
    SsaTypeKind, TerminatorKind,
};

use super::{LlvmAdapterError, entry::NativeEntryPlan, tagged, type_map::TypeMap};

pub(super) struct RuntimeAbi<'ctx> {
    context: &'ctx Context,
    size_type: IntType<'ctx>,
    max_buffer_bytes: u64,
    malloc: Option<FunctionValue<'ctx>>,
    abort_helpers: Option<abort::AbortHelpers<'ctx>>,
    /// `  at path:line:column\n` for aborts emitted by the instruction being lowered.
    abort_location: RefCell<Option<String>>,
    write: Option<FunctionValue<'ctx>>,
    stdout_write: Option<FunctionValue<'ctx>>,
    stderr_write: Option<FunctionValue<'ctx>>,
    free: Option<FunctionValue<'ctx>>,
    payload_sizes: BTreeMap<SsaTypeId, u64>,
    shared_allocation_sizes: BTreeMap<SsaTypeId, u64>,
    zst_sentinel: Option<PointerValue<'ctx>>,
    drop_functions: BTreeMap<SsaTypeId, FunctionValue<'ctx>>,
    /// SPEC-0918：平台线程原语与每个闭包类型的单态入口。
    threads: Option<thread::ThreadPrimitives<'ctx>>,
    thread_entries: BTreeMap<SsaTypeId, thread::ThreadEntry<'ctx>>,
    /// SPEC-0919：channel 共享状态布局与内部辅助函数。
    channels: Option<channel::ChannelRuntime<'ctx>>,
    /// SPEC-0926：`koven.io.File` 的宿主 helper。
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    files: Option<file::FileRuntime<'ctx>>,
    /// SPEC-0927：`koven.net` 的宿主 socket helper。
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    nets: Option<net::NetRuntime<'ctx>>,
    /// SPEC-1600：程序查询进程调用名，native wrapper 须记录宿主 argc／argv。
    captures_process_arguments: bool,
}

#[derive(Clone, Default)]
pub(super) struct CAbiRuntimeNeeds {
    pub(super) needs_abort: bool,
    pub(super) needs_allocation: bool,
    pub(super) needs_empty_string: bool,
    pub(super) min_sentinel_alignment: u32,
    pub(super) drop_types: BTreeSet<SsaTypeId>,
}

impl<'ctx> RuntimeAbi<'ctx> {
    pub(super) fn lower(
        context: &'ctx Context,
        llvm: &LlvmModule<'ctx>,
        module: &Module,
        types: &TypeMap<'ctx>,
        target: &TargetData,
        native_entry: Option<NativeEntryPlan>,
        c_abi_needs: CAbiRuntimeNeeds,
    ) -> Result<Self, LlvmAdapterError> {
        let mut requirements = RuntimeRequirements::collect(module, native_entry)?;
        requirements.needs_abort |= c_abi_needs.needs_abort;
        requirements.needs_allocation |= c_abi_needs.needs_allocation;
        requirements.needs_empty_string |= c_abi_needs.needs_empty_string;
        for ty in c_abi_needs.drop_types {
            requirements.collect_drop_type(module, ty)?;
        }
        let pointer = context.ptr_type(AddressSpace::default());
        let size_type = context.ptr_sized_int_type(target, None);
        let index_bits = pointer_index_bits(target)?;
        let max_buffer_bytes = if index_bits >= 64 {
            i64::MAX as u64
        } else {
            (1_u64 << (index_bits - 1)) - 1
        };
        let malloc = requirements.needs_allocation.then(|| {
            llvm.add_function("malloc", pointer.fn_type(&[size_type.into()], false), None)
        });
        let abort = requirements.needs_abort.then(|| {
            let function =
                llvm.add_function("abort", context.void_type().fn_type(&[], false), None);
            add_noreturn_attribute(context, function);
            function
        });
        // Aborts also write their report to stderr (SPEC-0355).
        let write = (requirements.needs_print
            || requirements.needs_abort
            || requirements.needs_stdout_write
            || requirements.needs_stderr_write
            || requirements.needs_file)
            .then(|| {
                llvm.add_function(
                    "write",
                    size_type.fn_type(
                        &[context.i32_type().into(), pointer.into(), size_type.into()],
                        false,
                    ),
                    None,
                )
            });
        let stream_write = |needed: bool, stream| {
            needed
                .then(|| {
                    let write =
                        write.ok_or_else(|| LlvmAdapterError::Build("write 未声明".into()))?;
                    stdout_write::define(context, llvm, size_type, write, stream)
                })
                .transpose()
        };
        let stdout_write = stream_write(requirements.needs_stdout_write, StandardStream::Stdout)?;
        let stderr_write = stream_write(requirements.needs_stderr_write, StandardStream::Stderr)?;
        let abort_helpers = match (abort, write) {
            (Some(abort), Some(write)) => Some(abort::AbortHelpers::define(
                context,
                llvm,
                size_type,
                write,
                abort,
                requirements.needs_threads,
            )?),
            _ => None,
        };
        let free = requirements.needs_free.then(|| {
            llvm.add_function(
                "free",
                context.void_type().fn_type(&[pointer.into()], false),
                None,
            )
        });
        // 在 malloc/free 声明之后定义，helper 复用同名声明而不另建符号。
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        let files = requirements
            .needs_file
            .then(|| {
                let write = write.ok_or_else(|| LlvmAdapterError::Build("write 未声明".into()))?;
                let descriptor_write = stdout_write::define(
                    context,
                    llvm,
                    size_type,
                    write,
                    StandardStream::Descriptor,
                )?;
                file::FileRuntime::define(context, llvm, size_type, descriptor_write)
            })
            .transpose()?;
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        let nets = requirements
            .needs_net
            .then(|| net::NetRuntime::define(context, llvm, size_type))
            .transpose()?;
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        if requirements.needs_net {
            return Err(LlvmAdapterError::Unsupported(
                "networking requires a supported native host".into(),
            ));
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        if requirements.needs_file {
            return Err(LlvmAdapterError::Unsupported(
                "file IO requires a supported native host".into(),
            ));
        }
        let zst_sentinel = if requirements.container_allocations.is_empty()
            && !requirements.needs_allocation
            && !requirements.needs_empty_string
        {
            None
        } else {
            let alignment = requirements
                .container_allocations
                .iter()
                .map(|ty| types.container_layout(*ty))
                .collect::<Result<Vec<_>, _>>()?
                .into_iter()
                .map(|layout| layout.element_alignment)
                .max()
                .unwrap_or(1);
            let global = llvm.add_global(context.i8_type(), None, "koven.zst.sentinel");
            global.set_linkage(Linkage::Private);
            global.set_constant(true);
            global.set_initializer(&context.i8_type().const_zero());
            global.set_alignment(alignment.max(c_abi_needs.min_sentinel_alignment).max(1));
            Some(global.as_pointer_value())
        };

        let mut payload_sizes = BTreeMap::new();
        for owner in requirements.heap_payload_owners {
            let payload = module.heap_payload(owner).ok_or_else(|| {
                LlvmAdapterError::InvalidSsa("heap owner 缺少已定义 payload".to_owned())
            })?;
            let size = if matches!(
                module.type_kind(payload),
                Some(SsaTypeKind::TaggedUnion { .. })
            ) {
                // Box<enum> stores the already-validated tagged value, with no extra wrapper.
                target.get_store_size(&types.basic_type(payload)?)
            } else {
                types.aggregate_layout(target, payload)?.store_size
            };
            if size.max(1) > max_buffer_bytes {
                return Err(LlvmAdapterError::Unsupported(
                    "heap allocation exceeds pointer index range".to_owned(),
                ));
            }
            payload_sizes.insert(owner, size);
        }
        let mut shared_allocation_sizes = BTreeMap::new();
        for owner in requirements.shared_allocated_owners {
            let size = types.shared_control_size(owner)?.max(1);
            if size > max_buffer_bytes {
                return Err(LlvmAdapterError::Unsupported(
                    "shared allocation exceeds pointer index range".to_owned(),
                ));
            }
            shared_allocation_sizes.insert(owner, size);
        }

        let threads = requirements
            .needs_threads
            .then(|| thread::ThreadPrimitives::declare(context, llvm, size_type));
        let thread_entries = thread::declare_entries(
            context,
            llvm,
            module,
            types,
            target,
            &requirements.thread_spawns,
            max_buffer_bytes,
        )?;
        let channels = requirements
            .needs_channels
            .then(|| channel::ChannelRuntime::declare(context, llvm, size_type));
        let mut drop_functions = BTreeMap::new();
        for ty in &requirements.drop_types {
            let parameter = types.basic_type(*ty)?;
            let function = llvm.add_function(
                &format!("koven.drop.t{}", ty.index()),
                context.void_type().fn_type(&[parameter.into()], false),
                Some(Linkage::Internal),
            );
            drop_functions.insert(*ty, function);
        }

        let runtime = Self {
            context,
            size_type,
            max_buffer_bytes,
            malloc,
            abort_helpers,
            abort_location: RefCell::new(None),
            write,
            stdout_write,
            stderr_write,
            free,
            payload_sizes,
            shared_allocation_sizes,
            zst_sentinel,
            drop_functions,
            threads,
            thread_entries,
            channels,
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            files,
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            nets,
            captures_process_arguments: requirements.needs_process_arguments,
        };
        Ok(runtime)
    }

    pub(super) fn free(&self) -> Option<FunctionValue<'ctx>> {
        self.free
    }

    /// SPEC-0926：已定义的文件 helper；缺失表示 requirements 与 SSA 不一致。
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub(in crate::llvm) fn files(&self) -> Result<&file::FileRuntime<'ctx>, LlvmAdapterError> {
        self.files
            .as_ref()
            .ok_or_else(|| LlvmAdapterError::Build("file helpers not defined".into()))
    }

    /// SPEC-1600：程序查询进程调用名时，wrapper 须写入的 argc 与 argv 全局；否则为 None，
    /// wrapper 保持原形态。
    pub(in crate::llvm) fn process_arguments(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<Option<(GlobalValue<'ctx>, GlobalValue<'ctx>)>, LlvmAdapterError> {
        if !self.captures_process_arguments {
            return Ok(None);
        }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if let (Some(argc), Some(argv)) = (
            llvm.get_global(file::PROCESS_ARGC),
            llvm.get_global(file::PROCESS_ARGV),
        ) {
            return Ok(Some((argc, argv)));
        }
        let _ = llvm;
        Err(LlvmAdapterError::Build(
            "process argument globals not defined".into(),
        ))
    }

    /// SPEC-0927：已定义的网络 helper；缺失表示 requirements 与 SSA 不一致。
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub(in crate::llvm) fn nets(&self) -> Result<&net::NetRuntime<'ctx>, LlvmAdapterError> {
        self.nets
            .as_ref()
            .ok_or_else(|| LlvmAdapterError::Build("net helpers not defined".into()))
    }

    pub(super) fn heap_payload_size(&self, owner: SsaTypeId) -> Result<u64, LlvmAdapterError> {
        self.payload_sizes.get(&owner).copied().ok_or_else(|| {
            LlvmAdapterError::InvalidSsa("heap owner 缺少 target-derived payload size".to_owned())
        })
    }

    pub(super) fn allocate(
        &self,
        builder: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        owner: SsaTypeId,
        payload: BasicValueEnum<'ctx>,
        name: &str,
    ) -> Result<PointerValue<'ctx>, LlvmAdapterError> {
        let size = self.heap_payload_size(owner)?;
        let malloc = self
            .malloc
            .ok_or_else(|| LlvmAdapterError::Build("malloc 未声明".to_owned()))?;
        let call = builder.build_call(
            malloc,
            &[BasicMetadataValueEnum::from(
                self.size_type.const_int(size.max(1), false),
            )],
            name,
        )?;
        let allocation = match call.try_as_basic_value() {
            ValueKind::Basic(BasicValueEnum::PointerValue(pointer)) => pointer,
            _ => {
                return Err(LlvmAdapterError::Build(
                    "malloc 未返回 LLVM pointer".to_owned(),
                ));
            }
        };
        let failed = builder.build_is_null(allocation, &format!("{name}.failed"))?;
        let oom = self
            .context
            .append_basic_block(function, &format!("{name}.oom"));
        let initialized = self
            .context
            .append_basic_block(function, &format!("{name}.initialized"));
        builder.build_conditional_branch(failed, oom, initialized)?;

        builder.position_at_end(oom);
        self.emit_abort_with(builder, AbortMessage::Text("allocation failed"))?;

        builder.position_at_end(initialized);
        // Empty payloads still own a unique allocation, but have no bytes to initialize.
        // An empty aggregate store also makes ASan check the invalid endpoint ptr - 1.
        if size != 0 {
            builder.build_store(allocation, payload)?;
        }
        Ok(allocation)
    }

    pub(super) fn emit_drop(
        &self,
        builder: &Builder<'ctx>,
        ty: SsaTypeId,
        value: BasicValueEnum<'ctx>,
    ) -> Result<(), LlvmAdapterError> {
        let function = self.drop_functions.get(&ty).copied().ok_or_else(|| {
            LlvmAdapterError::Unsupported("MoveOnly 类型缺少 LLVM drop glue".to_owned())
        })?;
        builder.build_call(function, &[BasicMetadataValueEnum::from(value)], "")?;
        Ok(())
    }

    pub(super) fn allocate_shared(
        &self,
        builder: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        types: &TypeMap<'ctx>,
        owner: SsaTypeId,
        payload: BasicValueEnum<'ctx>,
        name: &str,
    ) -> Result<PointerValue<'ctx>, LlvmAdapterError> {
        let size = self
            .shared_allocation_sizes
            .get(&owner)
            .copied()
            .ok_or_else(|| {
                LlvmAdapterError::InvalidSsa(
                    "shared allocation 缺少 target-derived size".to_owned(),
                )
            })?;
        let malloc = self
            .malloc
            .ok_or_else(|| LlvmAdapterError::Build("malloc 未声明".to_owned()))?;
        let allocation = match builder
            .build_call(
                malloc,
                &[BasicMetadataValueEnum::from(
                    self.size_type.const_int(size, false),
                )],
                name,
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
        let failed = builder.build_is_null(allocation, &format!("{name}.failed"))?;
        self.abort_if(
            builder,
            function,
            failed,
            name,
            AbortMessage::Text("allocation failed"),
        )?;
        let control = types.shared_control(owner)?;
        let strong = builder.build_struct_gep(control, allocation, 0, &format!("{name}.strong"))?;
        builder.build_store(strong, self.size_type.const_int(1, false))?;
        let value = builder.build_struct_gep(control, allocation, 1, &format!("{name}.payload"))?;
        builder.build_store(value, payload)?;
        Ok(allocation)
    }

    pub(super) fn retain_shared(
        &self,
        builder: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        types: &TypeMap<'ctx>,
        owner_type: SsaTypeId,
        owner: PointerValue<'ctx>,
        name: &str,
    ) -> Result<PointerValue<'ctx>, LlvmAdapterError> {
        let control = types.shared_control(owner_type)?;
        let strong = builder.build_struct_gep(control, owner, 0, &format!("{name}.strong"))?;
        let current = builder
            .build_load(self.size_type, strong, &format!("{name}.current"))?
            .into_int_value();
        let overflow = builder.build_int_compare(
            IntPredicate::EQ,
            current,
            self.size_type.const_all_ones(),
            &format!("{name}.overflow"),
        )?;
        self.abort_if(
            builder,
            function,
            overflow,
            name,
            AbortMessage::Text("reference count overflow"),
        )?;
        let next = builder.build_int_add(
            current,
            self.size_type.const_int(1, false),
            &format!("{name}.next"),
        )?;
        builder.build_store(strong, next)?;
        Ok(owner)
    }

    pub(super) fn shared_payload_place(
        &self,
        builder: &Builder<'ctx>,
        types: &TypeMap<'ctx>,
        owner_type: SsaTypeId,
        owner: PointerValue<'ctx>,
        name: &str,
    ) -> Result<PointerValue<'ctx>, LlvmAdapterError> {
        builder
            .build_struct_gep(types.shared_control(owner_type)?, owner, 1, name)
            .map_err(Into::into)
    }

    pub(super) fn emit_abort(
        &self,
        builder: &Builder<'ctx>,
        message: AbortMessage<'ctx, '_>,
    ) -> Result<(), LlvmAdapterError> {
        self.emit_abort_with(builder, message)
    }

    pub(super) fn emit_print_literal(
        &self,
        llvm: &LlvmModule<'ctx>,
        builder: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        bytes: &[u8],
        name: &str,
    ) -> Result<(), LlvmAdapterError> {
        // verifier 保证字面量以 LF 结尾；LF 由 println helper 统一附加。
        let body = bytes
            .strip_suffix(b"\n")
            .ok_or_else(|| LlvmAdapterError::Build("stdout literal 缺少结尾 LF".to_owned()))?;
        let length = u64::try_from(body.len())
            .map_err(|_| LlvmAdapterError::Build("stdout literal 长度超出 u64".to_owned()))?;
        let constant = self.context.const_string(bytes, false);
        let global = llvm.add_global(constant.get_type(), None, &format!("{name}.bytes"));
        global.set_linkage(Linkage::Private);
        global.set_constant(true);
        global.set_initializer(&constant);
        self.emit_println(
            llvm,
            builder,
            function,
            global.as_pointer_value(),
            self.size_type.const_int(length, false),
            name,
        )
    }

    pub(super) fn size_type(&self) -> IntType<'ctx> {
        self.size_type
    }

    pub(super) fn max_buffer_bytes(&self) -> u64 {
        self.max_buffer_bytes
    }

    /// ADR-0033: empty Strings share the non-null sentinel, so `bytes` is never null.
    pub(super) fn empty_string_bytes(&self) -> Result<PointerValue<'ctx>, LlvmAdapterError> {
        self.zst_sentinel
            .ok_or_else(|| LlvmAdapterError::Build("空 String sentinel 未声明".to_owned()))
    }

    pub(super) fn abort_if(
        &self,
        builder: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        condition: inkwell::values::IntValue<'ctx>,
        name: &str,
        message: AbortMessage<'ctx, '_>,
    ) -> Result<(), LlvmAdapterError> {
        let failed = self
            .context
            .append_basic_block(function, &format!("{name}.abort"));
        let valid = self
            .context
            .append_basic_block(function, &format!("{name}.valid"));
        builder.build_conditional_branch(condition, failed, valid)?;
        builder.position_at_end(failed);
        self.emit_abort_with(builder, message)?;
        builder.position_at_end(valid);
        Ok(())
    }

    pub(super) fn define_drop_functions(
        &self,
        module: &Module,
        types: &TypeMap<'ctx>,
        lookup_function: impl Fn(FunctionId) -> Option<FunctionValue<'ctx>>,
    ) -> Result<(), LlvmAdapterError> {
        for (ty, function) in &self.drop_functions {
            let entry = self.context.append_basic_block(*function, "entry");
            let builder = self.context.create_builder();
            builder.position_at_end(entry);
            let value = function
                .get_first_param()
                .ok_or_else(|| LlvmAdapterError::Build("drop glue 缺少 owner 参数".to_owned()))?;
            match module.type_kind(*ty) {
                Some(SsaTypeKind::Aggregate { .. })
                    if module.presence_payload_type(*ty).is_some() =>
                {
                    self.define_map_result_drop(module, *ty, *function, &builder, value)?;
                }
                Some(SsaTypeKind::Aggregate { fields, .. }) => {
                    let aggregate = value.into_struct_value();
                    for (index, field) in fields.iter().enumerate().rev() {
                        if module.type_ownership(*field) == Some(Ownership::MoveOnly) {
                            let value = builder.build_extract_value(
                                aggregate,
                                index as u32,
                                &format!("field{index}"),
                            )?;
                            self.emit_drop(&builder, *field, value)?;
                        }
                    }
                }
                Some(SsaTypeKind::TaggedUnion { variants, .. }) => {
                    let tagged_value = value.into_struct_value();
                    let tag = builder
                        .build_extract_value(tagged_value, 0, "tag")?
                        .into_int_value();
                    let done = self.context.append_basic_block(*function, "done");
                    let cases = variants
                        .iter()
                        .enumerate()
                        .map(|(index, _)| {
                            (
                                self.context.i32_type().const_int(index as u64, false),
                                self.context
                                    .append_basic_block(*function, &format!("case{index}")),
                            )
                        })
                        .collect::<Vec<_>>();
                    builder.build_switch(tag, done, &cases)?;
                    for (index, (payload, (_, block))) in variants.iter().zip(&cases).enumerate() {
                        builder.position_at_end(*block);
                        let payload_ty = *payload;
                        if module.type_ownership(payload_ty) == Some(Ownership::MoveOnly) {
                            let place = tagged::payload_place(
                                &builder,
                                types,
                                *ty,
                                index,
                                tagged_value,
                                &format!("case{index}.payload"),
                            )?;
                            let payload = builder.build_load(
                                types.basic_type(payload_ty)?,
                                place,
                                &format!("case{index}.value"),
                            )?;
                            self.emit_drop(&builder, payload_ty, payload)?;
                        }
                        builder.build_unconditional_branch(done)?;
                    }
                    builder.position_at_end(done);
                }
                Some(SsaTypeKind::HeapOwner { payload, .. }) => {
                    if let Some(deinit) = module.deinit(*ty) {
                        let deinit = lookup_function(deinit).ok_or_else(|| {
                            LlvmAdapterError::InvalidSsa("deinit body is not declared".to_owned())
                        })?;
                        // The existing Borrow ABI passes a pointer to the owner handle, not
                        // its payload. The readonly body returns before any field is released.
                        let receiver = super::stack_slot::entry_alloca(
                            &builder,
                            types.basic_type(*ty)?,
                            "deinit.receiver",
                        )?;
                        builder.build_store(receiver, value)?;
                        builder.build_call(deinit, &[receiver.into()], "")?;
                    }
                    let payload = payload.ok_or_else(|| {
                        LlvmAdapterError::InvalidSsa(
                            "drop glue 的 heap owner 尚未定义 payload".to_owned(),
                        )
                    })?;
                    if module.type_ownership(payload) == Some(Ownership::MoveOnly) {
                        let owner = value.into_pointer_value();
                        let payload_value =
                            builder.build_load(types.basic_type(payload)?, owner, "payload")?;
                        self.emit_drop(&builder, payload, payload_value)?;
                    }
                    builder.build_call(
                        self.free
                            .ok_or_else(|| LlvmAdapterError::Build("free 未声明".to_owned()))?,
                        &[BasicMetadataValueEnum::from(value)],
                        "",
                    )?;
                }
                Some(SsaTypeKind::SharedOwner { payload, .. }) => {
                    let payload = payload.ok_or_else(|| {
                        LlvmAdapterError::InvalidSsa(
                            "drop glue 的 shared owner 尚未定义 payload".to_owned(),
                        )
                    })?;
                    let owner = value.into_pointer_value();
                    let control = types.shared_control(*ty)?;
                    let strong = builder.build_struct_gep(control, owner, 0, "strong")?;
                    let current = builder
                        .build_load(self.size_type, strong, "strong.current")?
                        .into_int_value();
                    let next = builder.build_int_sub(
                        current,
                        self.size_type.const_int(1, false),
                        "strong.next",
                    )?;
                    builder.build_store(strong, next)?;
                    let release = self.context.append_basic_block(*function, "release");
                    let done = self.context.append_basic_block(*function, "done");
                    let last = builder.build_int_compare(
                        IntPredicate::EQ,
                        next,
                        self.size_type.const_zero(),
                        "strong.last",
                    )?;
                    builder.build_conditional_branch(last, release, done)?;
                    builder.position_at_end(release);
                    if module.type_ownership(payload) == Some(Ownership::MoveOnly) {
                        let place = builder.build_struct_gep(control, owner, 1, "payload.place")?;
                        let payload_value =
                            builder.build_load(types.basic_type(payload)?, place, "payload")?;
                        self.emit_drop(&builder, payload, payload_value)?;
                    }
                    builder.build_call(
                        self.free
                            .ok_or_else(|| LlvmAdapterError::Build("free 未声明".to_owned()))?,
                        &[BasicMetadataValueEnum::from(owner)],
                        "",
                    )?;
                    builder.build_unconditional_branch(done)?;
                    builder.position_at_end(done);
                }
                Some(SsaTypeKind::NullableHandle { inner }) => {
                    let owner = value.into_pointer_value();
                    let drop_inner = self.context.append_basic_block(*function, "non_null");
                    let done = self.context.append_basic_block(*function, "done");
                    let is_null = builder.build_is_null(owner, "is_null")?;
                    builder.build_conditional_branch(is_null, done, drop_inner)?;
                    builder.position_at_end(drop_inner);
                    self.emit_drop(&builder, *inner, owner.into())?;
                    builder.build_unconditional_branch(done)?;
                    builder.position_at_end(done);
                }
                Some(SsaTypeKind::SequentialContainer { element, .. }) => {
                    self.define_container_drop(
                        module,
                        types,
                        &builder,
                        *function,
                        *ty,
                        *element,
                        value.into_struct_value(),
                    )?;
                }
                Some(SsaTypeKind::MapContainer { .. }) => {
                    super::map::drop_owner(
                        self.context,
                        &builder,
                        *function,
                        types,
                        self,
                        module,
                        *ty,
                        value.into_struct_value(),
                    )?;
                }
                Some(SsaTypeKind::StringOwner) => {
                    let string = value.into_struct_value();
                    let bytes = builder
                        .build_extract_value(string, 0, "bytes")?
                        .into_pointer_value();
                    let capacity = builder
                        .build_extract_value(string, 2, "capacity")?
                        .into_int_value();
                    let release = self.context.append_basic_block(*function, "release");
                    let done = self.context.append_basic_block(*function, "done");
                    let owns_buffer = builder.build_int_compare(
                        IntPredicate::NE,
                        capacity,
                        self.size_type.const_zero(),
                        "owns_buffer",
                    )?;
                    builder.build_conditional_branch(owns_buffer, release, done)?;
                    builder.position_at_end(release);
                    builder.build_call(
                        self.free
                            .ok_or_else(|| LlvmAdapterError::Build("free 未声明".to_owned()))?,
                        &[BasicMetadataValueEnum::from(bytes)],
                        "",
                    )?;
                    builder.build_unconditional_branch(done)?;
                    builder.position_at_end(done);
                }
                Some(SsaTypeKind::ConcreteClosure {
                    environment,
                    captures,
                    ..
                }) => {
                    let closure = value.into_struct_value();
                    let environment_value = builder
                        .build_extract_value(closure, 1, "environment")?
                        .into_struct_value();
                    for (index, capture) in captures.iter().enumerate().rev() {
                        if capture.mode == ClosureCaptureMode::Owned
                            && module.type_ownership(capture.ty) == Some(Ownership::MoveOnly)
                        {
                            let captured = builder.build_extract_value(
                                environment_value,
                                index as u32,
                                &format!("capture{index}"),
                            )?;
                            self.emit_drop(&builder, capture.ty, captured)?;
                        }
                    }
                    let _ = environment;
                }
                Some(SsaTypeKind::InlineNullable { inner, niche }) => {
                    self.define_inline_nullable_drop(*inner, *niche, *function, &builder, value)?;
                }
                Some(SsaTypeKind::Thread { result }) => {
                    self.define_thread_drop(module, types, &builder, *function, *result, value)?;
                }
                Some(SsaTypeKind::ChannelEndpoint { element, end }) => {
                    self.define_channel_endpoint_drop(
                        module, types, &builder, *function, *element, *end, value,
                    )?;
                }
                // SPEC-0927：作用域结束时尽力关闭描述符，丢弃结果，不 abort、不输出。
                #[cfg(any(target_os = "macos", target_os = "linux"))]
                Some(SsaTypeKind::NetHandle) => {
                    builder.build_call(
                        self.nets()?.close,
                        &[BasicMetadataValueEnum::from(value)],
                        "net.drop.close",
                    )?;
                }
                // SPEC-1593：同上，文件描述符经 file 运行时的 close helper 尽力关闭。
                Some(SsaTypeKind::FileHandle) => {
                    builder.build_call(
                        self.files()?.close,
                        &[BasicMetadataValueEnum::from(value)],
                        "file.drop.close",
                    )?;
                }
                Some(SsaTypeKind::ZeroSized { .. } | SsaTypeKind::FunctionPointer { .. }) => {}
                _ => {
                    return Err(LlvmAdapterError::Unsupported(
                        "当前 LLVM drop glue 只支持 aggregate 与 heap owner".to_owned(),
                    ));
                }
            }
            builder.build_return(None)?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn define_container_drop(
        &self,
        module: &Module,
        types: &TypeMap<'ctx>,
        builder: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        container: SsaTypeId,
        element: SsaTypeId,
        owner: inkwell::values::StructValue<'ctx>,
    ) -> Result<(), LlvmAdapterError> {
        let layout = types.container_layout(container)?;
        let buffer = builder
            .build_extract_value(owner, 0, "buffer")?
            .into_pointer_value();
        let length = builder
            .build_extract_value(owner, 1, "length")?
            .into_int_value();
        if module.type_ownership(element) == Some(Ownership::MoveOnly) {
            let preheader = builder.get_insert_block().ok_or_else(|| {
                LlvmAdapterError::Build("container drop 缺少 preheader".to_owned())
            })?;
            let loop_header = self.context.append_basic_block(function, "drop.loop");
            let loop_body = self.context.append_basic_block(function, "drop.body");
            let released = self.context.append_basic_block(function, "drop.released");
            builder.build_unconditional_branch(loop_header)?;

            builder.position_at_end(loop_header);
            let remaining_phi = builder.build_phi(self.size_type, "remaining")?;
            remaining_phi.add_incoming(&[(&length, preheader)]);
            let remaining = remaining_phi.as_basic_value().into_int_value();
            let has_element = builder.build_int_compare(
                IntPredicate::NE,
                remaining,
                self.size_type.const_zero(),
                "has_element",
            )?;
            builder.build_conditional_branch(has_element, loop_body, released)?;

            builder.position_at_end(loop_body);
            let index = builder.build_int_sub(
                remaining,
                self.size_type.const_int(1, false),
                "drop.index",
            )?;
            let value = if layout.stride == 0 {
                layout.element.const_zero()
            } else {
                // SAFETY: remaining is non-zero and starts at logical length; decrementing before
                // addressing visits exactly length-1 down to zero inside the allocated buffer.
                // Non-inbounds GEP uses the allocation-checked physical offset.
                let slot =
                    unsafe { builder.build_gep(layout.element, buffer, &[index], "drop.slot")? };
                builder.build_load(layout.element, slot, "drop.element")?
            };
            self.emit_drop(builder, element, value)?;
            let backedge = builder.get_insert_block().ok_or_else(|| {
                LlvmAdapterError::Build("container drop 缺少 backedge".to_owned())
            })?;
            builder.build_unconditional_branch(loop_header)?;
            remaining_phi.add_incoming(&[(&index, backedge)]);
            builder.position_at_end(released);
        }
        if layout.stride != 0 {
            let free_buffer = self.context.append_basic_block(function, "drop.free");
            let done = self.context.append_basic_block(function, "drop.done");
            // MutableList 移空后 size 为 0 但仍持有缓冲区，须按 capacity 判断，与扩容释放旧缓冲同口径；
            // Array/List 的 header 没有 capacity，长度固定，length 即分配的元素数。
            let allocated = if layout.header.count_fields() == 3 {
                builder
                    .build_extract_value(owner, 2, "capacity")?
                    .into_int_value()
            } else {
                length
            };
            let has_allocation = builder.build_int_compare(
                IntPredicate::NE,
                allocated,
                self.size_type.const_zero(),
                "has_allocation",
            )?;
            builder.build_conditional_branch(has_allocation, free_buffer, done)?;
            builder.position_at_end(free_buffer);
            builder.build_call(
                self.free
                    .ok_or_else(|| LlvmAdapterError::Build("free 未声明".to_owned()))?,
                &[BasicMetadataValueEnum::from(buffer)],
                "",
            )?;
            builder.build_unconditional_branch(done)?;
            builder.position_at_end(done);
        }
        Ok(())
    }
}

fn pointer_index_bits(target: &TargetData) -> Result<u32, LlvmAdapterError> {
    let pointer_bits = target
        .get_pointer_byte_size(Some(AddressSpace::default()))
        .checked_mul(8)
        .ok_or_else(|| LlvmAdapterError::Target("target pointer width overflow".to_owned()))?;
    let layout = target.get_data_layout();
    let layout = layout
        .as_str()
        .to_str()
        .map_err(|_| LlvmAdapterError::Target("target DataLayout is not UTF-8".to_owned()))?;
    let index_bits = layout
        .split('-')
        .rfind(|part| part.starts_with("p:") || part.starts_with("p0:"))
        .and_then(|part| part.split(':').nth(4))
        .map(str::parse::<u32>)
        .transpose()
        .map_err(|_| LlvmAdapterError::Target("invalid pointer index width".to_owned()))?
        .unwrap_or(pointer_bits);
    if index_bits == 0 || index_bits > pointer_bits || index_bits > 64 {
        return Err(LlvmAdapterError::Target(
            "unsupported pointer index width".to_owned(),
        ));
    }
    Ok(index_bits)
}

pub(super) fn add_noreturn_attribute(context: &Context, function: FunctionValue<'_>) {
    let kind = Attribute::get_named_enum_kind_id("noreturn");
    if kind != 0 {
        function.add_attribute(
            AttributeLoc::Function,
            context.create_enum_attribute(kind, 0),
        );
    }
}
