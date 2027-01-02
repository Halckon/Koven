//! Lowering helpers for `inout T?` and `inout S?` C ABI export parameters.

use inkwell::{
    IntPredicate,
    builder::Builder,
    types::BasicTypeEnum,
    values::{BasicMetadataValueEnum, FunctionValue, PointerValue},
};

use crate::{
    c_abi::{CParamPlan, CPodStructDef, CScalarType},
    llvm::runtime::AbortMessage,
};

use super::super::super::LlvmAdapterError;
use super::super::ModuleLowerer;
use super::sig_helpers::c_scalar_basic_type;

impl<'ctx, 'llvm, 'ssa, 'sources> ModuleLowerer<'ctx, 'llvm, 'ssa, 'sources> {
    pub(super) fn lower_nullable_scalar_inout_param(
        &self,
        builder: &Builder<'ctx>,
        wrapper: FunctionValue<'ctx>,
        param: &CParamPlan,
        val_ptr: PointerValue<'ctx>,
        present_ptr: PointerValue<'ctx>,
        slot: PointerValue<'ctx>,
    ) -> Result<BasicMetadataValueEnum<'ctx>, LlvmAdapterError> {
        let val_null = builder.build_is_null(val_ptr, &format!("{}_val_is_null", param.name))?;
        self.runtime.abort_if(
            builder,
            wrapper,
            val_null,
            &param.name,
            AbortMessage::Text("null value pointer passed to C ABI inout nullable parameter"),
        )?;
        let present_null =
            builder.build_is_null(present_ptr, &format!("{}_present_is_null", param.name))?;
        self.runtime.abort_if(
            builder,
            wrapper,
            present_null,
            &param.name,
            AbortMessage::Text("null present pointer passed to C ABI inout nullable parameter"),
        )?;
        let scalar = param.ty.ok_or_else(|| {
            LlvmAdapterError::Build("missing scalar type for NullableScalarInOutPtr".into())
        })?;
        let ssa_ty = param.ssa_type.ok_or_else(|| {
            LlvmAdapterError::Build("missing SSA type for NullableScalarInOutPtr".into())
        })?;
        let nullable_ty = self.type_map.basic_type(ssa_ty)?.into_struct_type();

        let raw_present = builder
            .build_load(
                self.context.i8_type(),
                present_ptr,
                &format!("{}_raw_present", param.name),
            )?
            .into_int_value();
        let present = builder.build_int_compare(
            IntPredicate::NE,
            raw_present,
            self.context.i8_type().const_zero(),
            &format!("{}_present", param.name),
        )?;

        let some_bb = self
            .context
            .append_basic_block(wrapper, &format!("{}_inout_opt_some", param.name));
        let none_bb = self
            .context
            .append_basic_block(wrapper, &format!("{}_inout_opt_none", param.name));
        let cont_bb = self
            .context
            .append_basic_block(wrapper, &format!("{}_inout_opt_cont", param.name));
        builder.build_conditional_branch(present, some_bb, none_bb)?;

        builder.position_at_end(none_bb);
        builder.build_store(slot, nullable_ty.const_zero())?;
        builder.build_unconditional_branch(cont_bb)?;

        builder.position_at_end(some_bb);
        let inner_val = if scalar == CScalarType::Bool {
            let raw_byte = builder
                .build_load(
                    self.context.i8_type(),
                    val_ptr,
                    &format!("{}_raw_bool", param.name),
                )?
                .into_int_value();
            builder
                .build_int_compare(
                    IntPredicate::NE,
                    raw_byte,
                    self.context.i8_type().const_zero(),
                    &format!("{}_in_bool", param.name),
                )?
                .into()
        } else {
            let loaded = builder.build_load(
                c_scalar_basic_type(self.context, scalar),
                val_ptr,
                &format!("{}_in", param.name),
            )?;
            if scalar == CScalarType::Char {
                self.emit_char_scalar_check(
                    builder,
                    wrapper,
                    loaded.into_int_value(),
                    &param.name,
                )?;
            }
            loaded
        };
        let mut agg = nullable_ty.const_zero();
        agg = builder
            .build_insert_value(
                agg,
                self.context.bool_type().const_int(1, false),
                0,
                &format!("{}_some_tag", param.name),
            )?
            .into_struct_value();
        agg = builder
            .build_insert_value(agg, inner_val, 1, &format!("{}_some_val", param.name))?
            .into_struct_value();
        builder.build_store(slot, agg)?;
        builder.build_unconditional_branch(cont_bb)?;

