//! Out-parameter validation and `inout` writeback helpers for C ABI export wrappers.

use inkwell::{
    AddressSpace, IntPredicate,
    builder::Builder,
    module::Linkage,
    types::BasicTypeEnum,
    values::{
        BasicMetadataValueEnum, CallSiteValue, FunctionValue, IntValue, PointerValue, ValueKind,
    },
};

use crate::{
    c_abi::{
        CCallbackSignature, CFnAbiPlan, COpaqueHandleDef, CPodStructDef, CScalarType, CTarget,
    },
    llvm::runtime::AbortMessage,
};

use super::super::super::LlvmAdapterError;
use super::super::ModuleLowerer;
use super::c_scalar_basic_type;

pub(super) enum InOutWritebackKind<'ctx> {
    Scalar(CScalarType),
    NullableScalar(BasicTypeEnum<'ctx>, CScalarType, PointerValue<'ctx>),
    PodStruct(BasicTypeEnum<'ctx>, usize),
    NullablePodStruct(BasicTypeEnum<'ctx>, usize, PointerValue<'ctx>),
    OpaqueHandle,
}

impl<'ctx, 'llvm, 'ssa, 'sources> ModuleLowerer<'ctx, 'llvm, 'ssa, 'sources> {
    pub(super) fn validate_string_buffer_out_params(
        &self,
        builder: &Builder<'ctx>,
        wrapper: FunctionValue<'ctx>,
        base: u32,
    ) -> Result<(PointerValue<'ctx>, IntValue<'ctx>, PointerValue<'ctx>), LlvmAdapterError> {
        let size_type = self.runtime.size_type();
        let out_ptr = wrapper
            .get_nth_param(base)
            .expect("wrapper StringBuffer out_ptr parameter")
            .into_pointer_value();
        let out_cap = wrapper
            .get_nth_param(base + 1)
            .expect("wrapper StringBuffer out_cap parameter")
            .into_int_value();
        let out_len = wrapper
            .get_nth_param(base + 2)
            .expect("wrapper StringBuffer out_len parameter")
            .into_pointer_value();
        let out_len_null = builder.build_is_null(out_len, "out_len_is_null")?;
        self.runtime.abort_if(
            builder,
            wrapper,
            out_len_null,
            "out_len",
            AbortMessage::Text("null out_len pointer passed to C ABI String return"),
        )?;
        let cap_nonzero = builder.build_int_compare(
            IntPredicate::NE,
            out_cap,
            size_type.const_zero(),
            "out_cap_nonzero",
        )?;
        let out_ptr_null = builder.build_is_null(out_ptr, "out_ptr_is_null")?;
        let null_with_cap =
            builder.build_and(cap_nonzero, out_ptr_null, "out_ptr_null_with_cap")?;
        self.runtime.abort_if(
            builder,
            wrapper,
            null_with_cap,
            "out_ptr",
            AbortMessage::Text("null out_ptr passed with non-zero out_cap to C ABI String return"),
        )?;
        Ok((out_ptr, out_cap, out_len))
    }

