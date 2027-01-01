//! Native C main wrapper and checked borrowed argv conversion.
//! Explicit Koven entry validation and C ABI process wrapper.

use inkwell::{
    AddressSpace, IntPredicate,
    context::Context,
    module::Module as LlvmModule,
    values::{
        BasicMetadataValueEnum, CallSiteValue, FunctionValue, GlobalValue, IntValue, ValueKind,
    },
};

use crate::ssa::model::{
    EntityId, EntityType, FunctionId, LoanKind, Module, SequentialContainerKind, SsaTypeId,
    SsaTypeKind,
};

use super::super::{
    LlvmAdapterError, container,
    runtime::{self, RuntimeAbi},
    string,
    type_map::TypeMap,
};

use super::process_result::ResultLowering;
pub(crate) use super::process_result::{ResultEntryPlan, ResultErrorDisplay, ScalarErrorDisplay};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BorrowedArguments {
    pub(crate) arguments: SsaTypeId,
    pub(crate) string: SsaTypeId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NativeEntryPlan {
    NoArguments {
        function: FunctionId,
    },
    BorrowedArguments {
        function: FunctionId,
        arguments: SsaTypeId,
        string: SsaTypeId,
    },
    Result {
        function: FunctionId,
        arguments: Option<BorrowedArguments>,
        result: ResultEntryPlan,
    },
}

impl NativeEntryPlan {
    pub(crate) const fn function(self) -> FunctionId {
        match self {
            Self::NoArguments { function }
            | Self::BorrowedArguments { function, .. }
            | Self::Result { function, .. } => function,
        }
    }

    pub(crate) const fn arguments(self) -> Option<BorrowedArguments> {
        match self {
            Self::NoArguments { .. } => None,
            Self::BorrowedArguments {
                arguments, string, ..
            } => Some(BorrowedArguments { arguments, string }),
            Self::Result { arguments, .. } => arguments,
        }
    }

    pub(crate) const fn result(self) -> Option<ResultEntryPlan> {
        match self {
            Self::Result { result, .. } => Some(result),
            _ => None,
        }
    }
}

impl From<FunctionId> for NativeEntryPlan {
    fn from(function: FunctionId) -> Self {
        Self::NoArguments { function }
    }
}

pub(crate) fn validate(module: &Module, plan: NativeEntryPlan) -> Result<(), LlvmAdapterError> {
    let entry = plan.function();
    if entry.module() != module.id {
        return Err(LlvmAdapterError::InvalidEntry(
            "native entry belongs to another SSA module".to_owned(),
        ));
    }
    let function = module.function(entry).ok_or_else(|| {
        LlvmAdapterError::InvalidEntry("native entry function does not exist".to_owned())
    })?;
    let entry_block = function.blocks.first().ok_or_else(|| {
        LlvmAdapterError::InvalidEntry("native entry function has no entry block".to_owned())
    })?;
    let valid_return = if let Some(result) = plan.result() {
        function.return_types == [result.carrier]
    } else {
        function.return_types.is_empty()
    };
    if function.never_returns || !valid_return {
        return Err(LlvmAdapterError::InvalidEntry(
            "native entry return type disagrees with its wrapper plan".to_owned(),
        ));
    }
    match plan.arguments() {
        None if entry_block.parameters.is_empty() => {}
        None => {
            return Err(LlvmAdapterError::InvalidEntry(
                "native entry must not have parameters".to_owned(),
            ));
        }
        Some(BorrowedArguments { arguments, string }) => {
            let parameter = match entry_block.parameters.as_slice() {
                [parameter @ EntityId::Loan(_)] => *parameter,
                _ => return Err(invalid_borrowed_arguments()),
            };
            if module.type_kind(string) != Some(&SsaTypeKind::StringOwner)
                || module.sequential_container(arguments)
                    != Some((SequentialContainerKind::Array, string))
                || function.entity(parameter).map(|entity| entity.ty)
                    != Some(EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: arguments,
                    })
            {
                return Err(invalid_borrowed_arguments());
            }
        }
    }
    Ok(())
}

fn invalid_borrowed_arguments() -> LlvmAdapterError {
    LlvmAdapterError::InvalidEntry(
        "parameterized native entry must borrow exactly Array<String>".to_owned(),
    )
}

