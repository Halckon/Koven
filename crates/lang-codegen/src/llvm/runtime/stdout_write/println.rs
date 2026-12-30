//! SPEC-1337：`println` 的正文与 LF 由一次 `writev` 提交。

use super::*;

/// `i32 koven.println.write(ptr bytes, size length)`：写出正文与 LF，成功返回 0。
///
/// 每次循环提交“剩余正文 + LF”两个 iovec；短写后从已接受的位置继续，EINTR 重试，零进展与其他
/// 错误返回 1。单次请求不超过 `INT_MAX`（Darwin 对更大的总长返回 EINVAL），超大正文的 LF 随最后
/// 一段提交。不分配内存，不改信号状态。
pub(in super::super) fn define_println_write<'ctx>(
    context: &'ctx Context,
    llvm: &LlvmModule<'ctx>,
    size: IntType<'ctx>,
) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
    const NAME: &str = "koven.println.write";
    if let Some(function) = llvm.get_function(NAME) {
        return Ok(function);
    }
    let int = context.i32_type();
    let pointer = context.ptr_type(AddressSpace::default());
    let writev = declare(
        llvm,
        "writev",
        size.fn_type(&[int.into(), pointer.into(), int.into()], false),
    )?;
    let errno_location = declare(llvm, ERRNO_ACCESSOR, pointer.fn_type(&[], false))?;
    let helper = llvm.add_function(
        NAME,
        int.fn_type(&[pointer.into(), size.into()], false),
        Some(Linkage::Internal),
    );
    let bytes = helper.get_nth_param(0).expect("bytes").into_pointer_value();
    let length = helper.get_nth_param(1).expect("length").into_int_value();
    let b = &context.create_builder();
    let block = |name| context.append_basic_block(helper, name);
    let entry = block("entry");
    let attempt = block("attempt");
    let advance = block("advance");
    let no_progress = block("no_progress");
    let check_errno = block("check_errno");
    let succeeded = block("succeeded");
    let failed = block("failed");

    b.position_at_end(entry);
    // `struct iovec` 在 macOS 与 Linux 上都是 `{ void *iov_base; size_t iov_len; }`。
    let segment = context.struct_type(&[pointer.into(), size.into()], false);
    let segments = b.build_alloca(segment.array_type(2), "segments")?;
    let slot = |index: u64, field: u64, name| {
        // SAFETY: 下标都在 `[2 x iovec]` 之内。
        unsafe {
            b.build_in_bounds_gep(
                segment.array_type(2),
                segments,
                &[
                    int.const_zero(),
                    int.const_int(index, false),
                    int.const_int(field, false),
                ],
                name,
            )
        }
    };
    let (body_base, body_length) = (slot(0, 0, "body.base")?, slot(0, 1, "body.length")?);
    let (line_base, line_length) = (slot(1, 0, "line.base")?, slot(1, 1, "line.length")?);
    let line_feed = b.build_global_string_ptr("\n", "println.newline")?;
    line_feed.set_linkage(Linkage::Private);
    b.build_store(line_base, line_feed.as_pointer_value())?;
    b.build_unconditional_branch(attempt)?;

    b.position_at_end(attempt);
    let offset_phi = b.build_phi(size, "offset")?;
    offset_phi.add_incoming(&[(&size.const_zero(), entry)]);
    let offset = offset_phi.as_basic_value().into_int_value();
    let remaining = b.build_int_sub(length, offset, "remaining")?;
    // 留一个字节给 LF，使两段合计不超过 INT_MAX。
    let limit = size.const_int(i32::MAX as u64 - 1, false);
    let fits = b.build_int_compare(IntPredicate::ULE, remaining, limit, "fits")?;
    let request = b
        .build_select(fits, remaining, limit, "request")?
        .into_int_value();
    // SAFETY: offset <= length；正文写完只差 LF 时指向末尾之后一位且长度为 0。
    let cursor = unsafe { b.build_in_bounds_gep(context.i8_type(), bytes, &[offset], "cursor")? };
    b.build_store(body_base, cursor)?;
    b.build_store(body_length, request)?;
    b.build_store(
        line_length,
        b.build_int_z_extend(fits, size, "line.request")?,
    )?;
    let written = integer_call(
        b,
        writev,
        &[
            int.const_int(libc::STDOUT_FILENO as u64, false).into(),
            segments.into(),
            int.const_int(2, false).into(),
        ],
        "written",
    )?;
    let progressed =
        b.build_int_compare(IntPredicate::SGT, written, size.const_zero(), "progressed")?;
    b.build_conditional_branch(progressed, advance, no_progress)?;

    b.position_at_end(advance);
    let next = b.build_int_add(offset, written, "next")?;
    offset_phi.add_incoming(&[(&next, advance)]);
    // 总长为 length + 1，超过 length 即连 LF 也已写出。
    let done = b.build_int_compare(IntPredicate::UGT, next, length, "done")?;
    b.build_conditional_branch(done, succeeded, attempt)?;

    b.position_at_end(no_progress);
    let negative =
        b.build_int_compare(IntPredicate::SLT, written, size.const_zero(), "negative")?;
    b.build_conditional_branch(negative, check_errno, failed)?;

    b.position_at_end(check_errno);
    let ValueKind::Basic(BasicValueEnum::PointerValue(address)) = b
        .build_call(errno_location, &[], "errno_address")?
        .try_as_basic_value()
    else {
        return Err(LlvmAdapterError::Build("errno 未返回指针".to_owned()));
    };
    let errno = b.build_load(int, address, "errno")?.into_int_value();
    let interrupted = b.build_int_compare(
        IntPredicate::EQ,
        errno,
        int.const_int(libc::EINTR as u64, false),
        "interrupted",
    )?;
    offset_phi.add_incoming(&[(&offset, check_errno)]);
    b.build_conditional_branch(interrupted, attempt, failed)?;

    b.position_at_end(succeeded);
    b.build_return(Some(&int.const_zero()))?;
    b.position_at_end(failed);
    b.build_return(Some(&int.const_int(1, false)))?;
    Ok(helper)
}
