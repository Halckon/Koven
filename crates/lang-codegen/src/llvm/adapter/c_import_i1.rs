//! I1 private backend prototype: Koven -> C ABI scalar/Unit reverse import.
//!
//! Strictly `#[cfg(test)]` evidence only. Does NOT enable user-facing `extern`,
//! `RawPtr`, or `unsafe` syntax and does NOT alter V1 frontend/verifier contracts.
//! Reuses `c_abi::CCallSitePlan` (`CCallDirection::ReverseImport`), `CScalarType`,
//! `CArgExtension`, and `validate_c_export_symbol_name`.

use std::{collections::BTreeSet, path::Path};

use inkwell::{
    attributes::{Attribute, AttributeLoc},
    context::Context,
    module::Linkage,
    targets::FileType,
    types::{BasicMetadataTypeEnum, BasicType, BasicTypeEnum},
    values::{CallSiteValue, FunctionValue, ValueKind},
};

use crate::c_abi::{
    AbiFamily, CArgExtension, CCallDirection, CCallSitePlan, CResultPlan, CScalarType, CSlotKind,
    validate_c_export_symbol_name,
};

use super::super::{LlvmAdapterError, native_target_machine};

/// Structured validation error for the I1 scalar/Unit C-import backend prototype.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum CImportI1Error {
    /// Plan was not classified under `AbiFamily::C`.
    NonCFamily,
    /// Call-site direction must be `CCallDirection::ReverseImport`.
    WrongDirection,
    /// Empty import list.
    EmptyImports,
    /// Duplicate external C symbol name.
    DuplicateSymbol(String),
    /// Invalid C symbol identifier or reserved name.
    InvalidSymbol { symbol: String, reason: String },
    /// Parameter slot is outside the I1 scalar-only by-value boundary.
    UnsupportedParameter { symbol: String, index: usize },
    /// Return plan is outside the I1 `Unit` / scalar direct-return boundary.
    UnsupportedReturn { symbol: String },
}

fn c_scalar_basic_type<'ctx>(context: &'ctx Context, scalar: CScalarType) -> BasicTypeEnum<'ctx> {
    match scalar {
        CScalarType::Bool => context.bool_type().into(),
        CScalarType::Int8 | CScalarType::Uint8 => context.i8_type().into(),
        CScalarType::Int16 | CScalarType::Uint16 => context.i16_type().into(),
        CScalarType::Char | CScalarType::Int32 | CScalarType::Uint32 => context.i32_type().into(),
        CScalarType::Int64 | CScalarType::Uint64 => context.i64_type().into(),
        CScalarType::Float32 => context.f32_type().into(),
        CScalarType::Float64 => context.f64_type().into(),
    }
}

pub(super) fn apply_ext_attr(
    context: &Context,
    function: FunctionValue<'_>,
    loc: AttributeLoc,
    ext: CArgExtension,
) {
    if let Some(name) = ext.llvm_attribute_name() {
        let kind = Attribute::get_named_enum_kind_id(name);
        if kind != 0 {
            function.add_attribute(loc, context.create_enum_attribute(kind, 0));
        }
    }
}

pub(super) fn apply_ext_attr_to_call_site(
    context: &Context,
    call: CallSiteValue<'_>,
    loc: AttributeLoc,
    ext: CArgExtension,
) {
    if let Some(name) = ext.llvm_attribute_name() {
        let kind = Attribute::get_named_enum_kind_id(name);
        if kind != 0 {
            call.add_attribute(loc, context.create_enum_attribute(kind, 0));
        }
    }
}

/// Validates a slice of `CCallSitePlan` records against the strict I1 scalar/Unit boundary.
pub(super) fn validate_i1_import_plans(plans: &[CCallSitePlan]) -> Result<(), CImportI1Error> {
    if plans.is_empty() {
        return Err(CImportI1Error::EmptyImports);
    }
    let mut seen = BTreeSet::new();
    for plan in plans {
        if plan.family != AbiFamily::C {
            return Err(CImportI1Error::NonCFamily);
        }
        if plan.direction != CCallDirection::ReverseImport {
            return Err(CImportI1Error::WrongDirection);
        }
        validate_c_export_symbol_name(&plan.symbol_name).map_err(|err| {
            CImportI1Error::InvalidSymbol {
                symbol: plan.symbol_name.clone(),
                reason: err.to_string(),
            }
        })?;
        if !seen.insert(plan.symbol_name.as_str()) {
            return Err(CImportI1Error::DuplicateSymbol(plan.symbol_name.clone()));
        }
        for (index, slot) in plan.physical_arguments.iter().enumerate() {
            if !matches!(slot.kind, CSlotKind::Scalar(_)) {
                return Err(CImportI1Error::UnsupportedParameter {
                    symbol: plan.symbol_name.clone(),
                    index,
                });
            }
        }
        if !matches!(plan.result, CResultPlan::Void | CResultPlan::Direct { .. }) {
            return Err(CImportI1Error::UnsupportedReturn {
                symbol: plan.symbol_name.clone(),
            });
        }
    }
    Ok(())
}

