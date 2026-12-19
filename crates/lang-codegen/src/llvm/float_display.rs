//! SPEC-0877：`Float`/`Double` 的 Display 文本，与 Kotlin/JVM 的 `toString` 一致。
//!
//! 模块内私有 helper 只调用宿主 libc 的 `snprintf`、`strtod`、`strtof` 与 `strtol`：
//! 1. 按有效位数 p = 1, 2, … 用 `%.*e` 求正确舍入的 p 位十进制数，回读后等于原值即为最短；
//!    二的幂处舍入区间不对称，最近的候选落在较窄一侧时，再试另一侧的同长度相邻数。
//! 2. 最短为 1 位时改取 2 位候选中最接近者（JVM 规则），失败则保留 1 位结果。
//! 3. 把数字串化为整数 M、位数 n 与十进制指数 E，按 `10⁻³ ≤ |x| < 10⁷` 选定点或科学形式。
//!
//! 原生程序不调用 `setlocale`，libc 的数字格式保持 C locale。

use inkwell::{
    AddressSpace, FloatPredicate, IntPredicate,
    builder::Builder,
    context::ContextRef,
    module::{Linkage, Module as LlvmModule},
    types::FunctionType,
    values::{
        BasicMetadataValueEnum, BasicValueEnum, FloatValue, FunctionValue, IntValue, PointerValue,
        ValueKind,
    },
};

use super::{LlvmAdapterError, runtime::RuntimeAbi, stack_slot::entry_alloca, string::StringView};

/// 最长文本 `-2.2250738585072014E-308` 为 24 字节，另留 NUL 与余量。
const BUFFER_BYTES: u32 = 32;

const DISPLAY: &str = "koven.float.display";
const CANDIDATE: &str = "koven.float.candidate";
const ROUNDTRIP: &str = "koven.float.roundtrip";
/// `Double` 17 位、`Float` 9 位有效数字总能往返。
const DOUBLE_DIGITS: u64 = 17;
const FLOAT_DIGITS: u64 = 9;

/// 返回栈上文本，调用方须在当前函数内消费或复制到 String owner。
pub(super) fn view<'ctx>(
    llvm: &LlvmModule<'ctx>,
    builder: &Builder<'ctx>,
    runtime: &RuntimeAbi<'ctx>,
    value: FloatValue<'ctx>,
    single: bool,
    name: &str,
) -> Result<StringView<'ctx>, LlvmAdapterError> {
    let context = llvm.get_context();
    // Float 到 double 的扩展无损；位宽由 single 交给回读判定。
    let value = if single {
        builder.build_float_ext(value, context.f64_type(), &format!("{name}.wide"))?
    } else {
        value
    };
    let buffer = entry_alloca(
        builder,
        context.i8_type().array_type(BUFFER_BYTES),
        &format!("{name}.float"),
    )?;
    let helper = display_helper(llvm)?;
    let arguments: [BasicMetadataValueEnum<'ctx>; 3] = [
        value.into(),
        context
            .bool_type()
            .const_int(u64::from(single), false)
            .into(),
        buffer.into(),
    ];
    let length = integer_call(builder, helper, &arguments, name)?;
    let length = builder.build_int_cast(length, runtime.size_type(), &format!("{name}.length"))?;
    Ok(StringView::from_valid_utf8(buffer, length))
}