        builder.position_at_end(cont_bb);
        Ok(slot.into())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn lower_nullable_pod_struct_inout_param(
        &self,
        builder: &Builder<'ctx>,
        wrapper: FunctionValue<'ctx>,
        param: &CParamPlan,
        val_ptr: PointerValue<'ctx>,
        present_ptr: PointerValue<'ctx>,
        slot: PointerValue<'ctx>,
        (pod_structs, struct_idx): (&[CPodStructDef], usize),
    ) -> Result<BasicMetadataValueEnum<'ctx>, LlvmAdapterError> {
        let val_null = builder.build_is_null(val_ptr, &format!("{}_val_is_null", param.name))?;
        self.runtime.abort_if(
            builder,
            wrapper,
            val_null,
            &param.name,
            AbortMessage::Text(
                "null value pointer passed to C ABI inout nullable struct parameter",
            ),
        )?;
        let present_null =
            builder.build_is_null(present_ptr, &format!("{}_present_is_null", param.name))?;
        self.runtime.abort_if(
            builder,
            wrapper,
            present_null,
            &param.name,
            AbortMessage::Text(
                "null present pointer passed to C ABI inout nullable struct parameter",
            ),
        )?;
        let ssa_ty = param.ssa_type.ok_or_else(|| {
            LlvmAdapterError::Build("missing SSA type for NullablePodStructInOutPtr".into())
        })?;
        let nullable_ty = self.type_map.basic_type(ssa_ty)?.into_struct_type();
        let inner_ty = nullable_ty
            .get_field_type_at_index(1)
            .ok_or_else(|| {
                LlvmAdapterError::Build("InlineNullable POD struct missing payload field".into())
            })?
            .into_struct_type();

        let raw_present = builder
            .build_load(
                self.context.i8_type(),
                present_ptr,
                &format!("{}_raw_present", param.name),
            )?
            .into_int_value();
        let present = builder.build_int_compare(
            IntPredicate::NE,
            raw_present,
            self.context.i8_type().const_zero(),
            &format!("{}_present", param.name),
        )?;

        let some_bb = self
            .context
            .append_basic_block(wrapper, &format!("{}_inout_opt_pod_some", param.name));
        let none_bb = self
            .context
            .append_basic_block(wrapper, &format!("{}_inout_opt_pod_none", param.name));
        let cont_bb = self
            .context
            .append_basic_block(wrapper, &format!("{}_inout_opt_pod_cont", param.name));
        builder.build_conditional_branch(present, some_bb, none_bb)?;

        builder.position_at_end(none_bb);
        builder.build_store(slot, nullable_ty.const_zero())?;
        builder.build_unconditional_branch(cont_bb)?;

        builder.position_at_end(some_bb);
        let inner_val = if pod_structs[struct_idx].has_bool_field(pod_structs) {
            let c_ty = self.pod_struct_c_llvm_type(pod_structs, struct_idx);
            let raw = builder.build_load(c_ty, val_ptr, &format!("{}_raw", param.name))?;
            self.pod_struct_from_c_value(
                builder,
                wrapper,
                (pod_structs, struct_idx),
                inner_ty,
                raw,
                &param.name,
            )?
        } else {
            let val = builder.build_load(inner_ty, val_ptr, &format!("{}_in", param.name))?;
            if pod_structs[struct_idx].has_char_field(pod_structs) {
                self.emit_pod_char_checks(
                    builder,
                    wrapper,
                    pod_structs,
                    struct_idx,
                    val,
                    &param.name,
                )?;
            }
            val
        };
        let mut agg = nullable_ty.const_zero();
        agg = builder
            .build_insert_value(
                agg,
                self.context.bool_type().const_int(1, false),
                0,
                &format!("{}_some_tag", param.name),
            )?
            .into_struct_value();
        agg = builder
            .build_insert_value(agg, inner_val, 1, &format!("{}_some_val", param.name))?
            .into_struct_value();
        builder.build_store(slot, agg)?;
        builder.build_unconditional_branch(cont_bb)?;