pub(in crate::llvm) fn define_wrapper<'ctx>(
    context: &'ctx Context,
    module: &LlvmModule<'ctx>,
    target: FunctionValue<'ctx>,
    plan: NativeEntryPlan,
    declared: impl Fn(FunctionId) -> Option<FunctionValue<'ctx>>,
    types: &TypeMap<'ctx>,
    runtime: &RuntimeAbi<'ctx>,
) -> Result<(), LlvmAdapterError> {
    if module.get_function("main").is_some() {
        return Err(LlvmAdapterError::InvalidEntry(
            "LLVM module already declares native main".to_owned(),
        ));
    }
    // SPEC-1600：runtime 只在程序查询进程调用名时定义 argc／argv 全局；此时零参数入口也
    // 接收宿主 argc／argv 以便记录，否则 wrapper 保持原形态。
    let process_arguments = module
        .get_global(runtime::PROCESS_ARGC)
        .zip(module.get_global(runtime::PROCESS_ARGV));
    let wrapper_type = match (plan.arguments(), process_arguments) {
        (None, None) => context.i32_type().fn_type(&[], false),
        _ => context.i32_type().fn_type(
            &[
                context.i32_type().into(),
                context.ptr_type(inkwell::AddressSpace::default()).into(),
            ],
            false,
        ),
    };
    let wrapper = module.add_function("main", wrapper_type, None);
    let result = plan
        .result()
        .map(|plan| ResultLowering::bind(plan, declared))
        .transpose()?;
    if let Some(BorrowedArguments { arguments, string }) = plan.arguments() {
        define_borrowed_arguments_wrapper(
            context,
            module,
            wrapper,
            target,
            arguments,
            string,
            result,
            types,
            runtime,
            process_arguments,
        )?;
    } else {
        let block = context.append_basic_block(wrapper, "entry");
        let builder = context.create_builder();
        builder.position_at_end(block);
        record_process_arguments(&builder, wrapper, process_arguments)?;
        let value =
            builder.build_call(target, &[], if result.is_some() { "result" } else { "" })?;
        let status = finish(module, &builder, wrapper, types, runtime, result, value)?;
        builder.build_return(Some(&status))?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn define_borrowed_arguments_wrapper<'ctx>(
    context: &'ctx Context,
    module: &LlvmModule<'ctx>,
    wrapper: FunctionValue<'ctx>,
    target: FunctionValue<'ctx>,
    arguments: SsaTypeId,
    string_type: SsaTypeId,
    result: Option<ResultLowering<'ctx>>,
    types: &TypeMap<'ctx>,
    runtime: &RuntimeAbi<'ctx>,
    process_arguments: Option<(GlobalValue<'ctx>, GlobalValue<'ctx>)>,
) -> Result<(), LlvmAdapterError> {
    let builder = context.create_builder();
    let entry = context.append_basic_block(wrapper, "entry");
    let preflight_header = context.append_basic_block(wrapper, "argv.preflight");
    let preflight_body = context.append_basic_block(wrapper, "argv.preflight.body");
    let allocate = context.append_basic_block(wrapper, "argv.allocate");
    let construct_header = context.append_basic_block(wrapper, "argv.construct");
    let construct_body = context.append_basic_block(wrapper, "argv.construct.body");
    let construct_empty = context.append_basic_block(wrapper, "argv.construct.empty");
    let construct_copy = context.append_basic_block(wrapper, "argv.construct.copy");
    let construct_store = context.append_basic_block(wrapper, "argv.construct.store");
    let call = context.append_basic_block(wrapper, "argv.call");
    let failure = context.append_basic_block(wrapper, "argv.invalid");

    let argc = wrapper
        .get_nth_param(0)
        .expect("validated wrapper argc")
        .into_int_value();
    let argv = wrapper
        .get_nth_param(1)
        .expect("validated wrapper argv")
        .into_pointer_value();
    let zero32 = context.i32_type().const_zero();
    let one32 = context.i32_type().const_int(1, false);
    let pointer = context.ptr_type(AddressSpace::default());
    let size = runtime.size_type();
    let strlen = module.get_function("strlen").unwrap_or_else(|| {
        module.add_function("strlen", size.fn_type(&[pointer.into()], false), None)
    });
    let utf8 = super::super::utf8::define_error_offset(context, module, size)?;

    builder.position_at_end(entry);
    record_process_arguments(&builder, wrapper, process_arguments)?;
    let negative = builder.build_int_compare(IntPredicate::SLT, argc, zero32, "argc.negative")?;
    let has_arguments =
        builder.build_int_compare(IntPredicate::SGT, argc, one32, "argc.has_args")?;
    let argv_null = builder.build_is_null(argv, "argv.null")?;
    let missing_argv = builder.build_and(has_arguments, argv_null, "argv.missing")?;
    let invalid = builder.build_or(negative, missing_argv, "argv.invalid")?;
    builder.build_conditional_branch(invalid, failure, preflight_header)?;

    builder.position_at_end(preflight_header);
    let preflight_index = builder.build_phi(context.i32_type(), "argv.preflight.index")?;
    preflight_index.add_incoming(&[(&one32, entry)]);
    let index = preflight_index.as_basic_value().into_int_value();
    let remains =
        builder.build_int_compare(IntPredicate::SLT, index, argc, "argv.preflight.remains")?;
    builder.build_conditional_branch(remains, preflight_body, allocate)?;

    builder.position_at_end(preflight_body);
    let item = load_argv_item(context, &builder, argv, index, "argv.preflight.item")?;
    let item_null = builder.build_is_null(item, "argv.item.null")?;
    let item_valid = context.append_basic_block(wrapper, "argv.preflight.item_valid");
    builder.build_conditional_branch(item_null, failure, item_valid)?;
    builder.position_at_end(item_valid);
    let length = call_int(&builder, strlen, &[item.into()], "argv.preflight.length")?;
    // Reject before UTF-8 traversal or allocation: argv failure is operational, not Abort.
    let length_exceeded = builder.build_int_compare(
        IntPredicate::UGT,
        length,
        size.const_int(lang_frontend::type_checking::MAX_STRING_BYTE_LENGTH, false),
        "argv.length_exceeded",
    )?;
    let length_valid = context.append_basic_block(wrapper, "argv.preflight.length_valid");
    builder.build_conditional_branch(length_exceeded, failure, length_valid)?;
    builder.position_at_end(length_valid);
    let error_offset = call_int(
        &builder,
        utf8,
        &[item.into(), length.into()],
        "argv.preflight.utf8",
    )?;
    let valid = builder.build_int_compare(
        IntPredicate::EQ,
        error_offset,
        size.const_all_ones(),
        "argv.preflight.valid_utf8",
    )?;
    let advance = context.append_basic_block(wrapper, "argv.preflight.advance");
    builder.build_conditional_branch(valid, advance, failure)?;
    builder.position_at_end(advance);
    let next = builder.build_int_add(index, one32, "argv.preflight.next")?;
    builder.build_unconditional_branch(preflight_header)?;
    preflight_index.add_incoming(&[(&next, advance)]);

    builder.position_at_end(allocate);
    let count32 = builder.build_int_sub(argc, one32, "argv.count.raw")?;
    let nonnegative_count = builder
        .build_select(has_arguments, count32, zero32, "argv.count")?
        .into_int_value();
    let count = builder.build_int_z_extend(nonnegative_count, size, "argv.count.size")?;
    let layout = types.container_layout(arguments)?;
    let buffer = runtime.allocate_buffer(
        module,
        &builder,
        wrapper,
        count,
        layout.stride,
        "argv.array",
    )?;
    let allocated = builder.get_insert_block().ok_or_else(|| {
        LlvmAdapterError::Build("argv Array allocation 缺少 ready block".to_owned())
    })?;
    builder.build_unconditional_branch(construct_header)?;
    builder.position_at_end(construct_header);
    let construct_index = builder.build_phi(context.i32_type(), "argv.construct.index")?;
    construct_index.add_incoming(&[(&one32, allocated)]);
    let current = construct_index.as_basic_value().into_int_value();
    let construct_remains =
        builder.build_int_compare(IntPredicate::SLT, current, argc, "argv.construct.remains")?;
    builder.build_conditional_branch(construct_remains, construct_body, call)?;

    builder.position_at_end(construct_body);
    let source = load_argv_item(context, &builder, argv, current, "argv.source")?;
    let length = call_int(&builder, strlen, &[source.into()], "argv.length")?;
    let empty =
        builder.build_int_compare(IntPredicate::EQ, length, size.const_zero(), "argv.empty")?;
    builder.build_conditional_branch(empty, construct_empty, construct_copy)?;

    let llvm_string = types.basic_type(string_type)?.into_struct_type();
    builder.position_at_end(construct_empty);
    let empty_owner = string::build_owner(
        &builder,
        llvm_string,
        runtime.empty_string_bytes()?,
        length,
        size.const_zero(),
        "argv.string.empty",
    )?;
    builder.build_unconditional_branch(construct_store)?;
    let empty_block = builder.get_insert_block().expect("empty block");

    builder.position_at_end(construct_copy);
    let allocation = runtime.allocate_string_bytes(&builder, wrapper, length, "argv.string")?;
    builder.build_memcpy(allocation, 1, source, 1, length)?;
    let owned = string::build_owner(
        &builder,
        llvm_string,
        allocation,
        length,
        length,
        "argv.string",
    )?;
    builder.build_unconditional_branch(construct_store)?;
    let copy_block = builder.get_insert_block().expect("copy block");

    builder.position_at_end(construct_store);
    let owner = builder.build_phi(llvm_string, "argv.string.owner")?;
    owner.add_incoming(&[(&empty_owner, empty_block), (&owned, copy_block)]);
    let element_index = builder.build_int_sub(current, one32, "argv.element.index")?;
    // SAFETY: current ranges from 1 through argc-1, while buffer was allocated for argc-1
    // elements, so subtracting one yields an in-bounds destination in source order.
    let slot = unsafe {
        builder.build_in_bounds_gep(
            layout.element,
            buffer,
            &[builder.build_int_z_extend(element_index, size, "argv.element.size")?],
            "argv.element",
        )?
    };
    builder.build_store(slot, owner.as_basic_value())?;
    let next = builder.build_int_add(current, one32, "argv.construct.next")?;
    builder.build_unconditional_branch(construct_header)?;
    construct_index.add_incoming(&[(&next, construct_store)]);

    builder.position_at_end(call);
    let array = container::build_header(&builder, layout.header, buffer, count, "argv.owner")?;
    let owner_slot =
        super::super::stack_slot::entry_alloca(&builder, layout.header, "argv.owner.slot")?;
    builder.build_store(owner_slot, array)?;
    let value = builder.build_call(
        target,
        &[BasicMetadataValueEnum::from(owner_slot)],
        if result.is_some() { "result" } else { "" },
    )?;
    let status = finish(module, &builder, wrapper, types, runtime, result, value)?;
    runtime.emit_drop(&builder, arguments, array.into())?;
    builder.build_return(Some(&status))?;

    builder.position_at_end(failure);
    builder.build_return(Some(&one32))?;
    Ok(())
}

/// SPEC-1600：在调用 Koven 入口之前把宿主 argc／argv 原样存入 runtime 全局；不复制、不校验，
/// argv[0] 的存在性与编码由查询时判定。
fn record_process_arguments<'ctx>(
    builder: &inkwell::builder::Builder<'ctx>,
    wrapper: FunctionValue<'ctx>,
    process_arguments: Option<(GlobalValue<'ctx>, GlobalValue<'ctx>)>,
) -> Result<(), LlvmAdapterError> {
    let Some((argc, argv)) = process_arguments else {
        return Ok(());
    };
    let count = wrapper.get_nth_param(0).ok_or_else(|| {
        LlvmAdapterError::InvalidEntry("process wrapper is missing argc".to_owned())
    })?;
    let vector = wrapper.get_nth_param(1).ok_or_else(|| {
        LlvmAdapterError::InvalidEntry("process wrapper is missing argv".to_owned())
    })?;
    builder.build_store(argc.as_pointer_value(), count)?;
    builder.build_store(argv.as_pointer_value(), vector)?;
    Ok(())
}

