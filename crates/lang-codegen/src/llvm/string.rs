//! UTF-8 String owner 的 LLVM 值布局与字节级 primitive lowering。

use inkwell::{
    IntPredicate,
    builder::Builder,
    context::Context,
    module::{Linkage, Module as LlvmModule},
    values::{FunctionValue, IntValue, PointerValue, StructValue},
};

use crate::ssa::model::SsaTypeId;
use lang_frontend::type_checking::MAX_STRING_BYTE_LENGTH;

use super::{LlvmAdapterError, runtime::RuntimeAbi, type_map::TypeMap};

mod process_result;

#[derive(Clone, Copy)]
pub(super) struct StringView<'ctx> {
    bytes: PointerValue<'ctx>,
    length: IntValue<'ctx>,
}

impl<'ctx> StringView<'ctx> {
    /// The caller has proved readable, valid UTF-8 storage within the String length limit.
    pub(super) const fn from_valid_utf8(bytes: PointerValue<'ctx>, length: IntValue<'ctx>) -> Self {
        Self { bytes, length }
    }

    pub(super) const fn bytes(self) -> PointerValue<'ctx> {
        self.bytes
    }

    pub(super) const fn length(self) -> IntValue<'ctx> {
        self.length
    }
}

pub(super) fn view<'ctx>(
    builder: &Builder<'ctx>,
    value: StructValue<'ctx>,
    name: &str,
) -> Result<StringView<'ctx>, LlvmAdapterError> {
    Ok(StringView {
        bytes: builder
            .build_extract_value(value, 0, &format!("{name}.bytes"))?
            .into_pointer_value(),
        length: builder
            .build_extract_value(value, 1, &format!("{name}.length"))?
            .into_int_value(),
    })
}

pub(super) fn literal<'ctx>(
    llvm: &LlvmModule<'ctx>,
    builder: &Builder<'ctx>,
    types: &TypeMap<'ctx>,
    runtime: &RuntimeAbi<'ctx>,
    string: SsaTypeId,
    bytes: &[u8],
    name: &str,
) -> Result<StructValue<'ctx>, LlvmAdapterError> {
    let string_type = types.basic_type(string)?.into_struct_type();
    let text = literal_view(llvm, runtime, bytes, name)?;
    build_owner(
        builder,
        string_type,
        text.bytes(),
        text.length(),
        runtime.size_type().const_zero(),
        name,
    )
}

fn literal_view<'ctx>(
    llvm: &LlvmModule<'ctx>,
    runtime: &RuntimeAbi<'ctx>,
    bytes: &[u8],
    name: &str,
) -> Result<StringView<'ctx>, LlvmAdapterError> {
    let pointer = if bytes.is_empty() {
        runtime.empty_string_bytes()?
    } else {
        let constant = llvm.get_context().const_string(bytes, false);
        let global = llvm.add_global(constant.get_type(), None, &format!("{name}.bytes"));
        global.set_linkage(Linkage::Private);
        global.set_constant(true);
        global.set_initializer(&constant);
        global.as_pointer_value()
    };
    let length = u64::try_from(bytes.len())
        .map_err(|_| LlvmAdapterError::Build("String literal 长度超出 u64".to_owned()))?;
    Ok(StringView::from_valid_utf8(
        pointer,
        runtime.size_type().const_int(length, false),
    ))
}

pub(super) fn boolean_view<'ctx>(
    llvm: &LlvmModule<'ctx>,
    builder: &Builder<'ctx>,
    runtime: &RuntimeAbi<'ctx>,
    value: IntValue<'ctx>,
    name: &str,
) -> Result<StringView<'ctx>, LlvmAdapterError> {
    let yes = literal_view(llvm, runtime, b"true", &format!("{name}.true"))?;
    let no = literal_view(llvm, runtime, b"false", &format!("{name}.false"))?;
    let bytes = builder
        .build_select(value, yes.bytes(), no.bytes(), &format!("{name}.bytes"))?
        .into_pointer_value();
    let length = builder
        .build_select(value, yes.length(), no.length(), &format!("{name}.length"))?
        .into_int_value();
    Ok(StringView::from_valid_utf8(bytes, length))
}