        builder.position_at_end(cont_bb);
        Ok(slot.into())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn emit_nullable_scalar_inout_writeback(
        &self,
        builder: &Builder<'ctx>,
        val_ptr: PointerValue<'ctx>,
        present_ptr: PointerValue<'ctx>,
        slot: PointerValue<'ctx>,
        nullable_ty: BasicTypeEnum<'ctx>,
        scalar: CScalarType,
        name: &str,
    ) -> Result<(), LlvmAdapterError> {
        let wrapper = builder
            .get_insert_block()
            .and_then(|bb| bb.get_parent())
            .ok_or_else(|| {
                LlvmAdapterError::Build("missing parent function for writeback".into())
            })?;
        let updated = builder
            .build_load(nullable_ty, slot, &format!("{name}_out_opt"))?
            .into_struct_value();
        let out_present = builder
            .build_extract_value(updated, 0, &format!("{name}_out_present"))?
            .into_int_value();
        let out_present_byte = builder.build_int_z_extend(
            out_present,
            self.context.i8_type(),
            &format!("{name}_out_present_byte"),
        )?;
        builder.build_store(present_ptr, out_present_byte)?;

        let write_bb = self
            .context
            .append_basic_block(wrapper, &format!("{name}_wb_some"));
        let done_bb = self
            .context
            .append_basic_block(wrapper, &format!("{name}_wb_done"));
        builder.build_conditional_branch(out_present, write_bb, done_bb)?;

        builder.position_at_end(write_bb);
        let out_val = builder.build_extract_value(updated, 1, &format!("{name}_out_val"))?;
        if scalar == CScalarType::Bool {
            let out_byte = builder.build_int_z_extend(
                out_val.into_int_value(),
                self.context.i8_type(),
                &format!("{name}_out_byte"),
            )?;
            builder.build_store(val_ptr, out_byte)?;
        } else {
            builder.build_store(val_ptr, out_val)?;
        }
        builder.build_unconditional_branch(done_bb)?;

        builder.position_at_end(done_bb);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn emit_nullable_pod_inout_writeback(
        &self,
        builder: &Builder<'ctx>,
        pod_structs: &[CPodStructDef],
        val_ptr: PointerValue<'ctx>,
        present_ptr: PointerValue<'ctx>,
        slot: PointerValue<'ctx>,
        nullable_ty: BasicTypeEnum<'ctx>,
        struct_idx: usize,
        name: &str,
    ) -> Result<(), LlvmAdapterError> {
        let wrapper = builder
            .get_insert_block()
            .and_then(|bb| bb.get_parent())
            .ok_or_else(|| {
                LlvmAdapterError::Build("missing parent function for writeback".into())
            })?;
        let updated = builder
            .build_load(nullable_ty, slot, &format!("{name}_out_opt"))?
            .into_struct_value();
        let out_present = builder
            .build_extract_value(updated, 0, &format!("{name}_out_present"))?
            .into_int_value();
        let out_present_byte = builder.build_int_z_extend(
            out_present,
            self.context.i8_type(),
            &format!("{name}_out_present_byte"),
        )?;
        builder.build_store(present_ptr, out_present_byte)?;

        let write_bb = self
            .context
            .append_basic_block(wrapper, &format!("{name}_wb_pod_some"));
        let done_bb = self
            .context
            .append_basic_block(wrapper, &format!("{name}_wb_pod_done"));
        builder.build_conditional_branch(out_present, write_bb, done_bb)?;

        builder.position_at_end(write_bb);
        let out_val = builder.build_extract_value(updated, 1, &format!("{name}_out_pod"))?;
        if pod_structs[struct_idx].has_bool_field(pod_structs) {
            let c_ty = self.pod_struct_c_llvm_type(pod_structs, struct_idx);
            let c_val = self.pod_struct_to_c_value(
                builder,
                (pod_structs, struct_idx),
                c_ty,
                out_val,
                name,
            )?;
            builder.build_store(val_ptr, c_val)?;
        } else {
            builder.build_store(val_ptr, out_val)?;
        }
        builder.build_unconditional_branch(done_bb)?;

        builder.position_at_end(done_bb);
        Ok(())
    }
}
