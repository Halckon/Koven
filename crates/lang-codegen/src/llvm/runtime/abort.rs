//! Guide v0.46 abort output contract (SPEC-0355).
//!
//! Every abort writes `abort: <message>\n` and, when the source position is known,
//! `  at <logical-path>:<line>:<column>\n` to stderr, ignores write failures, then calls
//! `abort()`. Messages are either fixed text, the `error(message)` String bytes, or the
//! index bounds text with run-time integers.
//!
//! In modules that create threads the reports are queued so that every started report is
//! complete before the process terminates; see [`turns`] (SPEC-1337).

mod turns;

use inkwell::{
    AddressSpace, IntPredicate,
    builder::Builder,
    context::Context,
    module::{Linkage, Module as LlvmModule},
    types::IntType,
    values::{
        BasicMetadataValueEnum, BasicValueEnum, FunctionValue, IntValue, PointerValue, ValueKind,
    },
};

use super::{RuntimeAbi, add_noreturn_attribute, stdout_write::declare};
use crate::llvm::{LlvmAdapterError, decimal};

const STDERR: u64 = 2;
// The supported Darwin and GNU/Linux C ABIs use these signal values.
const SIGPIPE: u64 = 13;
const SIG_IGN: u64 = 1;

/// What the `abort: <message>` line prints.
#[derive(Clone, Copy)]
pub(in crate::llvm) enum AbortMessage<'ctx, 'text> {
    Text(&'text str),
    /// UTF-8 bytes written verbatim, such as the `error(message)` argument.
    Bytes {
        bytes: PointerValue<'ctx>,
        length: IntValue<'ctx>,
    },
    /// `index <index> out of bounds for size <size>`; `index` is signed, `size` unsigned.
    IndexOutOfBounds {
        index: IntValue<'ctx>,
        size: IntValue<'ctx>,
    },
    /// `when_true` if `condition` holds at run time, otherwise `when_false`.
    Select {
        condition: IntValue<'ctx>,
        when_true: &'text str,
        when_false: &'text str,
    },
}

/// Module-level helpers declared when the module can abort.
pub(super) struct AbortHelpers<'ctx> {
    /// `(message ptr, message len, location ptr, location len) -> noreturn`.
    report: FunctionValue<'ctx>,
    /// `(index i64, size i64, location ptr, location len) -> noreturn`.
    report_index: FunctionValue<'ctx>,
}

impl<'ctx> AbortHelpers<'ctx> {
    pub(super) fn define(
        context: &'ctx Context,
        llvm: &LlvmModule<'ctx>,
        size_type: IntType<'ctx>,
        write: FunctionValue<'ctx>,
        abort: FunctionValue<'ctx>,
        threads: bool,
        restore_terminal: Option<&str>,
    ) -> Result<Self, LlvmAdapterError> {
        let pointer = context.ptr_type(AddressSpace::default());
        let i64_type = context.i64_type();
        let write_bytes = define_write_bytes(context, llvm, size_type, write)?;
        let write_decimal = define_write_decimal(context, llvm, size_type, write_bytes)?;
        // SYS-TERM: a report written while stdin is in raw mode first restores the terminal, so the
        // message and the shell afterwards are not left in raw mode. The file runtime, defined after
        // these helpers, gives the declared helper its body.
        let restore = restore_terminal.map(|name| {
            llvm.get_function(name).unwrap_or_else(|| {
                llvm.add_function(
                    name,
                    context.void_type().fn_type(&[], false),
                    Some(Linkage::Internal),
                )
            })
        });
        // A module without threads keeps the plain sequence: write, then abort.
        let (begin, terminate) = if threads {
            let (begin, end) = turns::define(context, llvm, abort)?;
            (Some(begin), end)
        } else {
            (None, abort)
        };

        let report = llvm.add_function(
            "koven.abort.report",
            context.void_type().fn_type(
                &[
                    pointer.into(),
                    size_type.into(),
                    pointer.into(),
                    size_type.into(),
                ],
                false,
            ),
            Some(Linkage::Internal),
        );
        add_noreturn_attribute(context, report);
        {
            let builder = context.create_builder();
            builder.position_at_end(context.append_basic_block(report, "entry"));
            if let Some(begin) = begin {
                call(&builder, begin, &[])?;
            }
            if let Some(restore) = restore {
                call(&builder, restore, &[])?;
            }
            let parameter = |index| report.get_nth_param(index).expect("abort report parameter");
            write_text(&builder, size_type, write_bytes, "abort: ", "abort.prefix")?;
            call(
                &builder,
                write_bytes,
                &[parameter(0).into(), parameter(1).into()],
            )?;
            write_text(&builder, size_type, write_bytes, "\n", "abort.newline")?;
            call(
                &builder,
                write_bytes,
                &[parameter(2).into(), parameter(3).into()],
            )?;
            call(&builder, terminate, &[])?;
            builder.build_unreachable()?;
        }

        let report_index = llvm.add_function(
            "koven.abort.report_index",
            context.void_type().fn_type(
                &[
                    i64_type.into(),
                    i64_type.into(),
                    pointer.into(),
                    size_type.into(),
                ],
                false,
            ),
            Some(Linkage::Internal),
        );
        add_noreturn_attribute(context, report_index);
        {
            let builder = context.create_builder();
            builder.position_at_end(context.append_basic_block(report_index, "entry"));
            if let Some(begin) = begin {
                call(&builder, begin, &[])?;
            }
            if let Some(restore) = restore {
                call(&builder, restore, &[])?;
            }
            let parameter = |index| {
                report_index
                    .get_nth_param(index)
                    .expect("abort index parameter")
            };
            write_text(
                &builder,
                size_type,
                write_bytes,
                "abort: index ",
                "abort.index.prefix",
            )?;
            call(&builder, write_decimal, &[parameter(0).into()])?;
            write_text(
                &builder,
                size_type,
                write_bytes,
                " out of bounds for size ",
                "abort.index.middle",
            )?;
            call(&builder, write_decimal, &[parameter(1).into()])?;
            write_text(
                &builder,
                size_type,
                write_bytes,
                "\n",
                "abort.index.newline",
            )?;
            call(
                &builder,
                write_bytes,
                &[parameter(2).into(), parameter(3).into()],
            )?;
            call(&builder, terminate, &[])?;
            builder.build_unreachable()?;
        }
        Ok(Self {
            report,
            report_index,
        })
    }
}

