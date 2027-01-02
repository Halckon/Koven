//! Return-value dispatch helpers for C ABI export wrappers.

use inkwell::{
    IntPredicate,
    builder::Builder,
    values::{CallSiteValue, FunctionValue, IntValue, PointerValue, ValueKind},
};

use crate::{
    c_abi::{CFnAbiPlan, CLibraryExportPlan, CPodStructDef, CResultPlan, CScalarType},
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
type NullableReturnMeta<'a, 'ctx> = (
    bool,
    Option<(&'a [CPodStructDef], usize)>,
    Option<IntValue<'ctx>>,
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

    pub(super) fn lower_string_buffer_return(
        &self,
        builder: &Builder<'ctx>,
        wrapper: FunctionValue<'ctx>,
        export: &CFnAbiPlan,
        call_site: CallSiteValue<'ctx>,
        (out_ptr, out_cap, out_len): (PointerValue<'ctx>, IntValue<'ctx>, PointerValue<'ctx>),
        (nullable, inout_status): (bool, Option<IntValue<'ctx>>),
    ) -> Result<(), LlvmAdapterError> {
        let size_type = self.runtime.size_type();
        let ssa_ty = export
            .result_ssa_type
            .ok_or_else(|| LlvmAdapterError::Build("missing SSA StringOwner return type".into()))?;
        let ret_val = match call_site.try_as_basic_value() {
            ValueKind::Basic(value) => value,
            ValueKind::Instruction(_) => {
                return Err(LlvmAdapterError::Build(format!(
                    "C export `{}` expected StringOwner return value from internal function",
                    export.export_name
                )));
            }
        };
        let ret_struct = ret_val.into_struct_value();
        let src_bytes = builder
            .build_extract_value(ret_struct, 0, "ret_bytes")?
            .into_pointer_value();
        if nullable {
            let is_null = builder.build_is_null(src_bytes, "ret_is_null")?;
            let null_bb = self.context.append_basic_block(wrapper, "out_null");
            let present_bb = self.context.append_basic_block(wrapper, "out_present");
            builder.build_conditional_branch(is_null, null_bb, present_bb)?;
            builder.position_at_end(null_bb);
            let null_base = self.context.i32_type().const_int(2, false);
            let null_code = if let Some(inout_st) = inout_status {
                builder.build_or(inout_st, null_base, "out_null_status")?
            } else {
                null_base
            };
            builder.build_return(Some(&null_code))?;
            builder.position_at_end(present_bb);
        }
        let ret_len = builder
            .build_extract_value(ret_struct, 1, "ret_len")?
            .into_int_value();
        builder.build_store(out_len, ret_len)?;

        let fits = builder.build_int_compare(IntPredicate::ULE, ret_len, out_cap, "out_fits")?;
        let fits_bb = self.context.append_basic_block(wrapper, "out_fits");
        let copy_bb = self.context.append_basic_block(wrapper, "out_copy");
        let too_small_bb = self.context.append_basic_block(wrapper, "out_too_small");
        let done_bb = self.context.append_basic_block(wrapper, "out_done");
        builder.build_conditional_branch(fits, fits_bb, too_small_bb)?;

        builder.position_at_end(fits_bb);
        let has_bytes = builder.build_int_compare(
            IntPredicate::NE,
            ret_len,
            size_type.const_zero(),
            "out_has_bytes",
        )?;
        builder.build_conditional_branch(has_bytes, copy_bb, done_bb)?;

        builder.position_at_end(copy_bb);
        builder.build_memcpy(out_ptr, 1, src_bytes, 1, ret_len)?;
        builder.build_unconditional_branch(done_bb)?;

        builder.position_at_end(too_small_bb);
        builder.build_unconditional_branch(done_bb)?;

        builder.position_at_end(done_bb);
        let status_phi = builder.build_phi(self.context.i32_type(), "out_status")?;
        let ok_code = self.context.i32_type().const_int(0, false);
        let small_code = self.context.i32_type().const_int(1, false);
        status_phi.add_incoming(&[
            (&ok_code, fits_bb),
            (&ok_code, copy_bb),
            (&small_code, too_small_bb),
        ]);
        self.runtime.emit_drop(builder, ssa_ty, ret_val)?;
        let base_status = status_phi.as_basic_value().into_int_value();
        let status = if let Some(inout_st) = inout_status {
            builder.build_or(base_status, inout_st, "out_merged_status")?
        } else {
            base_status
        };
        builder.build_return(Some(&status))?;
        Ok(())
    }

    pub(super) fn lower_nullable_return(
        &self,
        builder: &Builder<'ctx>,
        wrapper: FunctionValue<'ctx>,
        export: &CFnAbiPlan,
        call_site: CallSiteValue<'ctx>,
        (bool_scalar_out, pod_bool_out, inout_status): NullableReturnMeta<'_, 'ctx>,
        out_val: PointerValue<'ctx>,
    ) -> Result<(), LlvmAdapterError> {
        let ret_val = match call_site.try_as_basic_value() {
            ValueKind::Basic(value) => value.into_struct_value(),
            ValueKind::Instruction(_) => {
                return Err(LlvmAdapterError::Build(format!(
                    "C export `{}` expected InlineNullable return value from internal function",
                    export.export_name
                )));
            }
        };
        let present = builder
            .build_extract_value(ret_val, 0, "ret_present")?
            .into_int_value();
        let some_bb = self.context.append_basic_block(wrapper, "out_some");
        let done_bb = self.context.append_basic_block(wrapper, "out_done");
        builder.build_conditional_branch(present, some_bb, done_bb)?;

        builder.position_at_end(some_bb);
        let payload = builder.build_extract_value(ret_val, 1, "ret_payload")?;
        if bool_scalar_out {
            let out_byte = builder.build_int_z_extend(
                payload.into_int_value(),
                self.context.i8_type(),
                "out_bool_byte",
            )?;
            builder.build_store(out_val, out_byte)?;
        } else if let Some((pod_structs, struct_idx)) = pod_bool_out {
            let c_ty = self.pod_struct_c_llvm_type(pod_structs, struct_idx);
            let c_val = self.pod_struct_to_c_value(
                builder,
                (pod_structs, struct_idx),
                c_ty,
                payload,
                "out_pod",
            )?;
            builder.build_store(out_val, c_val)?;
        } else {
            builder.build_store(out_val, payload)?;
        }
        builder.build_unconditional_branch(done_bb)?;

        builder.position_at_end(done_bb);
        if let Some(inout_st) = inout_status {
            let null_bit = builder.build_select(
                present,
                self.context.i32_type().const_zero(),
                self.context.i32_type().const_int(2, false),
                "out_null_bit",
            )?;
            let status = builder.build_or(inout_st, null_bit.into_int_value(), "out_status")?;
            builder.build_return(Some(&status))?;
        } else {
            builder.build_return(Some(&present))?;
        }
        Ok(())
    }
}
