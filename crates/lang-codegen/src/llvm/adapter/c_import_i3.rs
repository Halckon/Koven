//! I3 private backend prototype: unified C-import call-site plan gate with
//! explicit pointer-return ownership (`Borrowed` vs. `OwnedByCAllocator` with an
//! explicit release symbol) and pre-emit J22 Rule #2 retention validation.
//!
//! Strictly `#[cfg(test)]` evidence only. Does NOT enable user-facing `extern`,
//! `RawPtr`, or `unsafe` syntax and does NOT alter V1 frontend/verifier contracts.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use inkwell::{
    AddressSpace,
    attributes::AttributeLoc,
    context::Context,
    module::Linkage,
    targets::{FileType, TargetTriple},
    types::{BasicMetadataTypeEnum, BasicType, BasicTypeEnum},
    values::ValueKind,
};

use crate::c_abi::{CArgExtension, CScalarType, CTarget, validate_c_export_symbol_name};

use super::super::{LlvmAdapterError, native_target_machine};
use super::c_import_i1::{apply_ext_attr, apply_ext_attr_to_call_site};
use super::c_import_i2::{CImportI2Param, CImportI2Return};

/// Explicit ownership contract for a C-import return value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum CImportI3ReturnOwnership {
    /// `void` or scalar value return (no pointer ownership).
    None,
    /// Borrowed pointer valid only for the documented C lifetime; caller must NOT free.
    Borrowed,
    /// Pointer allocated by the C side; MUST name an explicit release symbol declared
    /// in the same I3 plan taking one `OpaqueMutPtr` and returning `Void`.
    OwnedByCAllocator { release_symbol: String },
}

/// Parameter descriptor with explicit nullability and J22 Rule #2 retention metadata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CImportI3ParamSpec {
    pub kind: CImportI2Param,
    pub nullable: bool,
    pub retained_after_call: bool,
    pub explicit_raw_ptr: bool,
}

impl CImportI3ParamSpec {
    pub(super) fn scalar(ty: CScalarType) -> Self {
        Self {
            kind: CImportI2Param::Scalar(ty),
            nullable: false,
            retained_after_call: false,
            explicit_raw_ptr: false,
        }
    }

    pub(super) fn borrowed_ptr(kind: CImportI2Param, nullable: bool) -> Self {
        Self {
            kind,
            nullable,
            retained_after_call: false,
            explicit_raw_ptr: false,
        }
    }
}

/// Unified I3 private backend declaration for one external C function.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CImportI3FnPlan {
    pub symbol_name: String,
    pub params: Vec<CImportI3ParamSpec>,
    pub ret: CImportI2Return,
    pub ret_ownership: CImportI3ReturnOwnership,
}

/// Structured pre-emit rejection errors for I3 C-import plans.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum CImportI3Error {
    EmptyImports,
    DuplicateSymbol(String),
    InvalidSymbol {
        symbol: String,
        reason: String,
    },
    NullabilityOnScalar {
        symbol: String,
        index: usize,
    },
    RawPtrOnScalar {
        symbol: String,
        index: usize,
    },
    RetainedWithoutRawPtr {
        symbol: String,
        index: usize,
    },
    OwnershipMismatch {
        symbol: String,
    },
    MissingReleaseSymbol {
        symbol: String,
        release_symbol: String,
    },
    InvalidReleaseSignature {
        symbol: String,
        release_symbol: String,
    },
}

const I3_SHIM_PREFIX: &str = "koven_i3_call_";