impl<'ctx> RuntimeAbi<'ctx> {
    /// Sets the `  at path:line:column` line used by aborts emitted until the next call;
    /// `None` omits the location line.
    pub(in crate::llvm) fn set_abort_location(&self, location: Option<String>) {
        *self.abort_location.borrow_mut() = location;
    }

    /// Emits the abort report at the builder position and terminates the block.
    pub(in crate::llvm) fn emit_abort_with(
        &self,
        builder: &Builder<'ctx>,
        message: AbortMessage<'ctx, '_>,
    ) -> Result<(), LlvmAdapterError> {
        let helpers = self
            .abort_helpers
            .as_ref()
            .ok_or_else(|| LlvmAdapterError::Build("abort 未声明".to_owned()))?;
        let (location, location_length) = self.location_operands(builder)?;
        match message {
            AbortMessage::IndexOutOfBounds { index, size } => {
                let i64_type = self.context.i64_type();
                let index =
                    builder.build_int_s_extend_or_bit_cast(index, i64_type, "abort.index.value")?;
                let size =
                    builder.build_int_z_extend_or_bit_cast(size, i64_type, "abort.index.size")?;
                call(
                    builder,
                    helpers.report_index,
                    &[
                        index.into(),
                        size.into(),
                        location.into(),
                        location_length.into(),
                    ],
                )?;
            }
            message => {
                let (bytes, length) = match message {
                    AbortMessage::Text(text) => {
                        self.text_operands(builder, text, "abort.message")?
                    }
                    AbortMessage::Bytes { bytes, length } => (bytes, length),
                    AbortMessage::Select {
                        condition,
                        when_true,
                        when_false,
                    } => {
                        let (true_bytes, true_length) =
                            self.text_operands(builder, when_true, "abort.message.true")?;
                        let (false_bytes, false_length) =
                            self.text_operands(builder, when_false, "abort.message.false")?;
                        let bytes = builder
                            .build_select(condition, true_bytes, false_bytes, "abort.message")?
                            .into_pointer_value();
                        let length = builder
                            .build_select(
                                condition,
                                true_length,
                                false_length,
                                "abort.message.length",
                            )?
                            .into_int_value();
                        (bytes, length)
                    }
                    AbortMessage::IndexOutOfBounds { .. } => unreachable!("handled above"),
                };
                call(
                    builder,
                    helpers.report,
                    &[
                        bytes.into(),
                        length.into(),
                        location.into(),
                        location_length.into(),
                    ],
                )?;
            }
        }
        builder.build_unreachable()?;
        Ok(())
    }