fn finish<'ctx>(
    module: &LlvmModule<'ctx>,
    builder: &inkwell::builder::Builder<'ctx>,
    wrapper: FunctionValue<'ctx>,
    types: &TypeMap<'ctx>,
    runtime: &RuntimeAbi<'ctx>,
    result: Option<ResultLowering<'ctx>>,
    value: CallSiteValue<'ctx>,
) -> Result<IntValue<'ctx>, LlvmAdapterError> {
    let Some(plan) = result else {
        return Ok(module.get_context().i32_type().const_zero());
    };
    let ValueKind::Basic(inkwell::values::BasicValueEnum::StructValue(owner)) =
        value.try_as_basic_value()
    else {
        return Err(LlvmAdapterError::InvalidEntry(
            "native Result entry must return a tagged value".to_owned(),
        ));
    };
    super::process_result::finish(module, builder, wrapper, types, runtime, plan, owner)
}

fn load_argv_item<'ctx>(
    context: &'ctx Context,
    builder: &inkwell::builder::Builder<'ctx>,
    argv: inkwell::values::PointerValue<'ctx>,
    index: IntValue<'ctx>,
    name: &str,
) -> Result<inkwell::values::PointerValue<'ctx>, LlvmAdapterError> {
    // SAFETY: the process ABI guarantees argv has argc entries; callers dominate this access with
    // 1 <= index < argc and reject a null argv whenever such an entry exists.
    let slot = unsafe {
        builder.build_in_bounds_gep(
            context.ptr_type(AddressSpace::default()),
            argv,
            &[index],
            name,
        )?
    };
    Ok(builder
        .build_load(context.ptr_type(AddressSpace::default()), slot, name)?
        .into_pointer_value())
}

fn call_int<'ctx>(
    builder: &inkwell::builder::Builder<'ctx>,
    function: FunctionValue<'ctx>,
    arguments: &[BasicMetadataValueEnum<'ctx>],
    name: &str,
) -> Result<IntValue<'ctx>, LlvmAdapterError> {
    match builder
        .build_call(function, arguments, name)?
        .try_as_basic_value()
    {
        ValueKind::Basic(value) => Ok(value.into_int_value()),
        ValueKind::Instruction(_) => Err(LlvmAdapterError::Build(format!(
            "{name} did not return an integer"
        ))),
    }
}