pub(super) fn from_char<'ctx>(
    builder: &Builder<'ctx>,
    function: FunctionValue<'ctx>,
    runtime: &RuntimeAbi<'ctx>,
    string_type: inkwell::types::StructType<'ctx>,
    scalar: IntValue<'ctx>,
    name: &str,
) -> Result<StructValue<'ctx>, LlvmAdapterError> {
    let (bytes, width) = encode_char(builder, scalar)?;
    let capacity = runtime.size_type().const_int(4, false);
    let length = builder.build_int_cast(width, runtime.size_type(), "char.utf8.length")?;
    let allocation = runtime.allocate_string_bytes(builder, function, capacity, name)?;
    builder.build_store(allocation, bytes)?;
    build_owner(builder, string_type, allocation, length, capacity, name)
}

fn encode_char<'ctx>(
    builder: &Builder<'ctx>,
    scalar: IntValue<'ctx>,
) -> Result<(inkwell::values::ArrayValue<'ctx>, IntValue<'ctx>), LlvmAdapterError> {
    let int = scalar.get_type();
    let constant = |value| int.const_int(value, false);
    let mut width = constant(1);
    let mut prefix = constant(0);
    for (threshold, next_width, next_prefix) in
        [(0x7f, 2, 0xc0), (0x7ff, 3, 0xe0), (0xffff, 4, 0xf0)]
    {
        let wider = builder.build_int_compare(
            IntPredicate::UGT,
            scalar,
            constant(threshold),
            "char.utf8.wider",
        )?;
        width = builder
            .build_select(wider, constant(next_width), width, "char.utf8.width")?
            .into_int_value();
        prefix = builder
            .build_select(wider, constant(next_prefix), prefix, "char.utf8.prefix")?
            .into_int_value();
    }

    // Char is a verified Unicode scalar. Emit its significant six-bit groups
    // in order. Bytes past the chosen width stay outside the String view.
    let byte = int.get_context().i8_type();
    let mut bytes = byte.array_type(4).const_zero();
    let mut groups = width;
    for index in 0..4 {
        let has_group = builder.build_int_compare(
            IntPredicate::NE,
            groups,
            constant(0),
            "char.utf8.has_group",
        )?;
        let preceding = builder.build_int_sub(groups, constant(1), "char.utf8.preceding")?;
        groups = builder
            .build_select(has_group, preceding, constant(0), "char.utf8.groups")?
            .into_int_value();
        let shift = builder.build_int_mul(groups, constant(6), "char.utf8.shift")?;
        let payload = builder.build_right_shift(scalar, shift, false, "char.utf8.payload")?;
        let (payload, tag) = if index == 0 {
            (payload, prefix)
        } else {
            (
                builder.build_and(payload, constant(0x3f), "char.utf8.continuation")?,
                constant(0x80),
            )
        };
        let encoded = builder.build_or(payload, tag, "char.utf8.encoded")?;
        let encoded = builder.build_int_truncate(encoded, byte, "char.utf8.byte")?;
        bytes = builder
            .build_insert_value(bytes, encoded, index, "char.utf8.bytes")?
            .into_array_value();
    }
    Ok((bytes, width))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn concat<'ctx>(
    context: &'ctx Context,
    builder: &Builder<'ctx>,
    function: FunctionValue<'ctx>,
    runtime: &RuntimeAbi<'ctx>,
    string_type: inkwell::types::StructType<'ctx>,
    left: StringView<'ctx>,
    right: StringView<'ctx>,
    name: &str,
) -> Result<StructValue<'ctx>, LlvmAdapterError> {
    let length =
        checked_concat_length(builder, function, runtime, left.length, right.length, name)?;
    let before_empty = builder
        .get_insert_block()
        .ok_or_else(|| LlvmAdapterError::Build("String concat 缺少 preheader".to_owned()))?;
    let empty = context.append_basic_block(function, &format!("{name}.empty"));
    let allocate = context.append_basic_block(function, &format!("{name}.allocate"));
    let ready = context.append_basic_block(function, &format!("{name}.ready"));
    let is_empty = builder.build_int_compare(
        IntPredicate::EQ,
        length,
        runtime.size_type().const_zero(),
        &format!("{name}.is_empty"),
    )?;
    builder.build_conditional_branch(is_empty, empty, allocate)?;

    builder.position_at_end(empty);
    let empty_value = build_owner(
        builder,
        string_type,
        runtime.empty_string_bytes()?,
        length,
        runtime.size_type().const_zero(),
        &format!("{name}.empty_value"),
    )?;
    let empty_block = builder.get_insert_block().unwrap_or(before_empty);
    builder.build_unconditional_branch(ready)?;

    builder.position_at_end(allocate);
    let allocation = runtime.allocate_string_bytes(builder, function, length, name)?;
    builder.build_memcpy(allocation, 1, left.bytes, 1, left.length)?;
    // SAFETY: allocation has checked `left.length + right.length` bytes, so offset left.length
    // starts the remaining right.length-byte suffix.
    let suffix = unsafe {
        builder.build_in_bounds_gep(
            context.i8_type(),
            allocation,
            &[left.length],
            &format!("{name}.suffix"),
        )?
    };
    builder.build_memcpy(suffix, 1, right.bytes, 1, right.length)?;
    let allocated_value = build_owner(
        builder,
        string_type,
        allocation,
        length,
        length,
        &format!("{name}.allocated_value"),
    )?;
    let allocated_block = builder
        .get_insert_block()
        .ok_or_else(|| LlvmAdapterError::Build("String concat 缺少 allocated block".to_owned()))?;
    builder.build_unconditional_branch(ready)?;

    builder.position_at_end(ready);
    let result = builder.build_phi(string_type, name)?;
    result.add_incoming(&[
        (&empty_value, empty_block),
        (&allocated_value, allocated_block),
    ]);
    Ok(result.as_basic_value().into_struct_value())
}