fn display_helper<'ctx>(llvm: &LlvmModule<'ctx>) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
    if let Some(helper) = llvm.get_function(DISPLAY) {
        return Ok(helper);
    }
    let context = llvm.get_context();
    let (i1, i32_type, i64_type) = (context.bool_type(), context.i32_type(), context.i64_type());
    let (double, pointer) = (
        context.f64_type(),
        context.ptr_type(AddressSpace::default()),
    );
    let libc = Libc::declare(llvm)?;
    let roundtrip = define_roundtrip(llvm, &libc)?;
    let candidate = define_candidate(llvm, &libc, roundtrip)?;

    let helper = llvm.add_function(
        DISPLAY,
        i64_type.fn_type(&[double.into(), i1.into(), pointer.into()], false),
        Some(Linkage::Internal),
    );
    let x = param(helper, 0)?.into_float_value();
    let single = param(helper, 1)?.into_int_value();
    let out = param(helper, 2)?.into_pointer_value();
    let b = &context.create_builder();
    let block = |name| context.append_basic_block(helper, name);
    let entry = block("entry");
    b.position_at_end(entry);
    let scratch = b.build_array_alloca(
        context.i8_type(),
        i64_type.const_int(u64::from(BUFFER_BYTES), false),
        "scratch",
    )?;
    let capacity = i64_type.const_int(u64::from(BUFFER_BYTES), false);

    // NaN 不写符号。
    let (nan, number) = (block("nan"), block("number"));
    let is_nan = b.build_float_compare(FloatPredicate::UNO, x, x, "is.nan")?;
    b.build_conditional_branch(is_nan, nan, number)?;
    b.position_at_end(nan);
    let text = global_text(llvm, "koven.float.nan", "NaN");
    let length = libc.snprintf(b, &[out.into(), capacity.into(), text.into()], "nan.length")?;
    b.build_return(Some(&b.build_int_s_extend(
        length,
        i64_type,
        "nan.length.wide",
    )?))?;

    // 先无条件写 `-`；正数随后从偏移 0 覆盖它。
    b.position_at_end(number);
    let bits = b.build_bit_cast(x, i64_type, "bits")?.into_int_value();
    let negative =
        b.build_int_compare(IntPredicate::SLT, bits, i64_type.const_zero(), "negative")?;
    let negated = b.build_float_neg(x, "negated")?;
    let magnitude = b
        .build_select(negative, negated, x, "magnitude")?
        .into_float_value();
    b.build_store(out, context.i8_type().const_int(u64::from(b'-'), false))?;
    let offset = b.build_int_z_extend(negative, i64_type, "offset")?;
    // SAFETY: offset is 0 or 1 and the caller buffer holds BUFFER_BYTES bytes.
    let body = unsafe { b.build_in_bounds_gep(context.i8_type(), out, &[offset], "body")? };
    let room = b.build_int_sub(capacity, offset, "room")?;

    let (special, search) = (block("special"), block("search"));
    let infinite = b.build_float_compare(
        FloatPredicate::OEQ,
        magnitude,
        double.const_float(f64::INFINITY),
        "is.infinite",
    )?;
    let zero = b.build_float_compare(
        FloatPredicate::OEQ,
        magnitude,
        double.const_zero(),
        "is.zero",
    )?;
    let literal = b.build_or(infinite, zero, "is.literal")?;
    b.build_conditional_branch(literal, special, search)?;
    b.position_at_end(special);
    let infinity = global_text(llvm, "koven.float.infinity", "Infinity");
    let zero_text = global_text(llvm, "koven.float.zero", "0.0");
    let text = b.build_select(infinite, infinity, zero_text, "special.text")?;
    let length = libc.snprintf(
        b,
        &[body.into(), room.into(), text.into()],
        "special.length",
    )?;
    let length = b.build_int_s_extend(length, i64_type, "special.length.wide")?;
    b.build_return(Some(&b.build_int_add(offset, length, "special.total")?))?;

    // 最短往返位数：Double 至多 17 位、Float 至多 9 位，最后一位必然成功。
    b.position_at_end(search);
    let limit = b
        .build_select(
            single,
            i32_type.const_int(FLOAT_DIGITS, false),
            i32_type.const_int(DOUBLE_DIGITS, false),
            "digits.limit",
        )?
        .into_int_value();
    let (probe, shortest) = (block("probe"), block("shortest"));
    b.build_unconditional_branch(probe)?;
    b.position_at_end(probe);
    let digits = b.build_phi(i32_type, "digits")?;
    digits.add_incoming(&[(&i32_type.const_int(1, false), search)]);
    let digits_value = digits.as_basic_value().into_int_value();
    let candidate_args = |digits: IntValue<'ctx>| -> [BasicMetadataValueEnum<'ctx>; 4] {
        [
            magnitude.into(),
            single.into(),
            digits.into(),
            scratch.into(),
        ]
    };
    let found = integer_call(b, candidate, &candidate_args(digits_value), "found")?;
    let last = b.build_int_compare(IntPredicate::UGE, digits_value, limit, "last")?;
    let done = b.build_or(found, last, "done")?;
    let next = b.build_int_add(digits_value, i32_type.const_int(1, false), "next")?;
    digits.add_incoming(&[(&next, probe)]);
    b.build_conditional_branch(done, shortest, probe)?;

    // 最短为 1 位时取 2 位候选；2 位不能往返就重算 1 位结果。
    b.position_at_end(shortest);
    let (two, retry, render) = (block("two"), block("retry"), block("render"));
    let one = b.build_int_compare(
        IntPredicate::EQ,
        digits_value,
        i32_type.const_int(1, false),
        "one",
    )?;
    b.build_conditional_branch(one, two, render)?;
    b.position_at_end(two);
    let two_digits = i32_type.const_int(2, false);
    let found_two = integer_call(b, candidate, &candidate_args(two_digits), "found.two")?;
    b.build_conditional_branch(found_two, render, retry)?;
    b.position_at_end(retry);
    integer_call(
        b,
        candidate,
        &candidate_args(i32_type.const_int(1, false)),
        "found.one",
    )?;
    b.build_unconditional_branch(render)?;

    b.position_at_end(render);
    let (mantissa, count, exponent) = parse_scientific(&context, b, helper, &libc, scratch)?;
    let total = layout(
        &context,
        llvm,
        b,
        &libc,
        (body, room, offset),
        mantissa,
        count,
        exponent,
    )?;
    b.build_return(Some(&total))?;
    Ok(helper)
}

