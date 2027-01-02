//! Collect exact runtime dependencies from verified SSA without emitting IR.
use super::*;

pub(super) struct RuntimeRequirements {
    pub(super) needs_allocation: bool,
    pub(super) needs_abort: bool,
    pub(super) needs_print: bool,
    pub(super) needs_stdout_write: bool,
    pub(super) needs_stderr_write: bool,
    /// SPEC-0926：任一 `koven.io.File` 原语。
    pub(super) needs_file: bool,
    /// SPEC-1600：`processInvocationName` 原语；native wrapper 须记录宿主 argc／argv。
    /// 只查询工作目录的程序不设此项。
    pub(super) needs_process_arguments: bool,
    /// SPEC-0927：任一 `koven.net` 原语或 `NetHandle` 析构。
    pub(super) needs_net: bool,
    pub(super) needs_free: bool,
    /// ADR-0033: an empty String literal points at the shared non-null sentinel.
    pub(super) needs_empty_string: bool,
    /// SPEC-0918：`pthread_create`/`pthread_join` 与被 spawn 的闭包类型。
    pub(super) needs_threads: bool,
    /// SPEC-0919：channel 共享状态与辅助函数。
    pub(super) needs_channels: bool,
    pub(super) thread_spawns: BTreeSet<SsaTypeId>,
    pub(super) heap_payload_owners: BTreeSet<SsaTypeId>,
    pub(super) shared_allocated_owners: BTreeSet<SsaTypeId>,
    pub(super) container_allocations: BTreeSet<SsaTypeId>,
    pub(super) drop_types: BTreeSet<SsaTypeId>,
}