fn checked_concat_length<'ctx>(
    builder: &Builder<'ctx>,
    function: FunctionValue<'ctx>,
    runtime: &RuntimeAbi<'ctx>,
    prefix: IntValue<'ctx>,
    suffix: IntValue<'ctx>,
    name: &str,
) -> Result<IntValue<'ctx>, LlvmAdapterError> {
    let length = builder.build_int_add(prefix, suffix, &format!("{name}.length"))?;
    let overflow = builder.build_int_compare(
        IntPredicate::ULT,
        length,
        prefix,
        &format!("{name}.overflow"),
    )?;
    let length_exceeded = builder.build_int_compare(
        IntPredicate::UGT,
        length,
        runtime.size_type().const_int(MAX_STRING_BYTE_LENGTH, false),
        &format!("{name}.length_exceeded"),
    )?;
    let invalid_length =
        builder.build_or(overflow, length_exceeded, &format!("{name}.invalid_length"))?;
    runtime.abort_if(
        builder,
        function,
        invalid_length,
        name,
        super::runtime::AbortMessage::Text("size overflow"),
    )?;
    Ok(length)
}

/// Consume the unique accumulator. A nonzero capacity denotes writable heap storage.
#[allow(clippy::too_many_arguments)]
pub(super) fn append<'ctx>(
    context: &'ctx Context,
    builder: &Builder<'ctx>,
    function: FunctionValue<'ctx>,
    runtime: &RuntimeAbi<'ctx>,
    string: SsaTypeId,
    owner: StructValue<'ctx>,
    fragment: StringView<'ctx>,
    name: &str,
) -> Result<StructValue<'ctx>, LlvmAdapterError> {
    let prefix = view(builder, owner, &format!("{name}.prefix"))?;
    let length = checked_concat_length(
        builder,
        function,
        runtime,
        prefix.length,
        fragment.length,
        name,
    )?;
    let size = runtime.size_type();
    let capacity = builder
        .build_extract_value(owner, 2, "append.capacity")?
        .into_int_value();
    let dispatch = builder.get_insert_block().ok_or_else(|| {
        LlvmAdapterError::Build("String append has no predecessor block".to_owned())
    })?;
    let room = context.append_basic_block(function, "append.room");
    let grow = context.append_basic_block(function, "append.grow");
    let copy = context.append_basic_block(function, "append.copy");
    let done = context.append_basic_block(function, "append.done");
    let empty = builder.build_int_compare(
        IntPredicate::EQ,
        fragment.length,
        size.const_zero(),
        "append.empty",
    )?;
    builder.build_conditional_branch(empty, done, room)?;

    builder.position_at_end(room);
    let fits = builder.build_int_compare(IntPredicate::ULE, length, capacity, "append.fits")?;
    builder.build_conditional_branch(fits, copy, grow)?;

    builder.position_at_end(grow);
    // The configured maximum is at most i32::MAX. A valid capacity can be doubled
    // without wrapping the smallest supported unsigned size type.
    let maximum = size.const_int(MAX_STRING_BYTE_LENGTH, false);
    let doubled = builder.build_int_add(capacity, capacity, "append.doubled")?;
    let over = builder.build_int_compare(IntPredicate::UGT, doubled, maximum, "append.at_limit")?;
    let growth = builder
        .build_select(over, maximum, doubled, "append.growth")?
        .into_int_value();
    let undersized =
        builder.build_int_compare(IntPredicate::ULT, growth, length, "append.undersized")?;
    let grown = builder
        .build_select(undersized, length, growth, "append.grown")?
        .into_int_value();
    let allocation = runtime.allocate_string_bytes(builder, function, grown, name)?;
    builder.build_memcpy(allocation, 1, prefix.bytes, 1, prefix.length)?;
    runtime.emit_drop(builder, string, owner.into())?;
    let grown_block = builder.get_insert_block().ok_or_else(|| {
        LlvmAdapterError::Build("String append has no allocation completion block".to_owned())
    })?;
    builder.build_unconditional_branch(copy)?;

    builder.position_at_end(copy);
    let bytes = builder.build_phi(
        context.ptr_type(inkwell::AddressSpace::default()),
        "append.bytes",
    )?;
    bytes.add_incoming(&[(&prefix.bytes, room), (&allocation, grown_block)]);
    let bytes = bytes.as_basic_value().into_pointer_value();
    let reserved = builder.build_phi(size, "append.reserved")?;
    reserved.add_incoming(&[(&capacity, room), (&grown, grown_block)]);
    // SAFETY: both incoming buffers have room for prefix.length + fragment.length.
    // The verifier requires a unique consumed owner and a distinct live fragment.
    let suffix = unsafe {
        builder.build_in_bounds_gep(context.i8_type(), bytes, &[prefix.length], "append.suffix")?
    };
    builder.build_memcpy(suffix, 1, fragment.bytes, 1, fragment.length)?;
    let appended = build_owner(
        builder,
        owner.get_type(),
        bytes,
        length,
        reserved.as_basic_value().into_int_value(),
        name,
    )?;
    builder.build_unconditional_branch(done)?;

    builder.position_at_end(done);
    let result = builder.build_phi(owner.get_type(), &format!("{name}.append.result"))?;
    result.add_incoming(&[(&owner, dispatch), (&appended, copy)]);
    Ok(result.as_basic_value().into_struct_value())
}