/// Builds and verifies the LLVM IR module for a validated slice of `CCallSitePlan` records,
/// returning the textual IR for cross-target ABI attribute inspection (`signext` / `zeroext`).
pub(super) fn emit_c_import_i1_ir(
    target: crate::c_abi::CTarget,
    plans: &[CCallSitePlan],
) -> Result<String, LlvmAdapterError> {
    validate_i1_import_plans(plans)
        .map_err(|err| LlvmAdapterError::Build(format!("invalid I1 C import plan: {err:?}")))?;
    let context = Context::create();
    let module = build_i1_module(&context, target.triple(), None, plans)?;
    Ok(module.print_to_string().to_string())
}

fn build_i1_module<'ctx>(
    context: &'ctx Context,
    triple_str: &str,
    data_layout: Option<inkwell::data_layout::DataLayout>,
    plans: &[CCallSitePlan],
) -> Result<inkwell::module::Module<'ctx>, LlvmAdapterError> {
    let module = context.create_module("koven_c_import_i1");
    module.set_triple(&inkwell::targets::TargetTriple::create(triple_str));
    if let Some(layout) = data_layout {
        module.set_data_layout(&layout);
    }

    let builder = context.create_builder();
    for plan in plans {
        let param_types: Vec<BasicMetadataTypeEnum<'_>> = plan
            .physical_arguments
            .iter()
            .map(|slot| match slot.kind {
                CSlotKind::Scalar(scalar) => c_scalar_basic_type(context, scalar).into(),
                _ => unreachable!("validated as Scalar"),
            })
            .collect();

        let fn_type = match plan.result {
            CResultPlan::Void => context.void_type().fn_type(&param_types, false),
            CResultPlan::Direct { ty, .. } => {
                c_scalar_basic_type(context, ty).fn_type(&param_types, false)
            }
            _ => unreachable!("validated as Void or Direct"),
        };

        let ext_fn = module.add_function(&plan.symbol_name, fn_type, Some(Linkage::External));
        let shim_name = format!("koven_i1_call_{}", plan.symbol_name);
        let shim_fn = module.add_function(&shim_name, fn_type, Some(Linkage::External));

        for (idx, slot) in plan.physical_arguments.iter().enumerate() {
            let loc = AttributeLoc::Param(idx as u32);
            apply_ext_attr(context, ext_fn, loc, slot.extension);
            apply_ext_attr(context, shim_fn, loc, slot.extension);
        }
        if let CResultPlan::Direct { extension, .. } = plan.result {
            apply_ext_attr(context, ext_fn, AttributeLoc::Return, extension);
            apply_ext_attr(context, shim_fn, AttributeLoc::Return, extension);
        }

        let entry = context.append_basic_block(shim_fn, "entry");
        builder.position_at_end(entry);
        let args: Vec<_> = shim_fn.get_params().into_iter().map(Into::into).collect();
        let call = builder.build_call(ext_fn, &args, "")?;
        for (idx, slot) in plan.physical_arguments.iter().enumerate() {
            apply_ext_attr_to_call_site(
                context,
                call,
                AttributeLoc::Param(idx as u32),
                slot.extension,
            );
        }
        if let CResultPlan::Direct { extension, .. } = plan.result {
            apply_ext_attr_to_call_site(context, call, AttributeLoc::Return, extension);
        }
        match plan.result {
            CResultPlan::Void => {
                builder.build_return(None)?;
            }
            CResultPlan::Direct { .. } => {
                let ret = match call.try_as_basic_value() {
                    ValueKind::Basic(val) => val,
                    ValueKind::Instruction(_) => {
                        return Err(LlvmAdapterError::Build(format!(
                            "I1 C import `{}` expected scalar return value",
                            plan.symbol_name
                        )));
                    }
                };
                builder.build_return(Some(&ret))?;
            }
            _ => unreachable!("validated as Void or Direct"),
        }
    }

    module
        .verify()
        .map_err(|err| LlvmAdapterError::Build(err.to_string()))?;
    Ok(module)
}

/// Emits a verified LLVM object declaring each validated external C symbol and defining
/// thin test-harness shims `koven_i1_call_<symbol>` that invoke them via C ABI.
pub(super) fn emit_c_import_i1_object(
    plans: &[CCallSitePlan],
    object_path: &Path,
) -> Result<(), LlvmAdapterError> {
    validate_i1_import_plans(plans)
        .map_err(|err| LlvmAdapterError::Build(format!("invalid I1 C import plan: {err:?}")))?;

    let (triple, target_machine) = native_target_machine()?;
    let context = Context::create();
    let target_data = target_machine.get_target_data();
    let triple_str = triple.as_str().to_string_lossy();
    let module = build_i1_module(
        &context,
        &triple_str,
        Some(target_data.get_data_layout()),
        plans,
    )?;

    let buffer = target_machine
        .write_to_memory_buffer(&module, FileType::Object)
        .map_err(|err| LlvmAdapterError::Object(err.to_string()))?;
    std::fs::write(object_path, buffer.as_slice())
        .map_err(|err| LlvmAdapterError::Object(format!("write I1 import object: {err}")))
}
