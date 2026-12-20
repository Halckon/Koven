//! Transfer the result returned by the Koven entry to the native process boundary.

use inkwell::{
    IntPredicate,
    builder::Builder,
    module::Module as LlvmModule,
    values::{BasicValueEnum, FunctionValue, IntValue, StructValue, ValueKind},
};
use lang_frontend::type_checking::BuiltinType;

use crate::{
    llvm::{
        LlvmAdapterError, decimal, float_display, runtime::RuntimeAbi, tagged, type_map::TypeMap,
    },
    ssa::model::{FunctionId, SsaTypeId, SsaTypeKind},
};

use super::{StringView, boolean_view, encode_char, view};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ResultEntryPlan {
    pub(crate) carrier: SsaTypeId,
    pub(crate) error: SsaTypeId,
    pub(crate) err_variant: usize,
    pub(crate) display: ResultErrorDisplay,
    pub(crate) drop_carrier: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ResultErrorDisplay {
    String,
    Nominal {
        formatter: FunctionId,
        string: SsaTypeId,
    },
    Scalar(ScalarErrorDisplay),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScalarErrorDisplay {
    Integer { bits: u16, signed: bool },
    Float { single: bool },
    Boolean,
    Char,
}

impl ScalarErrorDisplay {
    pub(crate) const fn for_builtin(builtin: BuiltinType) -> Option<Self> {
        let (bits, signed) = match builtin {
            BuiltinType::Byte => (8, true),
            BuiltinType::Short => (16, true),
            BuiltinType::Int => (32, true),
            BuiltinType::Long => (64, true),
            BuiltinType::UByte => (8, false),
            BuiltinType::UShort => (16, false),
            BuiltinType::UInt => (32, false),
            BuiltinType::ULong => (64, false),
            BuiltinType::Float => return Some(Self::Float { single: true }),
            BuiltinType::Double => return Some(Self::Float { single: false }),
            BuiltinType::Boolean => return Some(Self::Boolean),
            BuiltinType::Char => return Some(Self::Char),
            _ => return None,
        };
        Some(Self::Integer { bits, signed })
    }

    pub(crate) fn ssa_type(self) -> SsaTypeKind {
        match self {
            Self::Integer { bits, signed } => SsaTypeKind::Integer { bits, signed },
            Self::Float { single: true } => SsaTypeKind::Float32,
            Self::Float { single: false } => SsaTypeKind::Float64,
            Self::Boolean => SsaTypeKind::Boolean,
            Self::Char => SsaTypeKind::Char,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct ResultLowering<'ctx> {
    plan: ResultEntryPlan,
    formatter: Option<(FunctionValue<'ctx>, SsaTypeId)>,
}

impl<'ctx> ResultLowering<'ctx> {
    pub(super) fn bind(
        plan: ResultEntryPlan,
        declared: impl Fn(FunctionId) -> Option<FunctionValue<'ctx>>,
    ) -> Result<Self, LlvmAdapterError> {
        let formatter = match plan.display {
            ResultErrorDisplay::Nominal { formatter, string } => {
                let value = declared(formatter).ok_or_else(|| {
                    LlvmAdapterError::InvalidEntry(
                        "validated Display formatter is missing".to_owned(),
                    )
                })?;
                Some((value, string))
            }
            _ => None,
        };
        Ok(Self { plan, formatter })
    }
}

pub(super) fn finish<'ctx>(
    llvm: &LlvmModule<'ctx>,
    builder: &Builder<'ctx>,
    function: FunctionValue<'ctx>,
    types: &TypeMap<'ctx>,
    runtime: &RuntimeAbi<'ctx>,
    ResultLowering { plan, formatter }: ResultLowering<'ctx>,
    owner: StructValue<'ctx>,
) -> Result<IntValue<'ctx>, LlvmAdapterError> {
    let context = llvm.get_context();
    let discriminant = tagged::discriminant(builder, types, plan.carrier, owner, "result.tag")?;
    let err_tag = u32::try_from(plan.err_variant).map_err(|_| {
        LlvmAdapterError::InvalidEntry("native Result Err discriminant exceeds i32".to_owned())
    })?;
    let is_error = builder.build_int_compare(
        IntPredicate::EQ,
        discriminant,
        discriminant.get_type().const_int(u64::from(err_tag), false),
        "result.is_err",
    )?;
    let render_err = context.append_basic_block(function, "result.err");
    let cleanup = context.append_basic_block(function, "result.cleanup");
    builder.build_conditional_branch(is_error, render_err, cleanup)?;

    builder.position_at_end(render_err);
    // The successful arm has no error payload. Only the checked Err edge can read these bytes.
    let payload = tagged::payload_place(
        builder,
        types,
        plan.carrier,
        plan.err_variant,
        owner,
        "result.payload",
    )?;
    let layout = types.tagged_layout(plan.carrier)?;
    let error_layout = layout
        .payloads
        .get(plan.err_variant)
        .copied()
        .ok_or_else(|| {
            LlvmAdapterError::InvalidEntry(
                "native Result Err payload has no LLVM layout".to_owned(),
            )
        })?;
    let error = builder.build_struct_gep(error_layout, payload, 0, "result.error")?;
    if let Some((formatter, string)) = formatter {
        // The borrowed receiver points into the live Err carrier for the formatter call.
        let ValueKind::Basic(BasicValueEnum::StructValue(text_owner)) = builder
            .build_call(formatter, &[error.into()], "result.formatted")?
            .try_as_basic_value()
        else {
            return Err(LlvmAdapterError::InvalidEntry(
                "native Display formatter must return an owned String".to_owned(),
            ));
        };
        let text = view(builder, text_owner, "result.text")?;
        runtime.emit_process_error(llvm, builder, text.bytes(), text.length())?;
        runtime.emit_drop(builder, string, text_owner.into())?;
    } else {
        let error =
            builder.build_load(types.basic_type(plan.error)?, error, "result.error.value")?;
        let text = builtin_view(llvm, builder, function, runtime, plan.display, error)?;
        runtime.emit_process_error(llvm, builder, text.bytes(), text.length())?;
    }
    builder.build_unconditional_branch(cleanup)?;

    builder.position_at_end(cleanup);
    if plan.drop_carrier {
        runtime.emit_drop(builder, plan.carrier, owner.into())?;
    }
    Ok(builder.build_int_z_extend(is_error, context.i32_type(), "result.status")?)
}

fn builtin_view<'ctx>(
    llvm: &LlvmModule<'ctx>,
    builder: &Builder<'ctx>,
    function: FunctionValue<'ctx>,
    runtime: &RuntimeAbi<'ctx>,
    display: ResultErrorDisplay,
    value: BasicValueEnum<'ctx>,
) -> Result<StringView<'ctx>, LlvmAdapterError> {
    use ResultErrorDisplay::Scalar;
    let (bytes, length) = match (display, value) {
        (ResultErrorDisplay::String, BasicValueEnum::StructValue(value)) => {
            return view(builder, value, "result.text");
        }
        (Scalar(ScalarErrorDisplay::Float { single }), BasicValueEnum::FloatValue(value)) => {
            return float_display::view(llvm, builder, runtime, value, single, "result");
        }
        (Scalar(ScalarErrorDisplay::Integer { signed, .. }), BasicValueEnum::IntValue(value)) => {
            let buffer_type = llvm
                .get_context()
                .i8_type()
                .array_type(decimal::BUFFER_BYTES);
            let buffer =
                super::super::stack_slot::entry_alloca(builder, buffer_type, "result.decimal")?;
            decimal::format_into(builder, function, buffer, value, signed)?
        }
        (Scalar(ScalarErrorDisplay::Boolean), BasicValueEnum::IntValue(value)) => {
            return boolean_view(llvm, builder, runtime, value, "result.bool");
        }
        (Scalar(ScalarErrorDisplay::Char), BasicValueEnum::IntValue(value)) => {
            let (bytes, length) = encode_char(builder, value)?;
            let buffer =
                super::super::stack_slot::entry_alloca(builder, bytes.get_type(), "result.char")?;
            builder.build_store(buffer, bytes)?;
            (buffer, length)
        }
        _ => {
            return Err(LlvmAdapterError::InvalidEntry(
                "native Result Err payload does not match its Display plan".to_owned(),
            ));
        }
    };
    let length = builder.build_int_cast(length, runtime.size_type(), "result.length")?;
    Ok(StringView::from_valid_utf8(bytes, length))
}