/// Clone always copies non-empty bytes, even when the source uses static storage.
pub(super) fn clone_owner<'ctx>(
    context: &'ctx Context,
    builder: &Builder<'ctx>,
    function: FunctionValue<'ctx>,
    runtime: &RuntimeAbi<'ctx>,
    string_type: inkwell::types::StructType<'ctx>,
    source: StringView<'ctx>,
    name: &str,
) -> Result<StructValue<'ctx>, LlvmAdapterError> {
    let empty = context.append_basic_block(function, &format!("{name}.clone.empty"));
    let allocate = context.append_basic_block(function, &format!("{name}.clone.allocate"));
    let ready = context.append_basic_block(function, &format!("{name}.clone.ready"));
    let is_empty = builder.build_int_compare(
        IntPredicate::EQ,
        source.length,
        runtime.size_type().const_zero(),
        &format!("{name}.clone.is_empty"),
    )?;
    builder.build_conditional_branch(is_empty, empty, allocate)?;

    builder.position_at_end(empty);
    let empty_value = build_owner(
        builder,
        string_type,
        runtime.empty_string_bytes()?,
        runtime.size_type().const_zero(),
        runtime.size_type().const_zero(),
        &format!("{name}.clone.empty_value"),
    )?;
    builder.build_unconditional_branch(ready)?;

    builder.position_at_end(allocate);
    let allocation = runtime.allocate_string_bytes(builder, function, source.length, name)?;
    builder.build_memcpy(allocation, 1, source.bytes, 1, source.length)?;
    let allocated_value = build_owner(
        builder,
        string_type,
        allocation,
        source.length,
        source.length,
        &format!("{name}.clone.allocated_value"),
    )?;
    let allocated_block = builder
        .get_insert_block()
        .ok_or_else(|| LlvmAdapterError::Build("String clone 缺少 allocated block".to_owned()))?;
    builder.build_unconditional_branch(ready)?;

    builder.position_at_end(ready);
    let result = builder.build_phi(string_type, name)?;
    result.add_incoming(&[(&empty_value, empty), (&allocated_value, allocated_block)]);
    Ok(result.as_basic_value().into_struct_value())
}