    pub(in crate::llvm) fn emit_process_error(
        &self,
        llvm: &LlvmModule<'ctx>,
        builder: &Builder<'ctx>,
        bytes: PointerValue<'ctx>,
        length: IntValue<'ctx>,
    ) -> Result<(), LlvmAdapterError> {
        let write = self
            .write
            .ok_or_else(|| LlvmAdapterError::Build("write 未声明".to_owned()))?;
        let write_bytes = define_write_bytes(self.context, llvm, self.size_type, write)?;
        let pointer = self.context.ptr_type(AddressSpace::default());
        let signal_type = self.context.i32_type();
        let signal = llvm.add_function(
            "signal",
            pointer.fn_type(&[signal_type.into(), pointer.into()], false),
            None,
        );
        let sigpipe = signal_type.const_int(SIGPIPE, false);
        let ignore = self
            .size_type
            .const_int(SIG_IGN, false)
            .const_to_pointer(pointer);
        // The synchronous process wrapper treats a broken stderr pipe as a write failure.
        let previous = match builder
            .build_call(
                signal,
                &[sigpipe.into(), ignore.into()],
                "entry.sigpipe.previous",
            )?
            .try_as_basic_value()
        {
            ValueKind::Basic(BasicValueEnum::PointerValue(value)) => value,
            _ => {
                return Err(LlvmAdapterError::Build(
                    "signal 未返回处理函数指针".to_owned(),
                ));
            }
        };
        let previous_address =
            builder.build_ptr_to_int(previous, self.size_type, "entry.sigpipe.address")?;
        let failed = builder.build_int_compare(
            IntPredicate::EQ,
            previous_address,
            self.size_type.const_all_ones(),
            "entry.sigpipe.failed",
        )?;
        let function = builder
            .get_insert_block()
            .and_then(|block| block.get_parent())
            .ok_or_else(|| LlvmAdapterError::Build("进程错误输出缺少包装函数".to_owned()))?;
        let write_error = self
            .context
            .append_basic_block(function, "entry.error.write");
        let done = self
            .context
            .append_basic_block(function, "entry.error.done");
        builder.build_conditional_branch(failed, done, write_error)?;
        builder.position_at_end(write_error);
        write_text(
            builder,
            self.size_type,
            write_bytes,
            "error: ",
            "entry.error.prefix",
        )?;
        call(builder, write_bytes, &[bytes.into(), length.into()])?;
        write_text(
            builder,
            self.size_type,
            write_bytes,
            "\n",
            "entry.error.newline",
        )?;
        call(builder, signal, &[sigpipe.into(), previous.into()])?;
        builder.build_unconditional_branch(done)?;
        builder.position_at_end(done);
        Ok(())
    }

    fn location_operands(
        &self,
        builder: &Builder<'ctx>,
    ) -> Result<(PointerValue<'ctx>, IntValue<'ctx>), LlvmAdapterError> {
        let location = self.abort_location.borrow().clone();
        // An unknown position writes zero bytes; an empty text keeps IR free of null pointers.
        self.text_operands(builder, location.as_deref().unwrap_or(""), "abort.location")
    }

    fn text_operands(
        &self,
        builder: &Builder<'ctx>,
        text: &str,
        name: &str,
    ) -> Result<(PointerValue<'ctx>, IntValue<'ctx>), LlvmAdapterError> {
        let length = u64::try_from(text.len())
            .map_err(|_| LlvmAdapterError::Build("abort text 长度超出 u64".to_owned()))?;
        let global = builder.build_global_string_ptr(text, name)?;
        global.set_linkage(Linkage::Private);
        Ok((
            global.as_pointer_value(),
            self.size_type.const_int(length, false),
        ))
    }
}

/// Terminates without a report, for runtime helpers that have no message to print. In a module
/// with threads it still waits for the reports that already started (SPEC-1337).
pub(in crate::llvm::runtime) fn emit_unreported_abort<'ctx>(
    context: &'ctx Context,
    llvm: &LlvmModule<'ctx>,
    builder: &Builder<'ctx>,
) -> Result<(), LlvmAdapterError> {
    // 与有报告的 abort 同序：先取 abort 轮次（线程模块），再写回终端，最后结束。
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let restore = llvm.get_function(super::file::RAW_EMERGENCY_RESTORE);
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let restore: Option<FunctionValue<'ctx>> = None;
    if let (Some(begin), Some(end)) = (
        llvm.get_function(turns::BEGIN),
        llvm.get_function(turns::END),
    ) {
        call(builder, begin, &[])?;
        if let Some(restore) = restore {
            call(builder, restore, &[])?;
        }
        call(builder, end, &[])?;
    } else {
        if let Some(restore) = restore {
            call(builder, restore, &[])?;
        }
        let abort = declare(llvm, "abort", context.void_type().fn_type(&[], false))?;
        call(builder, abort, &[])?;
    }
    builder.build_unreachable()?;
    Ok(())
}