pub(super) fn validate_i3_plan(fns: &[CImportI3FnPlan]) -> Result<(), CImportI3Error> {
    if fns.is_empty() {
        return Err(CImportI3Error::EmptyImports);
    }

    let mut seen = BTreeSet::new();
    let mut by_name: BTreeMap<&str, &CImportI3FnPlan> = BTreeMap::new();

    for item in fns {
        validate_c_export_symbol_name(&item.symbol_name).map_err(|err| {
            CImportI3Error::InvalidSymbol {
                symbol: item.symbol_name.clone(),
                reason: err.to_string(),
            }
        })?;
        if item.symbol_name.starts_with(I3_SHIM_PREFIX) {
            return Err(CImportI3Error::InvalidSymbol {
                symbol: item.symbol_name.clone(),
                reason: format!("symbol collides with reserved shim prefix `{I3_SHIM_PREFIX}`"),
            });
        }
        if !seen.insert(item.symbol_name.as_str()) {
            return Err(CImportI3Error::DuplicateSymbol(item.symbol_name.clone()));
        }
        by_name.insert(item.symbol_name.as_str(), item);

        for (index, param) in item.params.iter().enumerate() {
            let is_scalar = matches!(param.kind, CImportI2Param::Scalar(_));
            if param.nullable && is_scalar {
                return Err(CImportI3Error::NullabilityOnScalar {
                    symbol: item.symbol_name.clone(),
                    index,
                });
            }
            if param.explicit_raw_ptr && is_scalar {
                return Err(CImportI3Error::RawPtrOnScalar {
                    symbol: item.symbol_name.clone(),
                    index,
                });
            }
            if param.retained_after_call && !param.explicit_raw_ptr {
                return Err(CImportI3Error::RetainedWithoutRawPtr {
                    symbol: item.symbol_name.clone(),
                    index,
                });
            }
        }

        match (&item.ret, &item.ret_ownership) {
            (
                CImportI2Return::Void | CImportI2Return::Scalar(_),
                CImportI3ReturnOwnership::None,
            ) => {}
            (
                CImportI2Return::OpaquePtr,
                CImportI3ReturnOwnership::Borrowed
                | CImportI3ReturnOwnership::OwnedByCAllocator { .. },
            ) => {}
            _ => {
                return Err(CImportI3Error::OwnershipMismatch {
                    symbol: item.symbol_name.clone(),
                });
            }
        }
    }

    for item in fns {
        if let CImportI3ReturnOwnership::OwnedByCAllocator { release_symbol } = &item.ret_ownership
        {
            validate_c_export_symbol_name(release_symbol).map_err(|err| {
                CImportI3Error::InvalidSymbol {
                    symbol: release_symbol.clone(),
                    reason: err.to_string(),
                }
            })?;
            let Some(release_fn) = by_name.get(release_symbol.as_str()) else {
                return Err(CImportI3Error::MissingReleaseSymbol {
                    symbol: item.symbol_name.clone(),
                    release_symbol: release_symbol.clone(),
                });
            };
            let valid_sig = release_fn.ret == CImportI2Return::Void
                && release_fn.params.len() == 1
                && matches!(release_fn.params[0].kind, CImportI2Param::OpaqueMutPtr)
                && !release_fn.params[0].retained_after_call;
            if !valid_sig {
                return Err(CImportI3Error::InvalidReleaseSignature {
                    symbol: item.symbol_name.clone(),
                    release_symbol: release_symbol.clone(),
                });
            }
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

fn build_i3_module<'ctx>(
    context: &'ctx Context,
    target: CTarget,
    triple_str: &str,
    data_layout: Option<inkwell::data_layout::DataLayout>,
    fns: &[CImportI3FnPlan],
) -> Result<inkwell::module::Module<'ctx>, LlvmAdapterError> {
    let module = context.create_module("koven_c_import_i3");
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
            match param.kind {
                CImportI2Param::Scalar(scalar) => {
                    param_types.push(c_scalar_basic_type(context, scalar).into());
                    param_exts.push(CArgExtension::for_scalar(target, scalar));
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
        let shim_name = format!("{I3_SHIM_PREFIX}{}", item.symbol_name);
        let shim_fn = module.add_function(&shim_name, fn_type, Some(Linkage::External));

        for (idx, ext) in param_exts.iter().copied().enumerate() {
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
        for (idx, ext) in param_exts.into_iter().enumerate() {
            apply_ext_attr_to_call_site(context, call, AttributeLoc::Param(idx as u32), ext);
        }
        apply_ext_attr_to_call_site(context, call, AttributeLoc::Return, ret_ext);

        match item.ret {
            CImportI2Return::Void => {
                builder.build_return(None)?;
            }
            CImportI2Return::Scalar(_) | CImportI2Return::OpaquePtr => {
                let ret = match call.try_as_basic_value() {
                    ValueKind::Basic(val) => val,
                    ValueKind::Instruction(_) => {
                        return Err(LlvmAdapterError::Build(format!(
                            "I3 C import `{}` expected return value",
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

pub(super) fn emit_c_import_i3_ir(
    target: CTarget,
    fns: &[CImportI3FnPlan],
) -> Result<String, LlvmAdapterError> {
    validate_i3_plan(fns)
        .map_err(|err| LlvmAdapterError::Build(format!("invalid I3 C import plan: {err:?}")))?;
    let context = Context::create();
    let module = build_i3_module(&context, target, target.triple(), None, fns)?;
    Ok(module.print_to_string().to_string())
}

pub(super) fn emit_c_import_i3_object(
    target: CTarget,
    fns: &[CImportI3FnPlan],
    object_path: &Path,
) -> Result<(), LlvmAdapterError> {
    validate_i3_plan(fns)
        .map_err(|err| LlvmAdapterError::Build(format!("invalid I3 C import plan: {err:?}")))?;
    let host = CTarget::host()
        .map_err(|err| LlvmAdapterError::Build(format!("unsupported host target: {err}")))?;
    if target != host {
        return Err(LlvmAdapterError::Build(format!(
            "I3 object emission requires host target `{}` (got `{}`)",
            host.triple(),
            target.triple()
        )));
    }
    let (triple, target_machine) = native_target_machine()?;
    let context = Context::create();
    let target_data = target_machine.get_target_data();
    let triple_str = triple.as_str().to_string_lossy();
    let module = build_i3_module(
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
        .map_err(|err| LlvmAdapterError::Object(format!("write I3 import object: {err}")))
}