/// Map removal stores presence separately. Select a null view when the payload is absent.
pub(super) fn map_result_view<'ctx>(
    builder: &Builder<'ctx>,
    result: StructValue<'ctx>,
) -> Result<StringView<'ctx>, LlvmAdapterError> {
    let present = builder
        .build_extract_value(result, 0, "map.string.present")?
        .into_int_value();
    let payload = builder
        .build_extract_value(result, 1, "map.string.payload")?
        .into_struct_value();
    let view = view(builder, payload, "map.string.view")?;
    let bytes = builder.build_select(
        present,
        view.bytes,
        view.bytes.get_type().const_null(),
        "map.string.bytes",
    )?;
    let length = builder.build_select(
        present,
        view.length,
        view.length.get_type().const_zero(),
        "map.string.length",
    )?;
    Ok(StringView {
        bytes: bytes.into_pointer_value(),
        length: length.into_int_value(),
    })
}

pub(super) fn equal<'ctx>(
    context: &'ctx Context,
    builder: &Builder<'ctx>,
    function: FunctionValue<'ctx>,
    runtime: &RuntimeAbi<'ctx>,
    [left, right]: [StringView<'ctx>; 2],
    nullable: bool,
    name: &str,
) -> Result<IntValue<'ctx>, LlvmAdapterError> {
    let preheader = builder
        .get_insert_block()
        .ok_or_else(|| LlvmAdapterError::Build("String equality 缺少 preheader".to_owned()))?;
    let compare = context.append_basic_block(function, &format!("{name}.compare"));
    let body = context.append_basic_block(function, &format!("{name}.body"));
    let advance = context.append_basic_block(function, &format!("{name}.advance"));
    let equal = context.append_basic_block(function, &format!("{name}.equal"));
    let mismatch = context.append_basic_block(function, &format!("{name}.mismatch"));
    let done = context.append_basic_block(function, &format!("{name}.done"));
    let same_length = builder.build_int_compare(
        IntPredicate::EQ,
        left.length,
        right.length,
        &format!("{name}.same_length"),
    )?;
    let (compare_bytes, equal_without_bytes) = if nullable {
        let left_null = builder.build_is_null(left.bytes, "string.left.null")?;
        let right_null = builder.build_is_null(right.bytes, "string.right.null")?;
        let either_null = builder.build_or(left_null, right_null, "string.either.null")?;
        let both_present = builder.build_not(either_null, "string.both.present")?;
        (
            builder.build_and(same_length, both_present, "string.compare.bytes")?,
            builder.build_and(left_null, right_null, "string.both.null")?,
        )
    } else {
        (same_length, context.bool_type().const_zero())
    };
    builder.build_conditional_branch(compare_bytes, compare, done)?;

    builder.position_at_end(compare);
    let index = builder.build_phi(runtime.size_type(), &format!("{name}.index"))?;
    index.add_incoming(&[(&runtime.size_type().const_zero(), preheader)]);
    let current = index.as_basic_value().into_int_value();
    let remains = builder.build_int_compare(
        IntPredicate::ULT,
        current,
        left.length,
        &format!("{name}.remains"),
    )?;
    builder.build_conditional_branch(remains, body, equal)?;

    builder.position_at_end(body);
    // SAFETY: the body is dominated by index < the equal left/right lengths.
    let left_byte = unsafe {
        builder.build_in_bounds_gep(context.i8_type(), left.bytes, &[current], "left.byte")?
    };
    // SAFETY: the same checked index is in bounds for the equal right length.
    let right_byte = unsafe {
        builder.build_in_bounds_gep(context.i8_type(), right.bytes, &[current], "right.byte")?
    };
    let left_byte = builder
        .build_load(context.i8_type(), left_byte, "left.value")?
        .into_int_value();
    let right_byte = builder
        .build_load(context.i8_type(), right_byte, "right.value")?
        .into_int_value();
    let same_byte = builder.build_int_compare(
        IntPredicate::EQ,
        left_byte,
        right_byte,
        &format!("{name}.same_byte"),
    )?;
    builder.build_conditional_branch(same_byte, advance, mismatch)?;

    builder.position_at_end(advance);
    let next = builder.build_int_add(
        current,
        runtime.size_type().const_int(1, false),
        &format!("{name}.next"),
    )?;
    let backedge = builder
        .get_insert_block()
        .ok_or_else(|| LlvmAdapterError::Build("String equality 缺少 backedge".to_owned()))?;
    builder.build_unconditional_branch(compare)?;
    index.add_incoming(&[(&next, backedge)]);

    builder.position_at_end(equal);
    builder.build_unconditional_branch(done)?;
    builder.position_at_end(mismatch);
    builder.build_unconditional_branch(done)?;
    builder.position_at_end(done);
    let result = builder.build_phi(context.bool_type(), name)?;
    let false_value = context.bool_type().const_zero();
    let true_value = context.bool_type().const_int(1, false);
    result.add_incoming(&[
        (&equal_without_bytes, preheader),
        (&true_value, equal),
        (&false_value, mismatch),
    ]);
    Ok(result.as_basic_value().into_int_value())
}