/// `koven.abort.write(ptr, len)`: writes to stderr, retrying short writes and ignoring
/// failures, as the contract requires.
fn define_write_bytes<'ctx>(
    context: &'ctx Context,
    llvm: &LlvmModule<'ctx>,
    size_type: IntType<'ctx>,
    write: FunctionValue<'ctx>,
) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
    if let Some(function) = llvm.get_function("koven.abort.write") {
        return Ok(function);
    }
    let pointer = context.ptr_type(AddressSpace::default());
    let function = llvm.add_function(
        "koven.abort.write",
        context
            .void_type()
            .fn_type(&[pointer.into(), size_type.into()], false),
        Some(Linkage::Internal),
    );
    let bytes = function
        .get_nth_param(0)
        .expect("bytes")
        .into_pointer_value();
    let length = function.get_nth_param(1).expect("length").into_int_value();
    let builder = context.create_builder();
    let entry = context.append_basic_block(function, "entry");
    let header = context.append_basic_block(function, "loop");
    let body = context.append_basic_block(function, "write");
    let done = context.append_basic_block(function, "done");
    builder.position_at_end(entry);
    builder.build_unconditional_branch(header)?;

    builder.position_at_end(header);
    let offset = builder.build_phi(size_type, "offset")?;
    offset.add_incoming(&[(&size_type.const_zero(), entry)]);
    let current = offset.as_basic_value().into_int_value();
    let remaining = builder.build_int_sub(length, current, "remaining")?;
    let finished = builder.build_int_compare(
        IntPredicate::EQ,
        remaining,
        size_type.const_zero(),
        "finished",
    )?;
    builder.build_conditional_branch(finished, done, body)?;

    builder.position_at_end(body);
    // SAFETY: offset < length, inside the caller-provided byte range.
    let cursor =
        unsafe { builder.build_in_bounds_gep(context.i8_type(), bytes, &[current], "cursor")? };
    let written = match builder
        .build_call(
            write,
            &[
                BasicMetadataValueEnum::from(context.i32_type().const_int(STDERR, false)),
                BasicMetadataValueEnum::from(cursor),
                BasicMetadataValueEnum::from(remaining),
            ],
            "written",
        )?
        .try_as_basic_value()
    {
        ValueKind::Basic(BasicValueEnum::IntValue(value)) => value,
        _ => {
            return Err(LlvmAdapterError::Build(
                "write 未返回整数 byte count".to_owned(),
            ));
        }
    };
    // write returns -1 on failure and never more than `remaining`; stop on <= 0.
    let progressed = builder.build_int_compare(
        IntPredicate::SGT,
        written,
        size_type.const_zero(),
        "progressed",
    )?;
    let next = builder.build_int_add(current, written, "next")?;
    let body_end = builder
        .get_insert_block()
        .ok_or_else(|| LlvmAdapterError::Build("abort write 缺少 block".to_owned()))?;
    offset.add_incoming(&[(&next, body_end)]);
    builder.build_conditional_branch(progressed, header, done)?;

    builder.position_at_end(done);
    builder.build_return(None)?;
    Ok(function)
}

/// `koven.abort.write_i64(i64)`: writes the signed decimal text to stderr.
fn define_write_decimal<'ctx>(
    context: &'ctx Context,
    llvm: &LlvmModule<'ctx>,
    size_type: IntType<'ctx>,
    write_bytes: FunctionValue<'ctx>,
) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
    let i64_type = context.i64_type();
    let function = llvm.add_function(
        "koven.abort.write_i64",
        context.void_type().fn_type(&[i64_type.into()], false),
        Some(Linkage::Internal),
    );
    let value = function.get_nth_param(0).expect("value").into_int_value();
    let builder = context.create_builder();
    builder.position_at_end(context.append_basic_block(function, "entry"));
    let buffer = builder.build_alloca(
        context.i8_type().array_type(decimal::BUFFER_BYTES),
        "buffer",
    )?;
    let (text, length) = decimal::format_into(&builder, function, buffer, value, true)?;
    let length = builder.build_int_cast(length, size_type, "length.size")?;
    call(&builder, write_bytes, &[text.into(), length.into()])?;
    builder.build_return(None)?;
    Ok(function)
}

fn write_text<'ctx>(
    builder: &Builder<'ctx>,
    size_type: IntType<'ctx>,
    write_bytes: FunctionValue<'ctx>,
    text: &str,
    name: &str,
) -> Result<(), LlvmAdapterError> {
    let global = builder.build_global_string_ptr(text, name)?;
    global.set_linkage(Linkage::Private);
    let length = u64::try_from(text.len())
        .map_err(|_| LlvmAdapterError::Build("abort text 长度超出 u64".to_owned()))?;
    call(
        builder,
        write_bytes,
        &[
            global.as_pointer_value().into(),
            size_type.const_int(length, false).into(),
        ],
    )
}

fn call<'ctx>(
    builder: &Builder<'ctx>,
    function: FunctionValue<'ctx>,
    arguments: &[BasicMetadataValueEnum<'ctx>],
) -> Result<(), LlvmAdapterError> {
    builder.build_call(function, arguments, "")?;
    Ok(())
}
