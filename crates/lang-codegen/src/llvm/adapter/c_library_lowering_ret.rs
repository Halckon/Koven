//! Return-value dispatch helpers for C ABI export wrappers.

use inkwell::{
    builder::Builder,
    values::{CallSiteValue, FunctionValue, IntValue, PointerValue, ValueKind},
};

use crate::{
    c_abi::{CFnAbiPlan, CLibraryExportPlan, CResultPlan, CScalarType},
    ssa::model::SsaTypeId,
};

use super::super::super::LlvmAdapterError;
use super::super::ModuleLowerer;

pub(super) type OutBufParams<'ctx> = (PointerValue<'ctx>, IntValue<'ctx>, PointerValue<'ctx>);
pub(super) type InOutStringWriteback<'a, 'ctx> = (
    PointerValue<'ctx>,
    IntValue<'ctx>,
    PointerValue<'ctx>,
    PointerValue<'ctx>,
    SsaTypeId,
    &'a str,
);

impl<'ctx, 'llvm, 'ssa, 'sources> ModuleLowerer<'ctx, 'llvm, 'ssa, 'sources> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn emit_c_export_return(
        &self,
        builder: &Builder<'ctx>,
        wrapper: FunctionValue<'ctx>,
        export: &CFnAbiPlan,
        export_plan: &CLibraryExportPlan,
        call_site: CallSiteValue<'ctx>,
        (out_buf_params, out_nullable_ptr, out_pod_ptr): (
            Option<OutBufParams<'ctx>>,
            Option<PointerValue<'ctx>>,
            Option<PointerValue<'ctx>>,
        ),
        inout_string_writebacks: &[InOutStringWriteback<'_, 'ctx>],
    ) -> Result<(), LlvmAdapterError> {
        match export.result {
            CResultPlan::Void => {
                if inout_string_writebacks.is_empty() {
                    builder.build_return(None)?;
                } else {
                    let status = self.lower_inout_string_writebacks(
                        builder,
                        wrapper,
                        inout_string_writebacks,
                    )?;
                    builder.build_return(Some(&status))?;
                }
            }
            CResultPlan::Direct { ty, .. } => {
                let ret_val = match call_site.try_as_basic_value() {
                    ValueKind::Basic(value) => value,
                    ValueKind::Instruction(_) => {
                        return Err(LlvmAdapterError::Build(format!(
                            "C export `{}` expected scalar return value from internal function",
                            export.export_name
                        )));
                    }
                };
                if inout_string_writebacks.is_empty() {
                    builder.build_return(Some(&ret_val))?;
                } else {
                    let out_val = out_pod_ptr
                        .expect("Direct return with inout String always has out_val pointer");
                    if ty == CScalarType::Bool {
                        let out_byte = builder.build_int_z_extend(
                            ret_val.into_int_value(),
                            self.context.i8_type(),
                            "out_bool_byte",
                        )?;
                        builder.build_store(out_val, out_byte)?;
                    } else {
                        builder.build_store(out_val, ret_val)?;
                    }
                    let status = self.lower_inout_string_writebacks(
                        builder,
                        wrapper,
                        inout_string_writebacks,
                    )?;
                    builder.build_return(Some(&status))?;
                }
            }
            CResultPlan::StringBuffer | CResultPlan::NullableStringBuffer => {
                let inout_status = if inout_string_writebacks.is_empty() {
                    None
                } else {
                    Some(self.lower_inout_string_writebacks(
                        builder,
                        wrapper,
                        inout_string_writebacks,
                    )?)
                };
                let out_buf =
                    out_buf_params.expect("StringBuffer return always has out_buf_params");
                self.lower_string_buffer_return(
                    builder,
                    wrapper,
                    export,
                    call_site,
                    out_buf,
                    (
                        export.result == CResultPlan::NullableStringBuffer,
                        inout_status,
                    ),
                )?;
            }
            CResultPlan::NullableScalarOut { ty } => {
                let inout_status = if inout_string_writebacks.is_empty() {
                    None
                } else {
                    Some(self.lower_inout_string_writebacks(
                        builder,
                        wrapper,
                        inout_string_writebacks,
                    )?)
                };
                let out_val =
                    out_nullable_ptr.expect("NullableScalarOut return always has out_val pointer");
                self.lower_nullable_return(
                    builder,
                    wrapper,
                    export,
                    call_site,
                    (ty == CScalarType::Bool, None, inout_status),
                    out_val,
                )?;
            }
            CResultPlan::NullablePodStructOut { struct_index } => {
                let inout_status = if inout_string_writebacks.is_empty() {
                    None
                } else {
                    Some(self.lower_inout_string_writebacks(
                        builder,
                        wrapper,
                        inout_string_writebacks,
                    )?)
                };
                let out_val = out_nullable_ptr
                    .expect("NullablePodStructOut return always has out_val pointer");
                let pod_bool_out = export_plan.pod_structs[struct_index]
                    .has_bool_field(&export_plan.pod_structs)
                    .then_some((export_plan.pod_structs.as_slice(), struct_index));
                self.lower_nullable_return(
                    builder,
                    wrapper,
                    export,
                    call_site,
                    (false, pod_bool_out, inout_status),
                    out_val,
                )?;
            }
            CResultPlan::PodStructOut { struct_index } => {
                let out_val = out_pod_ptr.expect("PodStructOut return always has out_val pointer");
                self.lower_pod_struct_return(
                    builder,
                    wrapper,
                    export,
                    &export_plan.pod_structs,
                    struct_index,
                    call_site,
                    out_val,
                    inout_string_writebacks,
                )?;
            }
            CResultPlan::OpaqueHandleOut { .. } | CResultPlan::NullableOpaqueHandleOut { .. } => {
                self.lower_opaque_handle_return(
                    builder,
                    wrapper,
                    export,
                    call_site,
                    out_pod_ptr,
                    inout_string_writebacks,
                    matches!(export.result, CResultPlan::NullableOpaqueHandleOut { .. }),
                )?;
            }
        }
        Ok(())
    }
}