/// 解析 `%.*e` 文本 `d.ddde±XX`：去掉尾随零后的整数 M、位数 n 与指数 E。
fn parse_scientific<'ctx>(
    context: &ContextRef<'ctx>,
    b: &Builder<'ctx>,
    helper: FunctionValue<'ctx>,
    libc: &Libc<'ctx>,
    scratch: PointerValue<'ctx>,
) -> Result<(IntValue<'ctx>, IntValue<'ctx>, IntValue<'ctx>), LlvmAdapterError> {
    let (i8_type, i64_type) = (context.i8_type(), context.i64_type());
    let entry = current_block(b)?;
    let (scan, digit, step, strip, trim, rendered) = (
        context.append_basic_block(helper, "scan"),
        context.append_basic_block(helper, "scan.digit"),
        context.append_basic_block(helper, "scan.step"),
        context.append_basic_block(helper, "strip"),
        context.append_basic_block(helper, "strip.trim"),
        context.append_basic_block(helper, "stripped"),
    );
    let constant = |value: u8| i8_type.const_int(u64::from(value), false);
    let wide = |value: u64| i64_type.const_int(value, false);
    b.build_unconditional_branch(scan)?;

    b.position_at_end(scan);
    let index = b.build_phi(i64_type, "scan.index")?;
    let mantissa = b.build_phi(i64_type, "scan.mantissa")?;
    let count = b.build_phi(i64_type, "scan.count")?;
    index.add_incoming(&[(&wide(0), entry)]);
    mantissa.add_incoming(&[(&wide(0), entry)]);
    count.add_incoming(&[(&wide(0), entry)]);
    let index_value = index.as_basic_value().into_int_value();
    let mantissa_value = mantissa.as_basic_value().into_int_value();
    let count_value = count.as_basic_value().into_int_value();
    // SAFETY: snprintf wrote a NUL-terminated `%.*e` text, which contains 'e', within BUFFER_BYTES.
    let at = unsafe { b.build_in_bounds_gep(i8_type, scratch, &[index_value], "scan.at")? };
    let byte = b.build_load(i8_type, at, "scan.byte")?.into_int_value();
    let is_exponent = b.build_int_compare(IntPredicate::EQ, byte, constant(b'e'), "scan.end")?;
    let is_point = b.build_int_compare(IntPredicate::EQ, byte, constant(b'.'), "scan.point")?;
    let after = b.build_int_add(index_value, wide(1), "scan.after")?;
    let skip_or_digit = context.append_basic_block(helper, "scan.kind");
    b.build_conditional_branch(is_exponent, strip, skip_or_digit)?;
    b.position_at_end(skip_or_digit);
    b.build_conditional_branch(is_point, step, digit)?;
    b.position_at_end(digit);
    let value = b.build_int_z_extend(
        b.build_int_sub(byte, constant(b'0'), "scan.value")?,
        i64_type,
        "scan.value.wide",
    )?;
    let shifted = b.build_int_mul(mantissa_value, wide(10), "scan.shifted")?;
    let grown = b.build_int_add(shifted, value, "scan.grown")?;
    let counted = b.build_int_add(count_value, wide(1), "scan.counted")?;
    b.build_unconditional_branch(step)?;
    b.position_at_end(step);
    let next_mantissa = b.build_phi(i64_type, "scan.next.mantissa")?;
    let next_count = b.build_phi(i64_type, "scan.next.count")?;
    next_mantissa.add_incoming(&[(&mantissa_value, skip_or_digit), (&grown, digit)]);
    next_count.add_incoming(&[(&count_value, skip_or_digit), (&counted, digit)]);
    index.add_incoming(&[(&after, step)]);
    mantissa.add_incoming(&[(&next_mantissa.as_basic_value().into_int_value(), step)]);
    count.add_incoming(&[(&next_count.as_basic_value().into_int_value(), step)]);
    b.build_unconditional_branch(scan)?;

    // 指数在 'e' 之后；strtol 接受 `+05`/`-324` 形式。
    b.position_at_end(strip);
    // SAFETY: the exponent text follows 'e' inside the same NUL-terminated buffer.
    let exponent_text =
        unsafe { b.build_in_bounds_gep(i8_type, scratch, &[after], "exponent.text")? };
    let null = context.ptr_type(AddressSpace::default()).const_null();
    let exponent = integer_call(
        b,
        libc.strtol,
        &[
            exponent_text.into(),
            null.into(),
            context.i32_type().const_int(10, false).into(),
        ],
        "exponent",
    )?;
    let strip_entry = strip;
    let check = context.append_basic_block(helper, "strip.check");
    b.build_unconditional_branch(check)?;
    b.position_at_end(check);
    let kept = b.build_phi(i64_type, "kept.mantissa")?;
    let kept_count = b.build_phi(i64_type, "kept.count")?;
    kept.add_incoming(&[(&mantissa_value, strip_entry)]);
    kept_count.add_incoming(&[(&count_value, strip_entry)]);
    let kept_value = kept.as_basic_value().into_int_value();
    let kept_count_value = kept_count.as_basic_value().into_int_value();
    let several = b.build_int_compare(IntPredicate::UGT, kept_count_value, wide(1), "several")?;
    let remainder = b.build_int_unsigned_rem(kept_value, wide(10), "last.digit")?;
    let trailing = b.build_int_compare(IntPredicate::EQ, remainder, wide(0), "trailing")?;
    let removable = b.build_and(several, trailing, "removable")?;
    b.build_conditional_branch(removable, trim, rendered)?;
    b.position_at_end(trim);
    let trimmed = b.build_int_unsigned_div(kept_value, wide(10), "trimmed")?;
    let trimmed_count = b.build_int_sub(kept_count_value, wide(1), "trimmed.count")?;
    kept.add_incoming(&[(&trimmed, trim)]);
    kept_count.add_incoming(&[(&trimmed_count, trim)]);
    b.build_unconditional_branch(check)?;
    b.position_at_end(rendered);
    Ok((kept_value, kept_count_value, exponent))
}

