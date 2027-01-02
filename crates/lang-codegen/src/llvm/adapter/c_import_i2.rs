//! I2 private backend prototype: Koven -> C ABI borrowed pointers, explicit C strings,
//! opaque pointers, and captureless C callbacks with `void *user_data`.
//!
//! Strictly `#[cfg(test)]` evidence only. Does NOT enable user-facing `extern`,
//! `RawPtr`, or `unsafe` syntax and does NOT alter V1 frontend/verifier contracts.

use std::{collections::BTreeSet, path::Path};

use inkwell::{
    AddressSpace,
    attributes::{Attribute, AttributeLoc},
    context::Context,
    module::Linkage,
    targets::{FileType, TargetTriple},
    types::{BasicMetadataTypeEnum, BasicType, BasicTypeEnum},
    values::{FunctionValue, ValueKind},
};

use crate::c_abi::{CArgExtension, CScalarType, CTarget, validate_c_export_symbol_name};

use super::super::{LlvmAdapterError, native_target_machine};

/// Parameter passing class permitted in the I2 C-import backend prototype.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum CImportI2Param {
    /// Direct scalar passed by value (`T`).
    Scalar(CScalarType),
    /// Borrowed read-only pointer to scalar (`const T *`), valid only during the call.
    ConstScalarPtr(CScalarType),
    /// Borrowed exclusive mutable pointer to scalar (`T *`), valid only during the call.
    MutScalarPtr(CScalarType),
    /// Explicit NUL-terminated UTF-8 C string (`const char *`).
    ConstCString,
    /// Opaque read-only pointer (`const void *`).
    OpaqueConstPtr,
    /// Opaque mutable pointer (`void *`).
    OpaqueMutPtr,
    /// Captureless C ABI callback paired with explicit `void *user_data` (J22 Rule #3).
    CallbackWithUserData,
}

/// Return value class permitted in the I2 C-import backend prototype.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CImportI2Return {
    /// C `void`.
    Void,
    /// Direct scalar return with `signext` / `zeroext` attributes where required.
    Scalar(CScalarType),
    /// Opaque borrowed/returned pointer (`void *`).
    OpaquePtr,
}

/// Pure backend declaration for one external C function in the I2 prototype.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CImportI2Fn {
    pub symbol_name: String,
    pub params: Vec<CImportI2Param>,
    pub ret: CImportI2Return,
}

/// Structured validation failure for I2 C-import declarations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum CImportI2Error {
    EmptyImports,
    DuplicateSymbol(String),
    InvalidSymbol { symbol: String, reason: String },
}