/// SPEC-0962：按 UTF-8 字节序列字典序比较两个非空 String view（Guide 03），等价 Unicode 标量序。
/// 先逐字节比较公共前缀，首个不同字节按无符号大小决定；公共前缀全同则较短者在前。结果是
/// `-1`/`0`/`1` 的符号与 `0` 按 `predicate`（有符号谓词）比较得到的 Boolean。
pub(super) fn compare<'ctx>(
    context: &'ctx Context,
    builder: &Builder<'ctx>,
    function: FunctionValue<'ctx>,
    runtime: &RuntimeAbi<'ctx>,
    [left, right]: [StringView<'ctx>; 2],
    predicate: IntPredicate,
    name: &str,
) -> Result<IntValue<'ctx>, LlvmAdapterError> {
    let preheader = builder
        .get_insert_block()
        .ok_or_else(|| LlvmAdapterError::Build("String ordering 缺少 preheader".to_owned()))?;
    let compare = context.append_basic_block(function, &format!("{name}.compare"));
    let body = context.append_basic_block(function, &format!("{name}.body"));
    let advance = context.append_basic_block(function, &format!("{name}.advance"));
    let prefix = context.append_basic_block(function, &format!("{name}.prefix"));
    let mismatch = context.append_basic_block(function, &format!("{name}.mismatch"));
    let done = context.append_basic_block(function, &format!("{name}.done"));
    let sign_type = context.i32_type();
    let sign = |less: IntValue<'ctx>, greater: IntValue<'ctx>, label: &str| {
        // less → -1，greater → 1，否则 0；两者不会同时成立。
        let negative = builder.build_select(
            less,
            sign_type.const_all_ones(),
            sign_type.const_zero(),
            &format!("{name}.{label}.negative"),
        )?;
        builder.build_select(
            greater,
            sign_type.const_int(1, false).into(),
            negative,
            &format!("{name}.{label}.sign"),
        )
    };
    let left_shorter = builder.build_int_compare(
        IntPredicate::ULT,
        left.length,
        right.length,
        &format!("{name}.left_shorter"),
    )?;
    let common = builder
        .build_select(
            left_shorter,
            left.length,
            right.length,
            &format!("{name}.common"),
        )?
        .into_int_value();
    builder.build_unconditional_branch(compare)?;

    builder.position_at_end(compare);
    let index = builder.build_phi(runtime.size_type(), &format!("{name}.index"))?;
    index.add_incoming(&[(&runtime.size_type().const_zero(), preheader)]);
    let current = index.as_basic_value().into_int_value();
    let remains = builder.build_int_compare(
        IntPredicate::ULT,
        current,
        common,
        &format!("{name}.remains"),
    )?;
    builder.build_conditional_branch(remains, body, prefix)?;

    builder.position_at_end(body);
    // SAFETY: the body is dominated by index < min(left length, right length).
    let left_byte = unsafe {
        builder.build_in_bounds_gep(context.i8_type(), left.bytes, &[current], "left.byte")?
    };
    // SAFETY: the same checked index is below the right length.
    let right_byte = unsafe {
        builder.build_in_bounds_gep(context.i8_type(), right.bytes, &[current], "right.byte")?
    };
    let left_byte = builder
        .build_load(context.i8_type(), left_byte, "left.value")?
        .into_int_value();
    let right_byte = builder
        .build_load(context.i8_type(), right_byte, "right.value")?
        .into_int_value();
    let same_byte = builder.build_int_compare(
        IntPredicate::EQ,
        left_byte,
        right_byte,
        &format!("{name}.same_byte"),
    )?;
    builder.build_conditional_branch(same_byte, advance, mismatch)?;

    builder.position_at_end(advance);
    let next = builder.build_int_add(
        current,
        runtime.size_type().const_int(1, false),
        &format!("{name}.next"),
    )?;
    builder.build_unconditional_branch(compare)?;
    index.add_incoming(&[(&next, advance)]);

    builder.position_at_end(mismatch);
    let byte_less = builder.build_int_compare(
        IntPredicate::ULT,
        left_byte,
        right_byte,
        &format!("{name}.byte_less"),
    )?;
    let byte_greater = builder.build_not(byte_less, &format!("{name}.byte_greater"))?;
    let byte_sign = sign(byte_less, byte_greater, "byte")?;
    builder.build_unconditional_branch(done)?;

    builder.position_at_end(prefix);
    let left_longer = builder.build_int_compare(
        IntPredicate::UGT,
        left.length,
        right.length,
        &format!("{name}.left_longer"),
    )?;
    let length_sign = sign(left_shorter, left_longer, "length")?;
    builder.build_unconditional_branch(done)?;

    builder.position_at_end(done);
    let ordering = builder.build_phi(sign_type, &format!("{name}.ordering"))?;
    ordering.add_incoming(&[(&byte_sign, mismatch), (&length_sign, prefix)]);
    Ok(builder.build_int_compare(
        predicate,
        ordering.as_basic_value().into_int_value(),
        sign_type.const_zero(),
        name,
    )?)
}