/// 以 s = n-1-E（定点）或 s = n-1（科学）切分 M：整数部分 `M / 10^s`（s < 0 时乘 `10^-s`），
/// 小数部分 `M % 10^s` 补零到 s 位、s = 0 时写一个 `0`；科学形式再接 `E` 与指数。
#[allow(clippy::too_many_arguments)]
fn layout<'ctx>(
    context: &ContextRef<'ctx>,
    llvm: &LlvmModule<'ctx>,
    b: &Builder<'ctx>,
    libc: &Libc<'ctx>,
    (body, room, offset): (PointerValue<'ctx>, IntValue<'ctx>, IntValue<'ctx>),
    mantissa: IntValue<'ctx>,
    count: IntValue<'ctx>,
    exponent: IntValue<'ctx>,
) -> Result<IntValue<'ctx>, LlvmAdapterError> {
    let i64_type = context.i64_type();
    let wide = |value: i64| i64_type.const_int(value as u64, true);
    let minimum = b.build_int_compare(IntPredicate::SGE, exponent, wide(-3), "fixed.low")?;
    let maximum = b.build_int_compare(IntPredicate::SLE, exponent, wide(6), "fixed.high")?;
    let fixed = b.build_and(minimum, maximum, "fixed")?;
    let last = b.build_int_sub(count, wide(1), "last.place")?;
    let fixed_shift = b.build_int_sub(last, exponent, "fixed.shift")?;
    let shift = b
        .build_select(fixed, fixed_shift, last, "shift")?
        .into_int_value();
    let negative = b.build_int_compare(IntPredicate::SLT, shift, wide(0), "shift.negative")?;
    let raised = b.build_int_neg(shift, "shift.raised")?;
    let divide = b
        .build_select(negative, wide(0), shift, "shift.divide")?
        .into_int_value();
    let multiply = b
        .build_select(negative, raised, wide(0), "shift.multiply")?
        .into_int_value();
    let powers = powers_of_ten(llvm);
    let power = |index: IntValue<'ctx>, name: &str| -> Result<IntValue<'ctx>, LlvmAdapterError> {
        // SAFETY: shifts are within 0..=19 (n ≤ 17, E ≥ -3 for fixed text), matching the table.
        let at = unsafe {
            b.build_in_bounds_gep(powers.0, powers.1, &[wide(0), index], &format!("{name}.at"))?
        };
        Ok(b.build_load(i64_type, at, name)?.into_int_value())
    };
    let divisor = power(divide, "divisor")?;
    let scale = power(multiply, "scale")?;
    let whole = b.build_int_unsigned_div(mantissa, divisor, "whole")?;
    let whole = b.build_int_mul(whole, scale, "whole.scaled")?;
    let fraction = b.build_int_unsigned_rem(mantissa, divisor, "fraction")?;
    let width = b.build_int_truncate(divide, context.i32_type(), "fraction.width")?;
    let exponent = b.build_int_truncate(exponent, context.i32_type(), "exponent.narrow")?;
    let plain = global_text(llvm, "koven.float.fixed", "%lld.%0*lld");
    let scientific = global_text(llvm, "koven.float.scientific", "%lld.%0*lldE%d");
    let format = b.build_select(fixed, plain, scientific, "format")?;
    // 定点格式不消费末尾的指数参数；C 允许多余的可变参数。
    let length = libc.snprintf(
        b,
        &[
            body.into(),
            room.into(),
            format.into(),
            whole.into(),
            width.into(),
            fraction.into(),
            exponent.into(),
        ],
        "text.length",
    )?;
    let length = b.build_int_s_extend(length, i64_type, "text.length.wide")?;
    Ok(b.build_int_add(offset, length, "text.total")?)
}