pub(super) fn validate_i2_imports(fns: &[CImportI2Fn]) -> Result<(), CImportI2Error> {
    if fns.is_empty() {
        return Err(CImportI2Error::EmptyImports);
    }
    let mut seen = BTreeSet::new();
    for item in fns {
        validate_c_export_symbol_name(&item.symbol_name).map_err(|err| {
            CImportI2Error::InvalidSymbol {
                symbol: item.symbol_name.clone(),
                reason: err.to_string(),
            }
        })?;
        if !seen.insert(item.symbol_name.as_str()) {
            return Err(CImportI2Error::DuplicateSymbol(item.symbol_name.clone()));
        }
    }
    Ok(())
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

fn apply_ext_attr(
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

fn build_i2_module<'ctx>(
    context: &'ctx Context,
    target: CTarget,
    triple_str: &str,
    data_layout: Option<inkwell::data_layout::DataLayout>,
    fns: &[CImportI2Fn],
) -> Result<inkwell::module::Module<'ctx>, LlvmAdapterError> {
    let module = context.create_module("koven_c_import_i2");
    module.set_triple(&TargetTriple::create(triple_str));
    if let Some(layout) = data_layout {
        module.set_data_layout(&layout);
    }

    let ptr_ty = context.ptr_type(AddressSpace::default());
    let builder = context.create_builder();

    for item in fns {
        let mut param_types: Vec<BasicMetadataTypeEnum<'_>> = Vec::new();
        let mut param_exts: Vec<CArgExtension> = Vec::new();

        for param in &item.params {
            match param {
                CImportI2Param::Scalar(scalar) => {
                    param_types.push(c_scalar_basic_type(context, *scalar).into());
                    param_exts.push(CArgExtension::for_scalar(target, *scalar));
                }
                CImportI2Param::ConstScalarPtr(_)
                | CImportI2Param::MutScalarPtr(_)
                | CImportI2Param::ConstCString
                | CImportI2Param::OpaqueConstPtr
                | CImportI2Param::OpaqueMutPtr => {
                    param_types.push(ptr_ty.into());
                    param_exts.push(CArgExtension::None);
                }
                CImportI2Param::CallbackWithUserData => {
                    // Always lowers as (fn_ptr, void *user_data) per ADR-0055 J22 Rule #3.
                    param_types.push(ptr_ty.into());
                    param_exts.push(CArgExtension::None);
                    param_types.push(ptr_ty.into());
                    param_exts.push(CArgExtension::None);
                }
            }
        }

        let (fn_type, ret_ext) = match item.ret {
            CImportI2Return::Void => (
                context.void_type().fn_type(&param_types, false),
                CArgExtension::None,
            ),
            CImportI2Return::Scalar(scalar) => (
                c_scalar_basic_type(context, scalar).fn_type(&param_types, false),
                CArgExtension::for_scalar(target, scalar),
            ),
            CImportI2Return::OpaquePtr => {
                (ptr_ty.fn_type(&param_types, false), CArgExtension::None)
            }
        };

        let ext_fn = module.add_function(&item.symbol_name, fn_type, Some(Linkage::External));
        let shim_name = format!("koven_i2_call_{}", item.symbol_name);
        let shim_fn = module.add_function(&shim_name, fn_type, Some(Linkage::External));

        for (idx, ext) in param_exts.into_iter().enumerate() {
            let loc = AttributeLoc::Param(idx as u32);
            apply_ext_attr(context, ext_fn, loc, ext);
            apply_ext_attr(context, shim_fn, loc, ext);
        }
        apply_ext_attr(context, ext_fn, AttributeLoc::Return, ret_ext);
        apply_ext_attr(context, shim_fn, AttributeLoc::Return, ret_ext);

        let entry = context.append_basic_block(shim_fn, "entry");
        builder.position_at_end(entry);
        let args: Vec<_> = shim_fn.get_params().into_iter().map(Into::into).collect();
        let call = builder.build_call(ext_fn, &args, "")?;
        match item.ret {
            CImportI2Return::Void => {
                builder.build_return(None)?;
            }
            CImportI2Return::Scalar(_) | CImportI2Return::OpaquePtr => {
                let ret = match call.try_as_basic_value() {
                    ValueKind::Basic(val) => val,
                    ValueKind::Instruction(_) => {
                        return Err(LlvmAdapterError::Build(format!(
                            "I2 C import `{}` expected return value",
                            item.symbol_name
                        )));
                    }
                };
                builder.build_return(Some(&ret))?;
            }
        }
    }

    module
        .verify()
        .map_err(|err| LlvmAdapterError::Build(err.to_string()))?;
    Ok(module)
}

pub(super) fn emit_c_import_i2_ir(
    target: CTarget,
    fns: &[CImportI2Fn],
) -> Result<String, LlvmAdapterError> {
    validate_i2_imports(fns)
        .map_err(|err| LlvmAdapterError::Build(format!("invalid I2 C import plan: {err:?}")))?;
    let context = Context::create();
    let module = build_i2_module(&context, target, target.triple(), None, fns)?;
    Ok(module.print_to_string().to_string())
}

pub(super) fn emit_c_import_i2_object(
    target: CTarget,
    fns: &[CImportI2Fn],
    object_path: &Path,
) -> Result<(), LlvmAdapterError> {
    validate_i2_imports(fns)
        .map_err(|err| LlvmAdapterError::Build(format!("invalid I2 C import plan: {err:?}")))?;
    let (triple, target_machine) = native_target_machine()?;
    let context = Context::create();
    let target_data = target_machine.get_target_data();
    let triple_str = triple.as_str().to_string_lossy();
    let module = build_i2_module(
        &context,
        target,
        &triple_str,
        Some(target_data.get_data_layout()),
        fns,
    )?;
    let buffer = target_machine
        .write_to_memory_buffer(&module, FileType::Object)
        .map_err(|err| LlvmAdapterError::Object(err.to_string()))?;
    std::fs::write(object_path, buffer.as_slice())
        .map_err(|err| LlvmAdapterError::Object(format!("write I2 import object: {err}")))
}
