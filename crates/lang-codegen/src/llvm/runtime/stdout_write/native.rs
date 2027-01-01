//! Native ABI for the private stdout helper. No process signal handler is changed.

use std::mem::{align_of, size_of};

use inkwell::values::BasicValue;

use super::*;
use crate::llvm::stack_slot::entry_alloca;

const SUCCESS: i32 = 0;
const PERMISSION_DENIED: i32 = 1;
const LIMIT_EXCEEDED: i32 = 2;
const OTHER: i32 = 3;
/// SPEC-1597：非阻塞标准流暂时不能写（EAGAIN／EWOULDBLOCK）；对外仍是 Other，另补原因。
const WOULD_BLOCK: i32 = 4;
/// SPEC-1597：标准流描述符不可用（EBADF，如已关闭或只读）；对外仍是 Other，另补原因。
const BAD_HANDLE: i32 = 5;

#[cfg(target_os = "macos")]
pub(in super::super) const ERRNO_ACCESSOR: &str = "__error";
#[cfg(target_os = "linux")]
pub(in super::super) const ERRNO_ACCESSOR: &str = "__errno_location";

pub(in super::super) fn define<'ctx>(
    context: &'ctx Context,
    llvm: &LlvmModule<'ctx>,
    size: IntType<'ctx>,
    write: FunctionValue<'ctx>,
    stream: StandardStream,
) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
    if size.get_bit_width() != 64
        || llvm.get_triple().as_str().to_bytes() != crate::llvm::native_target_triple()?.as_bytes()
    {
        return Err(LlvmAdapterError::Unsupported(
            "standard stream write requires a supported 64-bit native target".into(),
        ));
    }
    let int = context.i32_type();
    let pointer = context.ptr_type(AddressSpace::default());
    let fixed = match stream {
        StandardStream::Stdout => Some(libc::STDOUT_FILENO),
        StandardStream::Stderr => Some(libc::STDERR_FILENO),
        StandardStream::Descriptor => None,
    };
    let helper = if fixed.is_some() {
        llvm.add_function(
            stream.helper_name(),
            int.fn_type(&[pointer.into(), size.into()], false),
            Some(Linkage::Internal),
        )
    } else {
        llvm.add_function(
            stream.helper_name(),
            int.fn_type(&[int.into(), pointer.into(), size.into()], false),
            Some(Linkage::Internal),
        )
    };
    let first = usize::from(fixed.is_none()) as u32;
    let bytes = helper
        .get_nth_param(first)
        .expect("bytes")
        .into_pointer_value();
    let length = helper
        .get_nth_param(first + 1)
        .expect("length")
        .into_int_value();
    let descriptor = match fixed {
        Some(fixed) => int.const_int(fixed as u64, true),
        None => helper
            .get_nth_param(0)
            .expect("descriptor")
            .into_int_value(),
    };
    let b = &context.create_builder();
    let block = |name| context.append_basic_block(helper, name);
    let constant = |value: i32| int.const_int(value as u64, true);
    let same = |value: IntValue<'ctx>, expected, name| {
        b.build_int_compare(IntPredicate::EQ, value, constant(expected), name)
    };
    let call = |function, args: &[BasicMetadataValueEnum<'ctx>], name| {
        integer_call(b, function, args, name)
    };

    let sigemptyset = declare(llvm, "sigemptyset", int.fn_type(&[pointer.into()], false))?;
    let signal_member = int.fn_type(&[pointer.into(), int.into()], false);
    let sigaddset = declare(llvm, "sigaddset", signal_member)?;
    let sigismember = declare(llvm, "sigismember", signal_member)?;
    let sigpending = declare(llvm, "sigpending", int.fn_type(&[pointer.into()], false))?;
    let mask_type = int.fn_type(&[int.into(), pointer.into(), pointer.into()], false);
    let pthread_sigmask = declare(llvm, "pthread_sigmask", mask_type)?;
    let sigwait = declare(
        llvm,
        "sigwait",
        int.fn_type(&[pointer.into(), pointer.into()], false),
    )?;
    let errno_location = declare(llvm, ERRNO_ACCESSOR, pointer.fn_type(&[], false))?;

    let entry = block("entry");
    let empty = block("empty");
    let install_mask = block("install_mask");
    let setup_failed = block("setup_failed");
    let inspect_before = block("inspect_before");
    let loop_head = block("write_loop");
    let attempt = block("write_attempt");
    let advance = block("write_progress");
    let no_progress = block("write_no_progress");
    let errno_block = block("write_errno");
    let failed = block("write_failed");
    let succeeded = block("write_complete");
    let inspect_original = block("inspect_original_signal");
    let inspect_after = block("inspect_after");
    let check_pending = block("check_pending");
    let wait_signal = block("consume_generated_signal");
    let restore = block("restore_mask");

    b.position_at_end(entry);
    let no_bytes = b.build_int_compare(IntPredicate::EQ, length, size.const_zero(), "empty")?;
    b.build_conditional_branch(no_bytes, empty, install_mask)?;
    b.position_at_end(empty);
    b.build_return(Some(&constant(SUCCESS)))?;

    b.position_at_end(install_mask);
    let blocked = signal_set(context, b, "blocked")?;
    let previous_mask = signal_set(context, b, "previous_mask")?;
    let pending_before = signal_set(context, b, "pending_before")?;
    let pending_after = signal_set(context, b, "pending_after")?;
    let one_signal = signal_set(context, b, "one_signal")?;
    let observed = entry_alloca(b, int, "observed_signal")?;
    let status = entry_alloca(b, int, "status")?;
    // 未取得 write errno（如零进展或信号掩码失败）时，文件侧按 EIO 归为 Other。
    let other = constant(if stream == StandardStream::Descriptor {
        libc::EIO
    } else {
        OTHER
    });
    b.build_store(status, other)?;
    call(sigemptyset, &[blocked.into()], "empty_mask")?;
    for signal in [libc::SIGPIPE, libc::SIGXFSZ] {
        call(
            sigaddset,
            &[blocked.into(), constant(signal).into()],
            "add_signal",
        )?;
    }
    let installed = call(
        pthread_sigmask,
        &[
            constant(libc::SIG_BLOCK).into(),
            blocked.into(),
            previous_mask.into(),
        ],
        "mask_result",
    )?;
    let mask_ok = same(installed, 0, "mask_ok")?;
    b.build_conditional_branch(mask_ok, inspect_before, setup_failed)?;

    b.position_at_end(setup_failed);
    b.build_return(Some(&other))?;

    b.position_at_end(inspect_before);
    let pending = call(sigpending, &[pending_before.into()], "read_pending_before")?;
    let pending_ok = same(pending, 0, "pending_ok")?;
    b.build_conditional_branch(pending_ok, loop_head, restore)?;

    b.position_at_end(loop_head);
    let offset_phi = b.build_phi(size, "offset")?;
    offset_phi.add_incoming(&[(&size.const_zero(), inspect_before)]);
    let offset = offset_phi.as_basic_value().into_int_value();
    let remaining = b.build_int_sub(length, offset, "remaining")?;
    let done = b.build_int_compare(IntPredicate::EQ, remaining, size.const_zero(), "done")?;
    b.build_conditional_branch(done, succeeded, attempt)?;

    b.position_at_end(attempt);
    // SAFETY: The caller's String storage covers length bytes and offset < length here.
    let next_byte =
        unsafe { b.build_in_bounds_gep(context.i8_type(), bytes, &[offset], "cursor")? };
    // Darwin caps each write at INT_MAX. Larger values are delivered in multiple calls.
    let max_request = size.const_int(i32::MAX as u64, false);
    let needs_chunk = b.build_int_compare(IntPredicate::UGT, remaining, max_request, "chunk")?;
    let request = b
        .build_select(needs_chunk, max_request, remaining, "request_length")?
        .into_int_value();
    let written = call(
        write,
        &[descriptor.into(), next_byte.into(), request.into()],
        "written",
    )?;
    let positive =
        b.build_int_compare(IntPredicate::SGT, written, size.const_zero(), "progress")?;
    b.build_conditional_branch(positive, advance, no_progress)?;

    b.position_at_end(advance);
    let next = b.build_int_add(offset, written, "next_offset")?;
    offset_phi.add_incoming(&[(&next, advance)]);
    b.build_unconditional_branch(loop_head)?;

    b.position_at_end(no_progress);
    let negative = b.build_int_compare(IntPredicate::SLT, written, size.const_zero(), "failure")?;
    b.build_conditional_branch(negative, errno_block, restore)?;

    b.position_at_end(errno_block);
    let address = match b
        .build_call(errno_location, &[], "errno_address")?
        .try_as_basic_value()
    {
        ValueKind::Basic(BasicValueEnum::PointerValue(pointer)) => pointer,
        _ => {
            return Err(LlvmAdapterError::Build(
                "errno did not return a pointer".into(),
            ));
        }
    };
    let errno = b.build_load(int, address, "write_error")?.into_int_value();
    let interrupted = same(errno, libc::EINTR, "interrupted")?;
    offset_phi.add_incoming(&[(&offset, errno_block)]);
    b.build_conditional_branch(interrupted, loop_head, failed)?;

    b.position_at_end(failed);
    let too_large = same(errno, libc::EFBIG, "file_limit")?;
    // 文件与标准流的分类不同。保留写入时的 errno，后续信号处理可能改写它。
    let failure = if stream == StandardStream::Descriptor {
        errno
    } else {
        let denied = b.build_or(
            same(errno, libc::EACCES, "access")?,
            same(errno, libc::EPERM, "permission")?,
            "denied",
        )?;
        let quota = same(errno, libc::EDQUOT, "quota")?;
        let limited = b.build_or(too_large, quota, "limited")?;
        let blocked = b.build_or(
            same(errno, libc::EAGAIN, "again")?,
            same(errno, libc::EWOULDBLOCK, "would_block")?,
            "blocked",
        )?;
        let reason_or_other = b
            .build_select(blocked, constant(WOULD_BLOCK), other, "blocked_or_other")?
            .into_int_value();
        let reason_or_other = b
            .build_select(
                same(errno, libc::EBADF, "bad_handle")?,
                constant(BAD_HANDLE),
                reason_or_other,
                "handle_or_other",
            )?
            .into_int_value();
        let limit_or_other = b
            .build_select(
                limited,
                constant(LIMIT_EXCEEDED),
                reason_or_other,
                "limit_or_other",
            )?
            .into_int_value();
        b.build_select(
            denied,
            constant(PERMISSION_DENIED),
            limit_or_other,
            "category",
        )?
        .into_int_value()
    };
    b.build_store(status, failure)?;
    let broken_pipe = same(errno, libc::EPIPE, "broken_pipe")?;
    let could_signal = b.build_or(too_large, broken_pipe, "could_signal")?;
    let signal = b
        .build_select(
            broken_pipe,
            constant(libc::SIGPIPE),
            constant(libc::SIGXFSZ),
            "possible_signal",
        )?
        .into_int_value();
    b.build_conditional_branch(could_signal, inspect_original, restore)?;

    b.position_at_end(succeeded);
    b.build_store(status, constant(SUCCESS))?;
    b.build_unconditional_branch(restore)?;

    // A standard signal may coalesce. Retire a newly pending signal only for
    // the corresponding syscall error, and leave a preexisting one pending.
    b.position_at_end(inspect_original);
    let preexisting = call(
        sigismember,
        &[pending_before.into(), signal.into()],
        "preexisting",
    )?;
    let was_absent = same(preexisting, 0, "was_absent")?;
    b.build_conditional_branch(was_absent, inspect_after, restore)?;

    b.position_at_end(inspect_after);
    let after = call(sigpending, &[pending_after.into()], "read_pending_after")?;
    let inspected = same(after, 0, "inspected")?;
    b.build_conditional_branch(inspected, check_pending, restore)?;

    b.position_at_end(check_pending);
    let pending = call(
        sigismember,
        &[pending_after.into(), signal.into()],
        "pending",
    )?;
    let now_pending = same(pending, 1, "now_pending")?;
    b.build_conditional_branch(now_pending, wait_signal, restore)?;

    b.position_at_end(wait_signal);
    call(sigemptyset, &[one_signal.into()], "empty_singleton")?;
    call(
        sigaddset,
        &[one_signal.into(), signal.into()],
        "add_pending_signal",
    )?;
    let consumed = call(
        sigwait,
        &[one_signal.into(), observed.into()],
        "sigwait_result",
    )?;
    let wait_ok = same(consumed, 0, "wait_ok")?;
    // If interrupted, check again before any further wait.
    b.build_conditional_branch(wait_ok, restore, inspect_after)?;

    b.position_at_end(restore);
    let restored = call(
        pthread_sigmask,
        &[
            constant(libc::SIG_SETMASK).into(),
            previous_mask.into(),
            pointer.const_null().into(),
        ],
        "restore_result",
    )?;
    let current = b.build_load(int, status, "final_status")?.into_int_value();
    let mask_ok = same(restored, 0, "restored")?;
    let result = b.build_select(mask_ok, current, other, "result")?;
    b.build_return(Some(&result))?;
    Ok(helper)
}

fn signal_set<'ctx>(
    context: &'ctx Context,
    builder: &Builder<'ctx>,
    name: &str,
) -> Result<PointerValue<'ctx>, LlvmAdapterError> {
    let ty = context
        .i8_type()
        .array_type(size_of::<libc::sigset_t>() as u32);
    let storage = entry_alloca(builder, ty, name)?;
    storage
        .as_instruction_value()
        .expect("alloca")
        .set_alignment(align_of::<libc::sigset_t>() as u32)
        .map_err(|error| LlvmAdapterError::Build(error.to_string()))?;
    Ok(storage)
}

#[cfg(test)]
mod tests;