/// `i1 candidate(double magnitude, i1 single, i32 digits, ptr scratch)`：scratch 留下可往返的
/// `digits` 位科学文本时返回 true。
fn define_candidate<'ctx>(
    llvm: &LlvmModule<'ctx>,
    libc: &Libc<'ctx>,
    roundtrip: FunctionValue<'ctx>,
) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
    let context = llvm.get_context();
    let (i1, i8_type, i32_type, i64_type) = (
        context.bool_type(),
        context.i8_type(),
        context.i32_type(),
        context.i64_type(),
    );
    let pointer = context.ptr_type(AddressSpace::default());
    let function = llvm.add_function(
        CANDIDATE,
        i1.fn_type(
            &[
                context.f64_type().into(),
                i1.into(),
                i32_type.into(),
                pointer.into(),
            ],
            false,
        ),
        Some(Linkage::Internal),
    );
    let magnitude = param(function, 0)?.into_float_value();
    let single = param(function, 1)?.into_int_value();
    let digits = param(function, 2)?.into_int_value();
    let scratch = param(function, 3)?.into_pointer_value();
    let b = &context.create_builder();
    let block = |name| context.append_basic_block(function, name);
    let entry = block("entry");
    b.position_at_end(entry);
    let precision = b.build_int_sub(digits, i32_type.const_int(1, false), "precision")?;
    let format = global_text(llvm, "koven.float.digits", "%.*e");
    libc.snprintf(
        b,
        &[
            scratch.into(),
            i64_type.const_int(u64::from(BUFFER_BYTES), false).into(),
            format.into(),
            precision.into(),
            magnitude.into(),
        ],
        "written",
    )?;
    let round_args = [scratch.into(), magnitude.into(), single.into()];
    let exact = integer_call(b, roundtrip, &round_args, "exact")?;
    let (accept, side, reject) = (block("accept"), block("side"), block("reject"));
    b.build_conditional_branch(exact, accept, side)?;
    b.position_at_end(accept);
    b.build_return(Some(&i1.const_int(1, false)))?;
    b.position_at_end(reject);
    b.build_return(Some(&i1.const_zero()))?;

    // 最近候选低于原值时，较宽的上侧区间可能容纳更大的同长度相邻数。
    b.position_at_end(side);
    let null = pointer.const_null();
    let read = float_call(b, libc.strtod, &[scratch.into(), null.into()], "read")?;
    let below = b.build_float_compare(FloatPredicate::OLT, read, magnitude, "below")?;
    let increment = block("increment");
    b.build_conditional_branch(below, increment, reject)?;
    b.position_at_end(increment);
    // 末位在 `d.ddd` 的下标 p；p = 1 时文本没有小数点，末位下标为 0。
    let one_digit = b.build_int_compare(
        IntPredicate::EQ,
        digits,
        i32_type.const_int(1, false),
        "one",
    )?;
    let wide_digits = b.build_int_z_extend(digits, i64_type, "digits.wide")?;
    let start = b
        .build_select(one_digit, i64_type.const_zero(), wide_digits, "start")?
        .into_int_value();
    let (carry_loop, carry, bump, previous) = (
        block("carry.loop"),
        block("carry"),
        block("bump"),
        block("previous"),
    );
    b.build_unconditional_branch(carry_loop)?;
    b.position_at_end(carry_loop);
    let position = b.build_phi(i64_type, "position")?;
    position.add_incoming(&[(&start, increment)]);
    let position_value = position.as_basic_value().into_int_value();
    // SAFETY: position walks back from the last mantissa digit to 0 inside the written text.
    let at = unsafe { b.build_in_bounds_gep(i8_type, scratch, &[position_value], "digit.at")? };
    let byte = b.build_load(i8_type, at, "digit")?.into_int_value();
    let nine = b.build_int_compare(
        IntPredicate::EQ,
        byte,
        i8_type.const_int(u64::from(b'9'), false),
        "nine",
    )?;
    b.build_conditional_branch(nine, carry, bump)?;
    b.position_at_end(carry);
    b.build_store(at, i8_type.const_int(u64::from(b'0'), false))?;
    // 进位越过首位意味着相邻数更短，早先位数已判定过，直接拒绝。
    let first = b.build_int_compare(
        IntPredicate::EQ,
        position_value,
        i64_type.const_zero(),
        "first",
    )?;
    b.build_conditional_branch(first, reject, previous)?;
    b.position_at_end(previous);
    let back = b.build_int_sub(position_value, i64_type.const_int(1, false), "back")?;
    let point = b.build_int_compare(
        IntPredicate::EQ,
        back,
        i64_type.const_int(1, false),
        "point",
    )?;
    let back = b
        .build_select(point, i64_type.const_zero(), back, "skip.point")?
        .into_int_value();
    position.add_incoming(&[(&back, previous)]);
    b.build_unconditional_branch(carry_loop)?;
    b.position_at_end(bump);
    let raised = b.build_int_add(byte, i8_type.const_int(1, false), "raised")?;
    b.build_store(at, raised)?;
    let neighbour = integer_call(b, roundtrip, &round_args, "neighbour")?;
    b.build_return(Some(&neighbour))?;
    Ok(function)
}