pub(super) fn print<'ctx>(
    llvm: &LlvmModule<'ctx>,
    builder: &Builder<'ctx>,
    function: FunctionValue<'ctx>,
    runtime: &RuntimeAbi<'ctx>,
    value: StringView<'ctx>,
    name: &str,
) -> Result<(), LlvmAdapterError> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if runtime.uses_threaded_print() {
        let newline = literal_view(llvm, runtime, b"\n", &format!("{name}.newline"))?;
        return runtime.emit_print_line(llvm, builder, function, value, newline, name);
    }
    runtime.emit_write_bytes(builder, function, value.bytes, value.length, name)?;
    runtime.emit_print_literal(llvm, builder, function, b"\n", &format!("{name}.newline"))
}

pub(super) fn build_owner<'ctx>(
    builder: &Builder<'ctx>,
    ty: inkwell::types::StructType<'ctx>,
    bytes: PointerValue<'ctx>,
    length: IntValue<'ctx>,
    capacity: IntValue<'ctx>,
    name: &str,
) -> Result<StructValue<'ctx>, LlvmAdapterError> {
    let value = builder
        .build_insert_value(ty.const_zero(), bytes, 0, &format!("{name}.with_bytes"))?
        .into_struct_value();
    let value = builder
        .build_insert_value(value, length, 1, &format!("{name}.with_length"))?
        .into_struct_value();
    Ok(builder
        .build_insert_value(value, capacity, 2, &format!("{name}.with_capacity"))?
        .into_struct_value())
}

pub(crate) mod entry;