    pub(super) fn validate_out_val_param(
        &self,
        builder: &Builder<'ctx>,
        wrapper: FunctionValue<'ctx>,
        idx: u32,
        abort_message: &'static str,
    ) -> Result<PointerValue<'ctx>, LlvmAdapterError> {
        let ptr = wrapper
            .get_nth_param(idx)
            .expect("wrapper out_val parameter")
            .into_pointer_value();
        let is_null = builder.build_is_null(ptr, "out_val_is_null")?;
        self.runtime.abort_if(
            builder,
            wrapper,
            is_null,
            "out_val",
            AbortMessage::Text(abort_message),
        )?;
        Ok(ptr)
    }

    pub(super) fn emit_inout_writebacks(
        &self,
        builder: &Builder<'ctx>,
        pod_structs: &[CPodStructDef],
        writebacks: Vec<(
            PointerValue<'ctx>,
            PointerValue<'ctx>,
            InOutWritebackKind<'ctx>,
            &str,
        )>,
    ) -> Result<(), LlvmAdapterError> {
        for (c_ptr, slot, kind, name) in writebacks {
            match kind {
                InOutWritebackKind::Scalar(scalar) => {
                    let scalar_ty = c_scalar_basic_type(self.context, scalar);
                    let updated = builder.build_load(scalar_ty, slot, &format!("{name}_out"))?;
                    if scalar == CScalarType::Bool {
                        let out_byte = builder.build_int_z_extend(
                            updated.into_int_value(),
                            self.context.i8_type(),
                            &format!("{name}_out_byte"),
                        )?;
                        builder.build_store(c_ptr, out_byte)?;
                    } else {
                        builder.build_store(c_ptr, updated)?;
                    }
                }
                InOutWritebackKind::PodStruct(struct_ty, struct_idx) => {
                    let updated = builder.build_load(struct_ty, slot, &format!("{name}_out"))?;
                    if pod_structs[struct_idx].has_bool_field(pod_structs) {
                        let c_ty = self.pod_struct_c_llvm_type(pod_structs, struct_idx);
                        let c_val = self.pod_struct_to_c_value(
                            builder,
                            (pod_structs, struct_idx),
                            c_ty,
                            updated,
                            name,
                        )?;
                        builder.build_store(c_ptr, c_val)?;
                    } else {
                        builder.build_store(c_ptr, updated)?;
                    }
                }
                InOutWritebackKind::OpaqueHandle => {
                    let ptr_ty = self.context.ptr_type(AddressSpace::default());
                    let updated = builder.build_load(ptr_ty, slot, &format!("{name}_out"))?;
                    builder.build_store(c_ptr, updated)?;
                }
                InOutWritebackKind::NullableScalar(nullable_ty, scalar, present_ptr) => {
                    self.emit_nullable_scalar_inout_writeback(
                        builder,
                        c_ptr,
                        present_ptr,
                        slot,
                        nullable_ty,
                        scalar,
                        name,
                    )?;
                }
                InOutWritebackKind::NullablePodStruct(nullable_ty, struct_idx, present_ptr) => {
                    self.emit_nullable_pod_inout_writeback(
                        builder,
                        pod_structs,
                        c_ptr,
                        present_ptr,
                        slot,
                        nullable_ty,
                        struct_idx,
                        name,
                    )?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn define_opaque_handle_free_wrappers(
        &self,
        handles: &[COpaqueHandleDef],
    ) -> Result<(), LlvmAdapterError> {
        let ptr_type = self.context.ptr_type(AddressSpace::default());
        let builder = self.context.create_builder();
        for handle in handles {
            let fn_type = self.context.void_type().fn_type(&[ptr_type.into()], false);
            let wrapper =
                self.llvm
                    .add_function(&handle.free_symbol, fn_type, Some(Linkage::External));
            let param = wrapper
                .get_nth_param(0)
                .expect("handle_free has one pointer parameter")
                .into_pointer_value();
            param.set_name("handle");

            let entry_bb = self.context.append_basic_block(wrapper, "entry");
            let drop_bb = self.context.append_basic_block(wrapper, "drop");
            let done_bb = self.context.append_basic_block(wrapper, "done");

            builder.position_at_end(entry_bb);
            let is_null = builder.build_is_null(param, "handle_is_null")?;
            builder.build_conditional_branch(is_null, done_bb, drop_bb)?;

            builder.position_at_end(drop_bb);
            self.runtime
                .emit_drop(&builder, handle.ssa_type, param.into())?;
            builder.build_unconditional_branch(done_bb)?;

            builder.position_at_end(done_bb);
            builder.build_return(None)?;
        }
        Ok(())
    }

    pub(super) fn lower_callback_param(
        &self,
        builder: &Builder<'ctx>,
        wrapper: FunctionValue<'ctx>,
        spec: (usize, &CCallbackSignature, CTarget, &[CPodStructDef]),
        ptrs: (
            PointerValue<'ctx>,
            PointerValue<'ctx>,
            PointerValue<'ctx>,
            Option<PointerValue<'ctx>>,
        ),
        name: &str,
    ) -> Result<BasicMetadataValueEnum<'ctx>, LlvmAdapterError> {
        let (cb_idx, cb_sig, target, pod_structs) = spec;
        let (c_fn_ptr, user_data, ctx_slot, view_slot) = ptrs;
        let is_null = builder.build_is_null(c_fn_ptr, &format!("{name}_is_null"))?;
        self.runtime.abort_if(
            builder,
            wrapper,
            is_null,
            name,
            AbortMessage::Text("null callback function pointer passed to C ABI parameter"),
        )?;
        let ptr_type = self.context.ptr_type(AddressSpace::default());
        let ctx_ty = self
            .context
            .struct_type(&[ptr_type.into(), ptr_type.into()], false);
        let mut ctx_val = ctx_ty.const_zero();
        ctx_val = builder
            .build_insert_value(ctx_val, c_fn_ptr, 0, &format!("{name}_ctx_fn"))?
            .into_struct_value();
        ctx_val = builder
            .build_insert_value(ctx_val, user_data, 1, &format!("{name}_ctx_data"))?
            .into_struct_value();
        builder.build_store(ctx_slot, ctx_val)?;

        let tramp = self.define_callback_trampoline(cb_idx, cb_sig, target, pod_structs)?;
        let tramp_ptr = tramp.as_global_value().as_pointer_value();
        let view_ty = self
            .context
            .struct_type(&[ptr_type.into(), ptr_type.into()], false);
        let mut view_val = view_ty.const_zero();
        view_val = builder
            .build_insert_value(view_val, tramp_ptr, 0, &format!("{name}_view_code"))?
            .into_struct_value();
        view_val = builder
            .build_insert_value(view_val, ctx_slot, 1, &format!("{name}_view_env"))?
            .into_struct_value();
        if let Some(slot) = view_slot {
            builder.build_store(slot, view_val)?;
            Ok(slot.into())
        } else {
            Ok(view_val.into())
        }
    }

    pub(super) fn lower_nullable_string_view_param(
        &self,
        builder: &Builder<'ctx>,
        wrapper: FunctionValue<'ctx>,
        param: &crate::c_abi::CParamPlan,
        (raw_ptr, len, present): (PointerValue<'ctx>, IntValue<'ctx>, IntValue<'ctx>),
        slot: PointerValue<'ctx>,
    ) -> Result<BasicMetadataValueEnum<'ctx>, LlvmAdapterError> {
        let ssa_ty = param.ssa_type.ok_or_else(|| {
            LlvmAdapterError::Build("missing SSA type for NullableStringView".into())
        })?;
        let string_ty = self.type_map.basic_type(ssa_ty)?.into_struct_type();
        let some_bb = self
            .context
            .append_basic_block(wrapper, &format!("{}_opt_str_some", param.name));
        let none_bb = self
            .context
            .append_basic_block(wrapper, &format!("{}_opt_str_none", param.name));
        let cont_bb = self
            .context
            .append_basic_block(wrapper, &format!("{}_opt_str_cont", param.name));
        builder.build_conditional_branch(present, some_bb, none_bb)?;

        builder.position_at_end(none_bb);
        builder.build_store(slot, string_ty.const_zero())?;
        builder.build_unconditional_branch(cont_bb)?;

        builder.position_at_end(some_bb);
        let _ = self.lower_string_view_param(builder, wrapper, param, raw_ptr, len, slot)?;
        builder.build_unconditional_branch(cont_bb)?;

        builder.position_at_end(cont_bb);
        Ok(slot.into())
    }

    pub(super) fn lower_nullable_slice_view_param(
        &self,
        builder: &Builder<'ctx>,
        wrapper: FunctionValue<'ctx>,
        param: &crate::c_abi::CParamPlan,
        (raw_ptr, len, present): (PointerValue<'ctx>, IntValue<'ctx>, IntValue<'ctx>),
        slot: PointerValue<'ctx>,
        elem_info: (u64, u64, Option<(&[CPodStructDef], usize)>),
    ) -> Result<BasicMetadataValueEnum<'ctx>, LlvmAdapterError> {
        let ssa_ty = param.ssa_type.ok_or_else(|| {
            LlvmAdapterError::Build("missing SSA type for NullableSliceView".into())
        })?;
        let slice_ty = self.type_map.basic_type(ssa_ty)?.into_struct_type();
        let some_bb = self
            .context
            .append_basic_block(wrapper, &format!("{}_opt_slice_some", param.name));
        let none_bb = self
            .context
            .append_basic_block(wrapper, &format!("{}_opt_slice_none", param.name));
        let cont_bb = self
            .context
            .append_basic_block(wrapper, &format!("{}_opt_slice_cont", param.name));
        builder.build_conditional_branch(present, some_bb, none_bb)?;

        builder.position_at_end(none_bb);
        builder.build_store(slot, slice_ty.const_zero())?;
        builder.build_unconditional_branch(cont_bb)?;

        builder.position_at_end(some_bb);
        let _ =
            self.lower_slice_view_param(builder, wrapper, param, (raw_ptr, len), slot, elem_info)?;
        builder.build_unconditional_branch(cont_bb)?;

        builder.position_at_end(cont_bb);
        Ok(slot.into())
    }

    pub(super) fn lower_opaque_handle_param(
        &self,
        builder: &Builder<'ctx>,
        wrapper: FunctionValue<'ctx>,
        raw_ptr: PointerValue<'ctx>,
        slot: PointerValue<'ctx>,
        name: &str,
    ) -> Result<BasicMetadataValueEnum<'ctx>, LlvmAdapterError> {
        let is_null = builder.build_is_null(raw_ptr, &format!("{name}_is_null"))?;
        self.runtime.abort_if(
            builder,
            wrapper,
            is_null,
            name,
            AbortMessage::Text("null handle passed to C ABI parameter"),
        )?;
        builder.build_store(slot, raw_ptr)?;
        Ok(slot.into())
    }

    pub(super) fn lower_opaque_handle_inout_param(
        &self,
        builder: &Builder<'ctx>,
        wrapper: FunctionValue<'ctx>,
        handle_ptr_ptr: PointerValue<'ctx>,
        slot: PointerValue<'ctx>,
        name: &str,
        nullable: bool,
    ) -> Result<BasicMetadataValueEnum<'ctx>, LlvmAdapterError> {
        let ptr_type = self.context.ptr_type(AddressSpace::default());
        let pp_is_null = builder.build_is_null(handle_ptr_ptr, &format!("{name}_pp_is_null"))?;
        self.runtime.abort_if(
            builder,
            wrapper,
            pp_is_null,
            &format!("{name}_pp"),
            AbortMessage::Text("null inout handle pointer passed to C ABI parameter"),
        )?;
        let loaded_handle = builder
            .build_load(ptr_type, handle_ptr_ptr, &format!("{name}_in_handle"))?
            .into_pointer_value();
        if !nullable {
            let h_is_null = builder.build_is_null(loaded_handle, &format!("{name}_is_null"))?;
            self.runtime.abort_if(
                builder,
                wrapper,
                h_is_null,
                name,
                AbortMessage::Text("null inout handle passed to C ABI parameter"),
            )?;
        }
        builder.build_store(slot, loaded_handle)?;
        Ok(slot.into())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn lower_pod_struct_return(
        &self,
        builder: &Builder<'ctx>,
        wrapper: FunctionValue<'ctx>,
        export: &CFnAbiPlan,
        pod_structs: &[CPodStructDef],
        struct_index: usize,
        call_site: CallSiteValue<'ctx>,
        out_val: PointerValue<'ctx>,
        inout_string_writebacks: &[(
            PointerValue<'ctx>,
            IntValue<'ctx>,
            PointerValue<'ctx>,
            PointerValue<'ctx>,
            crate::ssa::model::SsaTypeId,
            &str,
        )],
    ) -> Result<(), LlvmAdapterError> {
        let ret_val = match call_site.try_as_basic_value() {
            ValueKind::Basic(value) => value,
            ValueKind::Instruction(_) => {
                return Err(LlvmAdapterError::Build(format!(
                    "C export `{}` expected POD struct return value from internal function",
                    export.export_name
                )));
            }
        };
        if pod_structs[struct_index].has_bool_field(pod_structs) {
            let c_ty = self.pod_struct_c_llvm_type(pod_structs, struct_index);
            let c_val = self.pod_struct_to_c_value(
                builder,
                (pod_structs, struct_index),
                c_ty,
                ret_val,
                "out_pod",
            )?;
            builder.build_store(out_val, c_val)?;
        } else {
            builder.build_store(out_val, ret_val)?;
        }
        if inout_string_writebacks.is_empty() {
            builder.build_return(None)?;
        } else {
            let status =
                self.lower_inout_string_writebacks(builder, wrapper, inout_string_writebacks)?;
            builder.build_return(Some(&status))?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn lower_opaque_handle_return(
        &self,
        builder: &Builder<'ctx>,
        wrapper: FunctionValue<'ctx>,
        export: &CFnAbiPlan,
        call_site: CallSiteValue<'ctx>,
        out_pod_ptr: Option<PointerValue<'ctx>>,
        inout_string_writebacks: &[(
            PointerValue<'ctx>,
            IntValue<'ctx>,
            PointerValue<'ctx>,
            PointerValue<'ctx>,
            crate::ssa::model::SsaTypeId,
            &str,
        )],
        nullable: bool,
    ) -> Result<(), LlvmAdapterError> {
        let ret_val = match call_site.try_as_basic_value() {
            ValueKind::Basic(value) => value,
            ValueKind::Instruction(_) => {
                return Err(LlvmAdapterError::Build(format!(
                    "C export `{}` expected opaque handle return value from internal function",
                    export.export_name
                )));
            }
        };
        if inout_string_writebacks.is_empty() {
            builder.build_return(Some(&ret_val))?;
        } else {
            let out_val = out_pod_ptr.expect("out_val");
            let status =
                self.lower_inout_string_writebacks(builder, wrapper, inout_string_writebacks)?;
            if nullable {
                let is_null =
                    builder.build_is_null(ret_val.into_pointer_value(), "ret_handle_null")?;
                let some_bb = self.context.append_basic_block(wrapper, "ret_handle_some");
                let none_bb = self.context.append_basic_block(wrapper, "ret_handle_none");
                builder.build_conditional_branch(is_null, none_bb, some_bb)?;

                builder.position_at_end(some_bb);
                builder.build_store(out_val, ret_val)?;
                builder.build_return(Some(&status))?;

                builder.position_at_end(none_bb);
                let null_bit = self.context.i32_type().const_int(2, false);
                let combined = builder.build_or(status, null_bit, "ret_handle_status")?;
                builder.build_return(Some(&combined))?;
            } else {
                builder.build_store(out_val, ret_val)?;
                builder.build_return(Some(&status))?;
            }
        }
        Ok(())
    }
}