/// `i1 roundtrip(ptr text, double magnitude, i1 single)`：按原位宽回读是否等于原值。
fn define_roundtrip<'ctx>(
    llvm: &LlvmModule<'ctx>,
    libc: &Libc<'ctx>,
) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
    let context = llvm.get_context();
    let i1 = context.bool_type();
    let pointer = context.ptr_type(AddressSpace::default());
    let function = llvm.add_function(
        ROUNDTRIP,
        i1.fn_type(
            &[pointer.into(), context.f64_type().into(), i1.into()],
            false,
        ),
        Some(Linkage::Internal),
    );
    let text = param(function, 0)?.into_pointer_value();
    let magnitude = param(function, 1)?.into_float_value();
    let single = param(function, 2)?.into_int_value();
    let b = &context.create_builder();
    let (entry, narrow, wide) = (
        context.append_basic_block(function, "entry"),
        context.append_basic_block(function, "float"),
        context.append_basic_block(function, "double"),
    );
    let null = pointer.const_null();
    b.position_at_end(entry);
    b.build_conditional_branch(single, narrow, wide)?;
    b.position_at_end(narrow);
    let read = float_call(b, libc.strtof, &[text.into(), null.into()], "read.float")?;
    let original = b.build_float_trunc(magnitude, context.f32_type(), "original")?;
    let same = b.build_float_compare(FloatPredicate::OEQ, read, original, "same.float")?;
    b.build_return(Some(&same))?;
    b.position_at_end(wide);
    let read = float_call(b, libc.strtod, &[text.into(), null.into()], "read.double")?;
    let same = b.build_float_compare(FloatPredicate::OEQ, read, magnitude, "same.double")?;
    b.build_return(Some(&same))?;
    Ok(function)
}