impl RuntimeRequirements {
    /// SYS-TERM：有文件 runtime 时，abort 报告先调用的终端恢复 helper 名（文件 runtime 定义其函数体）。
    pub(super) fn terminal_restore(&self) -> Option<&'static str> {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if self.needs_file {
            return Some(super::file::RAW_EMERGENCY_RESTORE);
        }
        None
    }

    pub(super) fn collect(
        module: &Module,
        native_entry: Option<NativeEntryPlan>,
    ) -> Result<Self, LlvmAdapterError> {
        let mut requirements = Self {
            needs_allocation: false,
            needs_abort: false,
            needs_print: false,
            needs_stdout_write: false,
            needs_stderr_write: false,
            needs_file: false,
            needs_process_arguments: false,
            needs_net: false,
            needs_free: false,
            needs_empty_string: false,
            needs_threads: false,
            needs_channels: false,
            thread_spawns: BTreeSet::new(),
            heap_payload_owners: BTreeSet::new(),
            shared_allocated_owners: BTreeSet::new(),
            container_allocations: BTreeSet::new(),
            drop_types: BTreeSet::new(),
        };
        for function in &module.functions {
            for instruction in &function.instructions {
                match instruction.operation {
                    Operation::HeapAllocate { owner, .. } => {
                        requirements.needs_allocation = true;
                        requirements.needs_abort = true;
                        requirements.heap_payload_owners.insert(owner);
                    }
                    Operation::BoxUnbox { owner } => {
                        let Some(EntityType::Value(owner_type)) = function
                            .entity(EntityId::Value(owner))
                            .map(|entity| entity.ty)
                        else {
                            return Err(LlvmAdapterError::InvalidSsa(
                                "box unbox 缺少 owning value".to_owned(),
                            ));
                        };
                        requirements.needs_free = true;
                        requirements.heap_payload_owners.insert(owner_type);
                    }
                    Operation::SharedAllocate { owner, .. } => {
                        requirements.needs_allocation = true;
                        requirements.needs_abort = true;
                        requirements.shared_allocated_owners.insert(owner);
                    }
                    Operation::ThreadSpawn { closure } => {
                        let closure_type = function
                            .entity(EntityId::Value(closure))
                            .map(|entity| entity.ty.semantic_type())
                            .ok_or_else(|| {
                                LlvmAdapterError::InvalidSsa("thread spawn 缺少闭包值".to_owned())
                            })?;
                        requirements.needs_threads = true;
                        requirements.needs_allocation = true;
                        requirements.needs_abort = true;
                        requirements.thread_spawns.insert(closure_type);
                        // 入口函数在调用后析构闭包环境。
                        requirements.collect_drop_type(module, closure_type)?;
                    }
                    Operation::ChannelOpen { .. }
                    | Operation::ChannelSend { .. }
                    | Operation::SenderClone { .. }
                    | Operation::ChannelReceive { .. } => {
                        requirements.needs_channels = true;
                        requirements.needs_allocation = true;
                        requirements.needs_abort = true;
                        requirements.needs_free = true;
                        // 被拒绝的 send 析构元素；元素类型来自端点类型。
                        if let Operation::ChannelSend { value, .. } = &instruction.operation {
                            let ty = function
                                .entity(EntityId::Value(*value))
                                .map(|entity| entity.ty.semantic_type())
                                .ok_or_else(|| {
                                    LlvmAdapterError::InvalidSsa("channel send 缺少元素值".to_owned())
                                })?;
                            requirements.collect_drop_type(module, ty)?;
                        }
                    }
                    Operation::ThreadJoin { .. } => {
                        requirements.needs_threads = true;
                        requirements.needs_abort = true;
                        requirements.needs_free = true;
                    }
                    Operation::SharedRetain { .. } | Operation::IntegerRangeSize { .. } => {
                        requirements.needs_abort = true;
                    }
                    Operation::LoanReplace { value, .. } => {
                        let ty = function
                            .entity(EntityId::Value(value))
                            .ok_or_else(|| {
                                LlvmAdapterError::InvalidSsa(
                                    "loan replace 缺少 replacement value".to_owned(),
                                )
                            })?
                            .ty
                            .semantic_type();
                        requirements.collect_drop_type(module, ty)?;
                    }
                    Operation::HeapFieldReplace {
                        receiver, field, ..
                    } => {
                        let owner = match function
                            .entity(EntityId::Loan(receiver))
                            .map(|data| data.ty)
                        {
                            Some(EntityType::Loan { target, .. }) => target,
                            _ => {
                                return Err(LlvmAdapterError::InvalidSsa(
                                    "heap field replace receiver 缺少 loan target".to_owned(),
                                ));
                            }
                        };
                        let field = module
                            .heap_payload(owner)
                            .and_then(|payload| module.aggregate_fields(payload))
                            .and_then(|fields| fields.get(field).copied())
                            .ok_or_else(|| {
                                LlvmAdapterError::InvalidSsa(
                                    "heap field replace 缺少 payload field type".to_owned(),
                                )
                            })?;
                        requirements.collect_drop_type(module, field)?;
                    }
                    Operation::InlineFieldReplace {
                        receiver, field, ..
                    } => {
                        let owner = match function
                            .entity(EntityId::Loan(receiver))
                            .map(|data| data.ty)
                        {
                            Some(EntityType::Loan { target, .. }) => target,
                            _ => {
                                return Err(LlvmAdapterError::InvalidSsa(
                                    "inline field replace receiver 缺少 loan target".to_owned(),
                                ));
                            }
                        };
                        let field = module
                            .aggregate_fields(owner)
                            .and_then(|fields| fields.get(field).copied())
                            .ok_or_else(|| {
                                LlvmAdapterError::InvalidSsa(
                                    "inline field replace 缺少 field type".to_owned(),
                                )
                            })?;
                        requirements.collect_drop_type(module, field)?;
                    }
                    Operation::PrintLiteral { .. } => {
                        requirements.needs_print = true;
                        requirements.needs_abort = true;
                    }
                    Operation::StringLiteral { ref bytes, .. } if bytes.is_empty() => {
                        requirements.needs_empty_string = true;
                    }
                    Operation::StringAppend { owner, .. } => {
                        requirements.needs_allocation = true;
                        requirements.needs_abort = true;
                        let Some(EntityType::Value(ty)) = function.entity(EntityId::Value(owner)).map(|data| data.ty) else {
                            return Err(LlvmAdapterError::InvalidSsa("String append requires an owner".to_owned()));
                        };
                        requirements.collect_drop_type(module, ty)?;
                    }
                    Operation::StringConcat { .. }
                    | Operation::StringFromScalar { .. }
                    | Operation::StringClone { .. }
                    | Operation::StringCopyBytes { .. }
                    | Operation::StringCopySlice { .. } => {
                        requirements.needs_allocation = true;
                        requirements.needs_abort = true;
                    }
                    Operation::StdoutWrite { .. } | Operation::StreamWriteBytes { stderr: false, .. } => {
                        requirements.needs_stdout_write = true;
                    }
                    Operation::StderrWrite { .. } | Operation::StreamWriteBytes { stderr: true, .. } => {
                        requirements.needs_stderr_write = true;
                    }
                    // 逐字节读取在越界时 Abort。
                    Operation::File(call) => {
                        requirements.needs_file = true;
                        requirements.needs_abort = true;
                        requirements.needs_process_arguments |=
                            matches!(call, crate::ssa::model::FileCall::InvocationName { .. });
                    }
                    Operation::Net(_) => {
                        requirements.needs_net = true;
                    }
                    Operation::PrintString { .. } => {
                        requirements.needs_print = true;
                        requirements.needs_abort = true;
                    }
                    Operation::ContainerConstruct { container, .. }
                    | Operation::ContainerGenerate { container, .. }
                    | Operation::ContainerGenerateBorrowed { container, .. } => {
                        requirements.needs_allocation = true;
                        requirements.needs_abort = true;
                        requirements.container_allocations.insert(container);
                    }
                    Operation::StringByteAt { .. } | Operation::RangeConstruct { .. } => {
                        requirements.needs_abort = true;
                    }
                    Operation::ContainerElementPlace { .. }
                    | Operation::RangeElementPlace { .. }
                    // A borrowed wrapper may query a Map without constructing one locally.
                    | Operation::MapRequireValue { .. }
                    | Operation::MapIterationNext { .. }
                    | Operation::MapIterationKeyLoan { .. }
                    | Operation::MapIterationValueLoan { .. } => {
                        requirements.needs_abort = true;
                    }
                    Operation::ContainerAppend { .. }
                    | Operation::ContainerAppendInout { .. }
                    | Operation::ContainerInsertAt { .. } => {
                        requirements.needs_allocation = true;
                        requirements.needs_free = true;
                        requirements.needs_abort = true;
                        let receiver = match instruction.operation {
                            Operation::ContainerAppend { owner, .. }
                            | Operation::ContainerInsertAt { owner, .. } => EntityId::Value(owner),
                            Operation::ContainerAppendInout { loan, .. } => EntityId::Loan(loan),
                            _ => unreachable!("matched append or insert"),
                        };
                        let Some(container) =
                            function.entity(receiver).map(|data| data.ty.semantic_type())
                        else {
                            return Err(LlvmAdapterError::InvalidSsa(
                                "container mutation receiver type is missing".to_owned(),
                            ));
                        };
                        requirements.container_allocations.insert(container);
                        let (_, element) =
                            module.sequential_container(container).ok_or_else(|| {
                                LlvmAdapterError::InvalidSsa("append owner 不是顺序容器".to_owned())
                            })?;
                        requirements.collect_drop_type(module, element)?;
                    }
                    Operation::ContainerClear { owner } => {
                        let container =
                            match function.entity(EntityId::Value(owner)).map(|data| data.ty) {
                                Some(EntityType::Value(ty)) => ty,
                                _ => {
                                    return Err(LlvmAdapterError::InvalidSsa(
                                        "clear owner 缺少 value type".to_owned(),
                                    ));
                                }
                            };
                        let (_, element) =
                            module.sequential_container(container).ok_or_else(|| {
                                LlvmAdapterError::InvalidSsa("clear owner 不是顺序容器".to_owned())
                            })?;
                        requirements.collect_drop_type(module, element)?;
                    }
                    Operation::ContainerMutateInout { loan, kind, .. } => {
                        use crate::ssa::model::MutableListMutationKind as K;
                        let Some(container) = function
                            .entity(EntityId::Loan(loan))
                            .map(|data| data.ty.semantic_type())
                        else {
                            return Err(LlvmAdapterError::InvalidSsa(
                                "container mutate inout loan type is missing".to_owned(),
                            ));
                        };
                        match kind {
                            K::InsertAt => {
                                requirements.needs_allocation = true;
                                requirements.needs_free = true;
                                requirements.needs_abort = true;
                                requirements.container_allocations.insert(container);
                                let (_, element) =
                                    module.sequential_container(container).ok_or_else(|| {
                                        LlvmAdapterError::InvalidSsa(
                                            "insertAt owner 不是顺序容器".to_owned(),
                                        )
                                    })?;
                                requirements.collect_drop_type(module, element)?;
                            }
                            K::Clear => {
                                let (_, element) =
                                    module.sequential_container(container).ok_or_else(|| {
                                        LlvmAdapterError::InvalidSsa(
                                            "clear owner 不是顺序容器".to_owned(),
                                        )
                                    })?;
                                requirements.collect_drop_type(module, element)?;
                            }
                            K::RemoveAt | K::RemoveFirst | K::RemoveLast => {
                                requirements.needs_abort = true;
                            }
                        }
                    }
                    Operation::ContainerRemoveAt { .. }
                    | Operation::ContainerRemoveFirst { .. }
                    | Operation::ContainerRemoveLast { .. }
                    | Operation::ContainerSwap { .. } => {
                        requirements.needs_abort = true;
                    }
                    Operation::ContainerReplace { owner, .. } => {
                        requirements.needs_abort = true;
                        let container =
                            match function.entity(EntityId::Value(owner)).map(|data| data.ty) {
                                Some(EntityType::Value(ty)) => ty,
                                _ => {
                                    return Err(LlvmAdapterError::InvalidSsa(
                                        "replace owner 缺少 value type".to_owned(),
                                    ));
                                }
                            };
                        let (_, element) =
                            module.sequential_container(container).ok_or_else(|| {
                                LlvmAdapterError::InvalidSsa(
                                    "replace owner 不是顺序容器".to_owned(),
                                )
                            })?;
                        requirements.collect_drop_type(module, element)?;
                    }
                    Operation::MapConstruct { .. } => {
                        requirements.needs_allocation = true;
                        requirements.needs_free = true;
                        requirements.needs_abort = true;
                    }
                    Operation::MapPut { .. }
                    | Operation::MapPutInout { .. }
                    | Operation::MapRemove { .. }
                    | Operation::MapRemoveInout { .. } => {
                        let owner = match instruction.operation {
                            Operation::MapPut { owner, .. }
                            | Operation::MapRemove { owner, .. } => EntityId::Value(owner),
                            Operation::MapPutInout { loan, .. }
                            | Operation::MapRemoveInout { loan, .. } => EntityId::Loan(loan),
                            _ => unreachable!(),
                        };
                        requirements.needs_allocation = true;
                        requirements.needs_free = true;
                        requirements.needs_abort = true;
                        let Some(container) =
                            function.entity(owner).map(|data| data.ty.semantic_type())
                        else {
                            return Err(LlvmAdapterError::InvalidSsa(
                                "map mutation owner 缺少类型".to_owned(),
                            ));
                        };
                        let (_, key, value) = module.map_container(container).ok_or_else(|| {
                            LlvmAdapterError::InvalidSsa("map mutation owner 不是 Map".to_owned())
                        })?;
                        // put drops the old entry; remove drops only its key and returns V.
                        // These dependencies exist even if every continuation aborts without Drop.
                        requirements.collect_drop_type(module, key)?;
                        if matches!(
                            instruction.operation,
                            Operation::MapPut { .. } | Operation::MapPutInout { .. }
                        ) {
                            requirements.collect_drop_type(module, value)?;
                        }
                    }
                    Operation::MapGet { .. } | Operation::MapResultUnwrap { .. } => {
                        requirements.needs_abort = true;
                    }
                    Operation::PackScopedOwningCallable { payload } => {
                        let ty = function.entity(EntityId::Value(payload))
                            .ok_or_else(|| LlvmAdapterError::InvalidSsa("missing exact pack payload".to_owned()))?.ty.semantic_type();
                        requirements.collect_drop_type(module, ty)?;
                    }
                    Operation::Drop { owner } => {
                        let ty = match function.entity(EntityId::Value(owner)).map(|data| data.ty) {
                            Some(EntityType::Value(ty)) => ty,
                            _ => {
                                return Err(LlvmAdapterError::InvalidSsa(
                                    "drop operand 缺少 value type".to_owned(),
                                ));
                            }
                        };
                        if matches!(module.type_kind(ty), Some(SsaTypeKind::ScopedOwningCallable)) {
                            // Dispatch actual dispose by the sealed descriptor, not generic drop glue.
                            continue;
                        }
                        requirements.collect_drop_type(module, ty)?;
                    }
                    _ => {}
                }
            }
            if function.blocks.iter().any(|block| {
                matches!(
                    block.terminator.as_ref().map(|terminator| &terminator.kind),
                    Some(TerminatorKind::Abort)
                )
            }) {
                requirements.needs_abort = true;
            }
        }
        if let Some(plan) = native_entry {
            if let Some(arguments) = plan.arguments() {
                requirements.needs_allocation = true;
                requirements.needs_abort = true;
                requirements
                    .container_allocations
                    .insert(arguments.arguments);
                requirements.collect_drop_type(module, arguments.arguments)?;
            }
            if let Some(result) = plan.result() {
                requirements.needs_print = true;
                requirements.collect_drop_type(module, result.carrier)?;
                if let crate::llvm::entry::ResultErrorDisplay::Nominal { string, .. } =
                    result.display
                {
                    requirements.collect_drop_type(module, string)?;
                }
            }
        }
        Ok(requirements)
    }

    pub(super) fn collect_drop_type(
        &mut self,
        module: &Module,
        ty: SsaTypeId,
    ) -> Result<(), LlvmAdapterError> {
        if module.type_ownership(ty) != Some(Ownership::MoveOnly) || !self.drop_types.insert(ty) {
            return Ok(());
        }
        let kernel_kind = match module.type_kind(ty) {
            Some(SsaTypeKind::Aggregate { .. }) => {
                lang_codegen_kernel::runtime_drop_glue_gate::DropGlueTypeKind::Aggregate
            }
            Some(SsaTypeKind::TaggedUnion { .. }) => {
                lang_codegen_kernel::runtime_drop_glue_gate::DropGlueTypeKind::TaggedUnion
            }
            Some(SsaTypeKind::HeapOwner { .. }) => {
                lang_codegen_kernel::runtime_drop_glue_gate::DropGlueTypeKind::HeapOwner
            }
            Some(SsaTypeKind::SharedOwner { .. }) => {
                lang_codegen_kernel::runtime_drop_glue_gate::DropGlueTypeKind::SharedOwner
            }
            Some(SsaTypeKind::NullableHandle { .. }) => {
                lang_codegen_kernel::runtime_drop_glue_gate::DropGlueTypeKind::NullableHandle
            }
            Some(SsaTypeKind::InlineNullable { .. }) => {
                lang_codegen_kernel::runtime_drop_glue_gate::DropGlueTypeKind::InlineNullable
            }
            Some(SsaTypeKind::SequentialContainer { .. }) => {
                lang_codegen_kernel::runtime_drop_glue_gate::DropGlueTypeKind::SequentialContainer
            }
            Some(SsaTypeKind::MapContainer { .. }) => {
                lang_codegen_kernel::runtime_drop_glue_gate::DropGlueTypeKind::MapContainer
            }
            Some(SsaTypeKind::StringOwner) => {
                lang_codegen_kernel::runtime_drop_glue_gate::DropGlueTypeKind::StringOwner
            }
            Some(SsaTypeKind::ScopedOwningCallable) => {
                lang_codegen_kernel::runtime_drop_glue_gate::DropGlueTypeKind::ScopedOwningCallable
            }
            Some(SsaTypeKind::Thread { .. }) => {
                // 隐式 join 需要平台线程原语。
                self.needs_threads = true;
                lang_codegen_kernel::runtime_drop_glue_gate::DropGlueTypeKind::Thread
            }
            Some(SsaTypeKind::ChannelEndpoint { .. }) => {
                self.needs_channels = true;
                lang_codegen_kernel::runtime_drop_glue_gate::DropGlueTypeKind::ChannelEndpoint
            }
            // SPEC-0927：析构安静关闭描述符。
            Some(SsaTypeKind::NetHandle) => {
                self.needs_net = true;
                lang_codegen_kernel::runtime_drop_glue_gate::DropGlueTypeKind::NetHandle
            }
            // SPEC-1593：析构安静关闭文件描述符。
            Some(SsaTypeKind::FileHandle) => {
                self.needs_file = true;
                lang_codegen_kernel::runtime_drop_glue_gate::DropGlueTypeKind::FileHandle
            }
            Some(SsaTypeKind::Opaque { .. }) => {
                lang_codegen_kernel::runtime_drop_glue_gate::DropGlueTypeKind::Opaque
            }
            Some(SsaTypeKind::ZeroSized { .. }) => {
                lang_codegen_kernel::runtime_drop_glue_gate::DropGlueTypeKind::ZeroSized
            }
            Some(SsaTypeKind::FunctionPointer { .. }) => {
                lang_codegen_kernel::runtime_drop_glue_gate::DropGlueTypeKind::FunctionPointer
            }
            Some(SsaTypeKind::CallableView { .. }) => {
                lang_codegen_kernel::runtime_drop_glue_gate::DropGlueTypeKind::CallableView
            }
            Some(SsaTypeKind::ConcreteClosure { .. }) => {
                lang_codegen_kernel::runtime_drop_glue_gate::DropGlueTypeKind::ConcreteClosure
            }
            Some(SsaTypeKind::RangeView { .. }) => {
                lang_codegen_kernel::runtime_drop_glue_gate::DropGlueTypeKind::RangeView
            }
            Some(SsaTypeKind::SharedReference { .. } | SsaTypeKind::ExclusiveReference { .. }) => {
                lang_codegen_kernel::runtime_drop_glue_gate::DropGlueTypeKind::SharedReference
            }
            Some(
                SsaTypeKind::Unit
                | SsaTypeKind::Uninhabited
                | SsaTypeKind::Boolean
                | SsaTypeKind::Char
                | SsaTypeKind::Float32
                | SsaTypeKind::Float64
                | SsaTypeKind::Integer { .. },
            )
            | None => {
                lang_codegen_kernel::runtime_drop_glue_gate::DropGlueTypeKind::PrimitiveOrUnknown
            }
        };
        use lang_codegen_kernel::runtime_drop_glue_gate::{
            DropGlueAction, classify_drop_glue_action, drop_glue_needs_free,
        };
        if drop_glue_needs_free(kernel_kind) {
            self.needs_free = true;
        }
        match classify_drop_glue_action(kernel_kind) {
            DropGlueAction::FreeLeaf | DropGlueAction::NoOp => {}
            DropGlueAction::RecurseNoFree | DropGlueAction::FreeAndRecurse => {
                match module.type_kind(ty) {
                    Some(SsaTypeKind::Aggregate { fields, .. }) => {
                        for field in fields {
                            self.collect_drop_type(module, *field)?;
                        }
                    }
                    Some(SsaTypeKind::TaggedUnion { variants, .. }) => {
                        for payload in variants {
                            self.collect_drop_type(module, *payload)?;
                        }
                    }
                    Some(SsaTypeKind::HeapOwner { payload, .. }) => {
                        let payload = payload.ok_or_else(|| {
                            LlvmAdapterError::InvalidSsa(
                                "drop operand 使用尚未定义 payload 的 heap owner".to_owned(),
                            )
                        })?;
                        self.collect_drop_type(module, payload)?;
                    }
                    Some(SsaTypeKind::SharedOwner { payload, .. }) => {
                        let payload = payload.ok_or_else(|| {
                            LlvmAdapterError::InvalidSsa(
                                "drop operand 使用尚未定义 payload 的 shared owner".to_owned(),
                            )
                        })?;
                        self.collect_drop_type(module, payload)?;
                    }
                    Some(
                        SsaTypeKind::NullableHandle { inner }
                        | SsaTypeKind::InlineNullable { inner, .. },
                    ) => {
                        self.collect_drop_type(module, *inner)?;
                    }
                    Some(SsaTypeKind::SequentialContainer { element, .. }) => {
                        self.collect_drop_type(module, *element)?;
                    }
                    Some(SsaTypeKind::MapContainer { key, value, .. }) => {
                        self.collect_drop_type(module, *key)?;
                        self.collect_drop_type(module, *value)?;
                    }
                    Some(SsaTypeKind::Thread { result }) => {
                        self.collect_drop_type(module, *result)?;
                    }
                    // 接收端析构时排空队列中的元素。
                    Some(SsaTypeKind::ChannelEndpoint { element, .. }) => {
                        self.collect_drop_type(module, *element)?;
                    }
                    Some(SsaTypeKind::ConcreteClosure { captures, .. }) => {
                        for capture in captures {
                            if capture.mode == ClosureCaptureMode::Owned {
                                self.collect_drop_type(module, capture.ty)?;
                            }
                        }
                    }
                    _ => unreachable!("kernel DropGlueAction matches classified SsaTypeKind"),
                }
            }
            DropGlueAction::Unsupported => {
                let reason = match module.type_kind(ty) {
                    Some(SsaTypeKind::ScopedOwningCallable) => {
                        "scoped owning callable has no LLVM drop glue"
                    }
                    _ => "opaque MoveOnly 类型没有可生成的 drop glue",
                };
                return Err(LlvmAdapterError::Unsupported(reason.to_owned()));
            }
            DropGlueAction::InvalidSsa => {
                let reason = match module.type_kind(ty) {
                    Some(
                        SsaTypeKind::RangeView { .. }
                        | SsaTypeKind::SharedReference { .. }
                        | SsaTypeKind::ExclusiveReference { .. },
                    ) => "shared reference cannot enter owned drop glue collection",
                    _ => "Copyable 或未知类型进入 drop glue 收集",
                };
                return Err(LlvmAdapterError::InvalidSsa(reason.to_owned()));
            }
        }
        Ok(())
    }
}
