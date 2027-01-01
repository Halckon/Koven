//! Parameter-preparation and return-value lowering helpers for C ABI export wrappers.

use inkwell::{
    IntPredicate,
    builder::Builder,
    values::{
        BasicMetadataValueEnum, CallSiteValue, FunctionValue, IntValue, PointerValue, ValueKind,
    },
};
use lang_frontend::type_checking::MAX_STRING_BYTE_LENGTH;

use crate::{
    c_abi::{CFnAbiPlan, CParamPlan, CPodStructDef, CScalarType},
    llvm::runtime::AbortMessage,
};

use super::super::super::LlvmAdapterError;
use super::super::ModuleLowerer;
use super::c_scalar_basic_type;

type NullableReturnMeta<'a, 'ctx> = (
    bool,
    Option<(&'a [CPodStructDef], usize)>,
    Option<IntValue<'ctx>>,
);

impl<'ctx, 'llvm, 'ssa, 'sources> ModuleLowerer<'ctx, 'llvm, 'ssa, 'sources> {
    pub(super) fn lower_nullable_scalar_param(
        &self,
        builder: &Builder<'ctx>,
        wrapper: FunctionValue<'ctx>,
        param: &CParamPlan,
        raw_ptr: PointerValue<'ctx>,
        slot: Option<PointerValue<'ctx>>,
    ) -> Result<BasicMetadataValueEnum<'ctx>, LlvmAdapterError> {
        let scalar = param.ty.ok_or_else(|| {
            LlvmAdapterError::Build("missing scalar type for nullable param".into())
        })?;
        let ssa_ty = param
            .ssa_type
            .ok_or_else(|| LlvmAdapterError::Build("missing SSA InlineNullable type".into()))?;
        let nullable_ty = self.type_map.basic_type(ssa_ty)?.into_struct_type();
        let is_null = builder.build_is_null(raw_ptr, &format!("{}_is_null", param.name))?;
        let null_bb = self
            .context
            .append_basic_block(wrapper, &format!("{}_null", param.name));
        let some_bb = self
            .context
            .append_basic_block(wrapper, &format!("{}_some", param.name));
        let merge_bb = self
            .context
            .append_basic_block(wrapper, &format!("{}_merge", param.name));
        builder.build_conditional_branch(is_null, null_bb, some_bb)?;

        builder.position_at_end(null_bb);
        let null_val = nullable_ty.const_zero();
        builder.build_unconditional_branch(merge_bb)?;

        builder.position_at_end(some_bb);
        let loaded = if scalar == CScalarType::Bool {
            let raw_byte = builder
                .build_load(
                    self.context.i8_type(),
                    raw_ptr,
                    &format!("{}_raw_bool", param.name),
                )?
                .into_int_value();
            builder
                .build_int_compare(
                    IntPredicate::NE,
                    raw_byte,
                    self.context.i8_type().const_zero(),
                    &format!("{}_bool", param.name),
                )?
                .into()
        } else {
            let val = builder.build_load(
                c_scalar_basic_type(self.context, scalar),
                raw_ptr,
                &format!("{}_val", param.name),
            )?;
            if scalar == CScalarType::Char {
                self.emit_char_scalar_check(builder, wrapper, val.into_int_value(), &param.name)?;
            }
            val
        };
        let with_tag = builder.build_insert_value(
            nullable_ty.get_undef(),
            self.context.bool_type().const_all_ones(),
            0,
            &format!("{}_with_tag", param.name),
        )?;
        let some_val = builder
            .build_insert_value(with_tag, loaded, 1, &format!("{}_some_val", param.name))?
            .into_struct_value();
        let some_exit_bb = builder.get_insert_block().ok_or_else(|| {
            LlvmAdapterError::Build("missing insert block for nullable some".into())
        })?;
        builder.build_unconditional_branch(merge_bb)?;

        builder.position_at_end(merge_bb);
        let nullable_phi = builder.build_phi(nullable_ty, &format!("{}_nullable", param.name))?;
        nullable_phi.add_incoming(&[(&null_val, null_bb), (&some_val, some_exit_bb)]);
        let nullable_val = nullable_phi.as_basic_value();
        if let Some(slot) = slot {
            builder.build_store(slot, nullable_val)?;
            Ok(slot.into())
        } else {
            Ok(nullable_val.into())
        }
    }

    pub(super) fn lower_nullable_pod_struct_param(
        &self,
        builder: &Builder<'ctx>,
        wrapper: FunctionValue<'ctx>,
        param: &CParamPlan,
        raw_ptr: PointerValue<'ctx>,
        slot: Option<PointerValue<'ctx>>,
        (pod_structs, struct_idx): (&[CPodStructDef], usize),
    ) -> Result<BasicMetadataValueEnum<'ctx>, LlvmAdapterError> {
        let ssa_ty = param
            .ssa_type
            .ok_or_else(|| LlvmAdapterError::Build("missing SSA InlineNullable type".into()))?;
        let nullable_ty = self.type_map.basic_type(ssa_ty)?.into_struct_type();
        let payload_ty = nullable_ty.get_field_type_at_index(1).ok_or_else(|| {
            LlvmAdapterError::Build("missing InlineNullable payload field".into())
        })?;
        let is_null = builder.build_is_null(raw_ptr, &format!("{}_is_null", param.name))?;
        let null_bb = self
            .context
            .append_basic_block(wrapper, &format!("{}_null", param.name));
        let some_bb = self
            .context
            .append_basic_block(wrapper, &format!("{}_some", param.name));
        let merge_bb = self
            .context
            .append_basic_block(wrapper, &format!("{}_merge", param.name));
        builder.build_conditional_branch(is_null, null_bb, some_bb)?;

        builder.position_at_end(null_bb);
        let null_val = nullable_ty.const_zero();
        builder.build_unconditional_branch(merge_bb)?;

        builder.position_at_end(some_bb);
        let loaded = if pod_structs[struct_idx].has_bool_field(pod_structs) {
            let c_ty = self.pod_struct_c_llvm_type(pod_structs, struct_idx);
            let raw = builder.build_load(c_ty, raw_ptr, &format!("{}_raw", param.name))?;
            self.pod_struct_from_c_value(
                builder,
                wrapper,
                (pod_structs, struct_idx),
                payload_ty.into_struct_type(),
                raw,
                &param.name,
            )?
        } else {
            let val = builder.build_load(payload_ty, raw_ptr, &format!("{}_val", param.name))?;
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
        let with_tag = builder.build_insert_value(
            nullable_ty.get_undef(),
            self.context.bool_type().const_all_ones(),
            0,
            &format!("{}_with_tag", param.name),
        )?;
        let some_val = builder
            .build_insert_value(with_tag, loaded, 1, &format!("{}_some_val", param.name))?
            .into_struct_value();
        let some_exit_bb = builder.get_insert_block().ok_or_else(|| {
            LlvmAdapterError::Build("missing insert block for nullable pod some".into())
        })?;
        builder.build_unconditional_branch(merge_bb)?;

        builder.position_at_end(merge_bb);
        let nullable_phi = builder.build_phi(nullable_ty, &format!("{}_nullable", param.name))?;
        nullable_phi.add_incoming(&[(&null_val, null_bb), (&some_val, some_exit_bb)]);
        let nullable_val = nullable_phi.as_basic_value();
        if let Some(slot) = slot {
            builder.build_store(slot, nullable_val)?;
            Ok(slot.into())
        } else {
            Ok(nullable_val.into())
        }
    }

    pub(super) fn lower_string_view_param(
        &self,
        builder: &Builder<'ctx>,
        wrapper: FunctionValue<'ctx>,
        param: &CParamPlan,
        raw_ptr: PointerValue<'ctx>,
        len: IntValue<'ctx>,
        slot: PointerValue<'ctx>,
    ) -> Result<BasicMetadataValueEnum<'ctx>, LlvmAdapterError> {
        let size_type = self.runtime.size_type();
        let zero_size = size_type.const_zero();
        let is_empty = builder.build_int_compare(
            IntPredicate::EQ,
            len,
            zero_size,
            &format!("{}_is_empty", param.name),
        )?;
        let is_non_empty = builder.build_not(is_empty, &format!("{}_is_non_empty", param.name))?;
        let is_null = builder.build_is_null(raw_ptr, &format!("{}_is_null", param.name))?;
        let null_non_empty = builder.build_and(
            is_non_empty,
            is_null,
            &format!("{}_null_non_empty", param.name),
        )?;
        self.runtime.abort_if(
            builder,
            wrapper,
            null_non_empty,
            &format!("{}_null", param.name),
            AbortMessage::Text(
                "null pointer passed with non-zero length to C ABI String parameter",
            ),
        )?;

        let max_len = size_type.const_int(MAX_STRING_BYTE_LENGTH, false);
        let too_long = builder.build_int_compare(
            IntPredicate::UGT,
            len,
            max_len,
            &format!("{}_too_long", param.name),
        )?;
        self.runtime.abort_if(
            builder,
            wrapper,
            too_long,
            &format!("{}_len", param.name),
            AbortMessage::Text(
                "byte length exceeds maximum Koven String length in C ABI parameter",
            ),
        )?;

        let empty_sentinel = self.runtime.empty_string_bytes()?;
        let safe_ptr = builder
            .build_select(
                is_empty,
                empty_sentinel,
                raw_ptr,
                &format!("{}_safe_ptr", param.name),
            )?
            .into_pointer_value();

        let utf8_scanner =
            crate::llvm::utf8::define_error_offset(self.context, self.llvm, size_type)?;
        let err_offset = match builder
            .build_call(
                utf8_scanner,
                &[safe_ptr.into(), len.into()],
                &format!("{}_utf8_offset", param.name),
            )?
            .try_as_basic_value()
        {
            ValueKind::Basic(value) => value.into_int_value(),
            ValueKind::Instruction(_) => {
                return Err(LlvmAdapterError::Build(
                    "UTF-8 scanner returned void".to_owned(),
                ));
            }
        };
        let invalid_utf8 = builder.build_int_compare(
            IntPredicate::NE,
            err_offset,
            size_type.const_all_ones(),
            &format!("{}_invalid_utf8", param.name),
        )?;
        self.runtime.abort_if(
            builder,
            wrapper,
            invalid_utf8,
            &format!("{}_utf8", param.name),
            AbortMessage::Text("invalid UTF-8 passed to C ABI String parameter"),
        )?;

        let ssa_ty = param
            .ssa_type
            .ok_or_else(|| LlvmAdapterError::Build("missing SSA StringOwner type".into()))?;
        let string_struct_ty = self.type_map.basic_type(ssa_ty)?.into_struct_type();
        let string_val = crate::llvm::string::build_owner(
            builder,
            string_struct_ty,
            safe_ptr,
            len,
            zero_size,
            &format!("{}_view", param.name),
        )?;
        builder.build_store(slot, string_val)?;
        Ok(slot.into())
    }

    pub(super) fn lower_slice_view_param(
        &self,
        builder: &Builder<'ctx>,
        wrapper: FunctionValue<'ctx>,
        param: &CParamPlan,
        (raw_ptr, len): (PointerValue<'ctx>, IntValue<'ctx>),
        slot: PointerValue<'ctx>,
        (elem_size, elem_align, pod_check): (u64, u64, Option<(&[CPodStructDef], usize)>),
    ) -> Result<BasicMetadataValueEnum<'ctx>, LlvmAdapterError> {
        let ssa_ty = param.ssa_type.ok_or_else(|| {
            LlvmAdapterError::Build("missing SSA SequentialContainer type".into())
        })?;
        let size_type = self.runtime.size_type();
        let zero_size = size_type.const_zero();

        let is_empty = builder.build_int_compare(
            IntPredicate::EQ,
            len,
            zero_size,
            &format!("{}_is_empty", param.name),
        )?;
        let is_non_empty = builder.build_not(is_empty, &format!("{}_is_non_empty", param.name))?;
        let is_null = builder.build_is_null(raw_ptr, &format!("{}_is_null", param.name))?;
        let null_non_empty = builder.build_and(
            is_non_empty,
            is_null,
            &format!("{}_null_non_empty", param.name),
        )?;
        self.runtime.abort_if(
            builder,
            wrapper,
            null_non_empty,
            &format!("{}_null", param.name),
            AbortMessage::Text(
                "null pointer passed with non-zero length to C ABI sequence parameter",
            ),
        )?;

        let max_elems = self.runtime.max_buffer_bytes() / elem_size.max(1);
        let too_long = builder.build_int_compare(
            IntPredicate::UGT,
            len,
            size_type.const_int(max_elems, false),
            &format!("{}_too_long", param.name),
        )?;
        self.runtime.abort_if(
            builder,
            wrapper,
            too_long,
            &format!("{}_len", param.name),
            AbortMessage::Text(
                "element count exceeds maximum Koven sequence length in C ABI parameter",
            ),
        )?;

        if elem_align > 1 {
            let ptr_int =
                builder.build_ptr_to_int(raw_ptr, size_type, &format!("{}_ptr_int", param.name))?;
            let align_rem = builder.build_and(
                ptr_int,
                size_type.const_int(elem_align - 1, false),
                &format!("{}_align_rem", param.name),
            )?;
            let bad_align = builder.build_int_compare(
                IntPredicate::NE,
                align_rem,
                zero_size,
                &format!("{}_bad_align", param.name),
            )?;
            let misaligned = builder.build_and(
                is_non_empty,
                bad_align,
                &format!("{}_misaligned", param.name),
            )?;
            self.runtime.abort_if(
                builder,
                wrapper,
                misaligned,
                &format!("{}_align", param.name),
                AbortMessage::Text("misaligned pointer passed to C ABI sequence parameter"),
            )?;
        }

        let empty_sentinel = self.runtime.empty_string_bytes()?;
        let safe_ptr = builder
            .build_select(
                is_empty,
                empty_sentinel,
                raw_ptr,
                &format!("{}_safe_ptr", param.name),
            )?
            .into_pointer_value();

        let pod_needs_check = pod_check.filter(|(pod_structs, struct_idx)| {
            let s = &pod_structs[*struct_idx];
            s.has_char_field(pod_structs) || s.has_bool_field(pod_structs)
        });
        let scalar_needs_loop = matches!(param.ty, Some(CScalarType::Char | CScalarType::Bool));
        if scalar_needs_loop || pod_needs_check.is_some() {
            let pre_bb = builder.get_insert_block().ok_or_else(|| {
                LlvmAdapterError::Build("missing insert block before slice check loop".into())
            })?;
            let loop_cond_bb = self
                .context
                .append_basic_block(wrapper, &format!("{}_chk_cond", param.name));
            let loop_body_bb = self
                .context
                .append_basic_block(wrapper, &format!("{}_chk_body", param.name));
            let loop_done_bb = self
                .context
                .append_basic_block(wrapper, &format!("{}_chk_done", param.name));
            builder.build_unconditional_branch(loop_cond_bb)?;

            builder.position_at_end(loop_cond_bb);
            let idx_phi = builder.build_phi(size_type, &format!("{}_chk_idx", param.name))?;
            idx_phi.add_incoming(&[(&zero_size, pre_bb)]);
            let cur_idx = idx_phi.as_basic_value().into_int_value();
            let has_more = builder.build_int_compare(
                IntPredicate::ULT,
                cur_idx,
                len,
                &format!("{}_chk_more", param.name),
            )?;
            builder.build_conditional_branch(has_more, loop_body_bb, loop_done_bb)?;

            builder.position_at_end(loop_body_bb);
            if let Some((pod_structs, struct_idx)) = pod_needs_check {
                if pod_structs[struct_idx].has_bool_field(pod_structs) {
                    let elem_ty = self.pod_struct_c_llvm_type(pod_structs, struct_idx);
                    let elem_ptr = unsafe {
                        builder.build_in_bounds_gep(
                            elem_ty,
                            safe_ptr,
                            &[cur_idx],
                            &format!("{}_elem_ptr", param.name),
                        )?
                    };
                    let elem_val = builder.build_load(
                        elem_ty,
                        elem_ptr,
                        &format!("{}_elem_val", param.name),
                    )?;
                    self.emit_pod_slice_checks(
                        builder,
                        wrapper,
                        pod_structs,
                        struct_idx,
                        elem_val,
                        &param.name,
                    )?;
                } else {
                    let elem_ty = self.pod_struct_llvm_type(pod_structs, struct_idx);
                    let elem_ptr = unsafe {
                        builder.build_in_bounds_gep(
                            elem_ty,
                            safe_ptr,
                            &[cur_idx],
                            &format!("{}_elem_ptr", param.name),
                        )?
                    };
                    let elem_val = builder.build_load(
                        elem_ty,
                        elem_ptr,
                        &format!("{}_elem_val", param.name),
                    )?;
                    self.emit_pod_char_checks(
                        builder,
                        wrapper,
                        pod_structs,
                        struct_idx,
                        elem_val,
                        &param.name,
                    )?;
                }
            } else if param.ty == Some(CScalarType::Bool) {
                let elem_ptr = unsafe {
                    builder.build_in_bounds_gep(
                        self.context.i8_type(),
                        safe_ptr,
                        &[cur_idx],
                        &format!("{}_bool_ptr", param.name),
                    )?
                };
                let raw_byte = builder
                    .build_load(
                        self.context.i8_type(),
                        elem_ptr,
                        &format!("{}_bool_val", param.name),
                    )?
                    .into_int_value();
                self.emit_bool_byte_check(builder, wrapper, raw_byte, &param.name)?;
            } else {
                let elem_ptr = unsafe {
                    builder.build_in_bounds_gep(
                        self.context.i32_type(),
                        safe_ptr,
                        &[cur_idx],
                        &format!("{}_char_ptr", param.name),
                    )?
                };
                let codepoint = builder
                    .build_load(
                        self.context.i32_type(),
                        elem_ptr,
                        &format!("{}_char_val", param.name),
                    )?
                    .into_int_value();
                self.emit_char_scalar_check(builder, wrapper, codepoint, &param.name)?;
            }
            let next_idx = builder.build_int_add(
                cur_idx,
                size_type.const_int(1, false),
                &format!("{}_chk_next", param.name),
            )?;
            let body_exit_bb = builder.get_insert_block().ok_or_else(|| {
                LlvmAdapterError::Build("missing insert block in slice check loop".into())
            })?;
            idx_phi.add_incoming(&[(&next_idx, body_exit_bb)]);
            builder.build_unconditional_branch(loop_cond_bb)?;

            builder.position_at_end(loop_done_bb);
        }

        let container_ty = self.type_map.basic_type(ssa_ty)?.into_struct_type();
        let with_ptr = builder.build_insert_value(
            container_ty.get_undef(),
            safe_ptr,
            0,
            &format!("{}_with_ptr", param.name),
        )?;
        let container_val = builder
            .build_insert_value(with_ptr, len, 1, &format!("{}_view", param.name))?
            .into_struct_value();
        builder.build_store(slot, container_val)?;
        Ok(slot.into())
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

    pub(super) fn lower_inout_string_param(
        &self,
        builder: &Builder<'ctx>,
        wrapper: FunctionValue<'ctx>,
        param: &CParamPlan,
        (raw_ptr, cap, len_ptr): (PointerValue<'ctx>, IntValue<'ctx>, PointerValue<'ctx>),
        slot: PointerValue<'ctx>,
    ) -> Result<BasicMetadataValueEnum<'ctx>, LlvmAdapterError> {
        let size_type = self.runtime.size_type();
        let zero_size = size_type.const_zero();

        let len_is_null = builder.build_is_null(len_ptr, &format!("{}_len_is_null", param.name))?;
        self.runtime.abort_if(
            builder,
            wrapper,
            len_is_null,
            &format!("{}_len_null", param.name),
            AbortMessage::Text("null len pointer passed to C ABI inout String parameter"),
        )?;

        let len = builder
            .build_load(size_type, len_ptr, &format!("{}_init_len", param.name))?
            .into_int_value();
        let len_gt_cap = builder.build_int_compare(
            IntPredicate::UGT,
            len,
            cap,
            &format!("{}_len_gt_cap", param.name),
        )?;
        self.runtime.abort_if(
            builder,
            wrapper,
            len_gt_cap,
            &format!("{}_len_cap", param.name),
            AbortMessage::Text("inout String length exceeds buffer capacity in C ABI parameter"),
        )?;

        let is_empty = builder.build_int_compare(
            IntPredicate::EQ,
            len,
            zero_size,
            &format!("{}_is_empty", param.name),
        )?;
        let is_non_empty = builder.build_not(is_empty, &format!("{}_is_non_empty", param.name))?;
        let is_null = builder.build_is_null(raw_ptr, &format!("{}_is_null", param.name))?;
        let null_non_empty = builder.build_and(
            is_non_empty,
            is_null,
            &format!("{}_null_non_empty", param.name),
        )?;
        self.runtime.abort_if(
            builder,
            wrapper,
            null_non_empty,
            &format!("{}_null", param.name),
            AbortMessage::Text(
                "null pointer passed with non-zero length to C ABI inout String parameter",
            ),
        )?;

        let max_len = size_type.const_int(MAX_STRING_BYTE_LENGTH, false);
        let too_long = builder.build_int_compare(
            IntPredicate::UGT,
            len,
            max_len,
            &format!("{}_too_long", param.name),
        )?;
        self.runtime.abort_if(
            builder,
            wrapper,
            too_long,
            &format!("{}_len", param.name),
            AbortMessage::Text(
                "byte length exceeds maximum Koven String length in C ABI inout String parameter",
            ),
        )?;

        let empty_sentinel = self.runtime.empty_string_bytes()?;
        let safe_ptr = builder
            .build_select(
                is_empty,
                empty_sentinel,
                raw_ptr,
                &format!("{}_safe_ptr", param.name),
            )?
            .into_pointer_value();

        let utf8_scanner =
            crate::llvm::utf8::define_error_offset(self.context, self.llvm, size_type)?;
        let err_offset = match builder
            .build_call(
                utf8_scanner,
                &[safe_ptr.into(), len.into()],
                &format!("{}_utf8_offset", param.name),
            )?
            .try_as_basic_value()
        {
            ValueKind::Basic(value) => value.into_int_value(),
            ValueKind::Instruction(_) => {
                return Err(LlvmAdapterError::Build(
                    "UTF-8 scanner returned void".to_owned(),
                ));
            }
        };
        let invalid_utf8 = builder.build_int_compare(
            IntPredicate::NE,
            err_offset,
            size_type.const_all_ones(),
            &format!("{}_invalid_utf8", param.name),
        )?;
        self.runtime.abort_if(
            builder,
            wrapper,
            invalid_utf8,
            &format!("{}_utf8", param.name),
            AbortMessage::Text("invalid UTF-8 passed to C ABI inout String parameter"),
        )?;

        let ssa_ty = param
            .ssa_type
            .ok_or_else(|| LlvmAdapterError::Build("missing SSA StringOwner type".into()))?;
        let string_struct_ty = self.type_map.basic_type(ssa_ty)?.into_struct_type();
        let owner = crate::llvm::string::clone_owner(
            self.context,
            builder,
            wrapper,
            &self.runtime,
            string_struct_ty,
            crate::llvm::string::StringView::from_valid_utf8(safe_ptr, len),
            &param.name,
        )?;
        builder.build_store(slot, owner)?;
        Ok(slot.into())
    }

    pub(super) fn lower_inout_string_writebacks(
        &self,
        builder: &Builder<'ctx>,
        wrapper: FunctionValue<'ctx>,
        writebacks: &[(
            PointerValue<'ctx>,
            IntValue<'ctx>,
            PointerValue<'ctx>,
            PointerValue<'ctx>,
            crate::ssa::model::SsaTypeId,
            &str,
        )],
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        let size_type = self.runtime.size_type();
        let mut any_too_small = self.context.bool_type().const_zero();
        for &(raw_ptr, cap, len_ptr, slot, ssa_ty, name) in writebacks {
            let slot_ty = self.type_map.basic_type(ssa_ty)?;
            let updated = builder
                .build_load(slot_ty, slot, &format!("{name}_out"))?
                .into_struct_value();
            let src_bytes = builder
                .build_extract_value(updated, 0, &format!("{name}_out_bytes"))?
                .into_pointer_value();
            let new_len = builder
                .build_extract_value(updated, 1, &format!("{name}_out_len"))?
                .into_int_value();
            builder.build_store(len_ptr, new_len)?;

            let fits = builder.build_int_compare(
                IntPredicate::ULE,
                new_len,
                cap,
                &format!("{name}_fits"),
            )?;
            let too_small = builder.build_not(fits, &format!("{name}_too_small"))?;
            any_too_small =
                builder.build_or(any_too_small, too_small, &format!("{name}_any_too_small"))?;

            let copy_bb = self
                .context
                .append_basic_block(wrapper, &format!("{name}_out_copy"));
            let next_bb = self
                .context
                .append_basic_block(wrapper, &format!("{name}_out_next"));
            let has_bytes = builder.build_int_compare(
                IntPredicate::NE,
                new_len,
                size_type.const_zero(),
                &format!("{name}_out_has_bytes"),
            )?;
            let do_copy = builder.build_and(fits, has_bytes, &format!("{name}_out_do_copy"))?;
            builder.build_conditional_branch(do_copy, copy_bb, next_bb)?;

            builder.position_at_end(copy_bb);
            builder.build_memcpy(raw_ptr, 1, src_bytes, 1, new_len)?;
            builder.build_unconditional_branch(next_bb)?;

            builder.position_at_end(next_bb);
            self.runtime.emit_drop(builder, ssa_ty, updated.into())?;
        }
        Ok(builder
            .build_select(
                any_too_small,
                self.context.i32_type().const_int(1, false),
                self.context.i32_type().const_zero(),
                "inout_str_status",
            )?
            .into_int_value())
    }
}