struct Libc<'ctx> {
    snprintf: FunctionValue<'ctx>,
    strtod: FunctionValue<'ctx>,
    strtof: FunctionValue<'ctx>,
    strtol: FunctionValue<'ctx>,
}

impl<'ctx> Libc<'ctx> {
    fn declare(llvm: &LlvmModule<'ctx>) -> Result<Self, LlvmAdapterError> {
        let context = llvm.get_context();
        let pointer = context.ptr_type(AddressSpace::default());
        let i64_type = context.i64_type();
        Ok(Self {
            snprintf: declare(
                llvm,
                "snprintf",
                context
                    .i32_type()
                    .fn_type(&[pointer.into(), i64_type.into(), pointer.into()], true),
            )?,
            strtod: declare(
                llvm,
                "strtod",
                context
                    .f64_type()
                    .fn_type(&[pointer.into(), pointer.into()], false),
            )?,
            strtof: declare(
                llvm,
                "strtof",
                context
                    .f32_type()
                    .fn_type(&[pointer.into(), pointer.into()], false),
            )?,
            strtol: declare(
                llvm,
                "strtol",
                i64_type.fn_type(
                    &[pointer.into(), pointer.into(), context.i32_type().into()],
                    false,
                ),
            )?,
        })
    }

    fn snprintf(
        &self,
        b: &Builder<'ctx>,
        arguments: &[BasicMetadataValueEnum<'ctx>],
        name: &str,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        integer_call(b, self.snprintf, arguments, name)
    }
}

fn declare<'ctx>(
    llvm: &LlvmModule<'ctx>,
    name: &str,
    ty: FunctionType<'ctx>,
) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
    match llvm.get_function(name) {
        Some(function) if function.get_type() == ty => Ok(function),
        Some(_) => Err(LlvmAdapterError::Build(format!(
            "inconsistent native declaration: {name}"
        ))),
        None => Ok(llvm.add_function(name, ty, None)),
    }
}

/// NUL 结尾的私有常量文本。
fn global_text<'ctx>(llvm: &LlvmModule<'ctx>, name: &str, text: &str) -> PointerValue<'ctx> {
    if let Some(global) = llvm.get_global(name) {
        return global.as_pointer_value();
    }
    let constant = llvm.get_context().const_string(text.as_bytes(), true);
    let global = llvm.add_global(constant.get_type(), None, name);
    global.set_linkage(Linkage::Private);
    global.set_constant(true);
    global.set_initializer(&constant);
    global.as_pointer_value()
}

/// `10^0 … 10^19`，均在 u64 内。
fn powers_of_ten<'ctx>(
    llvm: &LlvmModule<'ctx>,
) -> (inkwell::types::ArrayType<'ctx>, PointerValue<'ctx>) {
    let i64_type = llvm.get_context().i64_type();
    let ty = i64_type.array_type(20);
    let name = "koven.float.powers";
    if let Some(global) = llvm.get_global(name) {
        return (ty, global.as_pointer_value());
    }
    let values: Vec<_> = (0..20_u32)
        .map(|power| i64_type.const_int(10_u64.pow(power), false))
        .collect();
    let global = llvm.add_global(ty, None, name);
    global.set_linkage(Linkage::Private);
    global.set_constant(true);
    global.set_initializer(&i64_type.const_array(&values));
    (ty, global.as_pointer_value())
}

fn param<'ctx>(
    function: FunctionValue<'ctx>,
    index: u32,
) -> Result<inkwell::values::BasicValueEnum<'ctx>, LlvmAdapterError> {
    function
        .get_nth_param(index)
        .ok_or_else(|| LlvmAdapterError::Build(format!("float display parameter {index} missing")))
}

fn current_block<'ctx>(
    b: &Builder<'ctx>,
) -> Result<inkwell::basic_block::BasicBlock<'ctx>, LlvmAdapterError> {
    b.get_insert_block()
        .ok_or_else(|| LlvmAdapterError::Build("float display requires an insertion block".into()))
}

fn integer_call<'ctx>(
    b: &Builder<'ctx>,
    function: FunctionValue<'ctx>,
    arguments: &[BasicMetadataValueEnum<'ctx>],
    name: &str,
) -> Result<IntValue<'ctx>, LlvmAdapterError> {
    match b
        .build_call(function, arguments, name)?
        .try_as_basic_value()
    {
        ValueKind::Basic(BasicValueEnum::IntValue(value)) => Ok(value),
        _ => Err(LlvmAdapterError::Build(format!(
            "{name} did not return an integer"
        ))),
    }
}

fn float_call<'ctx>(
    b: &Builder<'ctx>,
    function: FunctionValue<'ctx>,
    arguments: &[BasicMetadataValueEnum<'ctx>],
    name: &str,
) -> Result<FloatValue<'ctx>, LlvmAdapterError> {
    match b
        .build_call(function, arguments, name)?
        .try_as_basic_value()
    {
        ValueKind::Basic(BasicValueEnum::FloatValue(value)) => Ok(value),
        _ => Err(LlvmAdapterError::Build(format!(
            "{name} did not return a float"
        ))),
    }
}
