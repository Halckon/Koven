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
    c_abi::{CFnAbiPlan, CParamPlan, CPodFieldType, CPodStructDef, CScalarType},
    llvm::runtime::AbortMessage,
};

use super::super::super::LlvmAdapterError;
use super::super::ModuleLowerer;
use super::c_scalar_basic_type;

impl<'ctx, 'llvm, 'ssa, 'sources> ModuleLowerer<'ctx, 'llvm, 'ssa, 'sources> {
    pub(super) fn emit_char_scalar_check(
        &self,
        builder: &Builder<'ctx>,
        wrapper: FunctionValue<'ctx>,
        codepoint: IntValue<'ctx>,
        name: &str,
    ) -> Result<(), LlvmAdapterError> {
        let i32_ty = self.context.i32_type();
        let above_max = builder.build_int_compare(
            IntPredicate::UGT,
            codepoint,
            i32_ty.const_int(0x10_FFFF, false),
            &format!("{name}_above_max"),
        )?;
        let masked = builder.build_and(
            codepoint,
            i32_ty.const_int(0xFFFF_F800, false),
            &format!("{name}_surrogate_mask"),
        )?;
        let is_surrogate = builder.build_int_compare(
            IntPredicate::EQ,
            masked,
            i32_ty.const_int(0xD800, false),
            &format!("{name}_is_surrogate"),
        )?;
        let invalid = builder.build_or(above_max, is_surrogate, &format!("{name}_invalid_char"))?;
        self.runtime.abort_if(
            builder,
            wrapper,
            invalid,
            &format!("{name}_char"),
            AbortMessage::Text("invalid Unicode scalar value passed to C ABI Char parameter"),
        )
    }

    pub(super) fn pod_struct_c_llvm_type(
        &self,
        pod_structs: &[CPodStructDef],
        struct_idx: usize,
    ) -> inkwell::types::StructType<'ctx> {
        let field_types: Vec<inkwell::types::BasicTypeEnum<'ctx>> = pod_structs[struct_idx]
            .fields
            .iter()
            .map(|field| match field.ty {
                CPodFieldType::Scalar(CScalarType::Bool) => self.context.i8_type().into(),
                CPodFieldType::Scalar(scalar) => c_scalar_basic_type(self.context, scalar),
                CPodFieldType::Struct(nested_idx) => {
                    self.pod_struct_c_llvm_type(pod_structs, nested_idx).into()
                }
            })
            .collect();
        self.context.struct_type(&field_types, false)
    }

    pub(super) fn pod_struct_from_c_value(
        &self,
        builder: &Builder<'ctx>,
        wrapper: FunctionValue<'ctx>,
        (pod_structs, struct_idx): (&[CPodStructDef], usize),
        internal_ty: inkwell::types::StructType<'ctx>,
        c_val: inkwell::values::BasicValueEnum<'ctx>,
        name: &str,
    ) -> Result<inkwell::values::BasicValueEnum<'ctx>, LlvmAdapterError> {
        let c_agg = c_val.into_struct_value();
        let mut out = internal_ty.get_undef();
        for (field_idx, field) in pod_structs[struct_idx].fields.iter().enumerate() {
            let raw = builder.build_extract_value(
                c_agg,
                field_idx as u32,
                &format!("{name}_f{field_idx}"),
            )?;
            let converted: inkwell::values::BasicValueEnum<'ctx> = match field.ty {
                CPodFieldType::Scalar(CScalarType::Bool) => builder
                    .build_int_compare(
                        IntPredicate::NE,
                        raw.into_int_value(),
                        self.context.i8_type().const_zero(),
                        &format!("{name}_{}_bool", field.name),
                    )?
                    .into(),
                CPodFieldType::Scalar(CScalarType::Char) => {
                    self.emit_char_scalar_check(
                        builder,
                        wrapper,
                        raw.into_int_value(),
                        &format!("{name}_{}", field.name),
                    )?;
                    raw
                }
                CPodFieldType::Scalar(_) => raw,
                CPodFieldType::Struct(nested_idx) => {
                    let nested_ty = internal_ty
                        .get_field_type_at_index(field_idx as u32)
                        .ok_or_else(|| {
                            LlvmAdapterError::Build("missing nested POD field type".into())
                        })?
                        .into_struct_type();
                    self.pod_struct_from_c_value(
                        builder,
                        wrapper,
                        (pod_structs, nested_idx),
                        nested_ty,
                        raw,
                        &format!("{name}_{}", field.name),
                    )?
                }
            };
            out = builder
                .build_insert_value(
                    out,
                    converted,
                    field_idx as u32,
                    &format!("{name}_ins{field_idx}"),
                )?
                .into_struct_value();
        }
        Ok(out.into())
    }

    pub(super) fn pod_struct_to_c_value(
        &self,
        builder: &Builder<'ctx>,
        (pod_structs, struct_idx): (&[CPodStructDef], usize),
        c_ty: inkwell::types::StructType<'ctx>,
        internal_val: inkwell::values::BasicValueEnum<'ctx>,
        name: &str,
    ) -> Result<inkwell::values::BasicValueEnum<'ctx>, LlvmAdapterError> {
        let agg = internal_val.into_struct_value();
        let mut out = c_ty.get_undef();
        for (field_idx, field) in pod_structs[struct_idx].fields.iter().enumerate() {
            let val = builder.build_extract_value(
                agg,
                field_idx as u32,
                &format!("{name}_f{field_idx}"),
            )?;
            let converted: inkwell::values::BasicValueEnum<'ctx> = match field.ty {
                CPodFieldType::Scalar(CScalarType::Bool) => builder
                    .build_int_z_extend(
                        val.into_int_value(),
                        self.context.i8_type(),
                        &format!("{name}_{}_byte", field.name),
                    )?
                    .into(),
                CPodFieldType::Scalar(_) => val,
                CPodFieldType::Struct(nested_idx) => {
                    let nested_c_ty = c_ty
                        .get_field_type_at_index(field_idx as u32)
                        .ok_or_else(|| {
                            LlvmAdapterError::Build("missing nested C POD field type".into())
                        })?
                        .into_struct_type();
                    self.pod_struct_to_c_value(
                        builder,
                        (pod_structs, nested_idx),
                        nested_c_ty,
                        val,
                        &format!("{name}_{}", field.name),
                    )?
                }
            };
            out = builder
                .build_insert_value(
                    out,
                    converted,
                    field_idx as u32,
                    &format!("{name}_ins{field_idx}"),
                )?
                .into_struct_value();
        }
        Ok(out.into())
    }

    pub(super) fn emit_pod_char_checks(
        &self,
        builder: &Builder<'ctx>,
        wrapper: FunctionValue<'ctx>,
        pod_structs: &[CPodStructDef],
        struct_idx: usize,
        struct_val: inkwell::values::BasicValueEnum<'ctx>,
        name: &str,
    ) -> Result<(), LlvmAdapterError> {
        let agg = struct_val.into_struct_value();
        for (field_idx, field) in pod_structs[struct_idx].fields.iter().enumerate() {
            match field.ty {
                CPodFieldType::Scalar(CScalarType::Char) => {
                    let ch = builder
                        .build_extract_value(
                            agg,
                            field_idx as u32,
                            &format!("{name}_f{field_idx}"),
                        )?
                        .into_int_value();
                    self.emit_char_scalar_check(
                        builder,
                        wrapper,
                        ch,
                        &format!("{name}_{}", field.name),
                    )?;
                }
                CPodFieldType::Scalar(_) => {}
                CPodFieldType::Struct(nested_idx) => {
                    if pod_structs[nested_idx].has_char_field(pod_structs) {
                        let nested = builder.build_extract_value(
                            agg,
                            field_idx as u32,
                            &format!("{name}_f{field_idx}"),
                        )?;
                        self.emit_pod_char_checks(
                            builder,
                            wrapper,
                            pod_structs,
                            nested_idx,
                            nested,
                            &format!("{name}_{}", field.name),
                        )?;
                    }
                }
            }
        }
        Ok(())
    }

    fn emit_bool_byte_check(
        &self,
        builder: &Builder<'ctx>,
        wrapper: FunctionValue<'ctx>,
        raw_byte: IntValue<'ctx>,
        name: &str,
    ) -> Result<(), LlvmAdapterError> {
        let invalid_bool = builder.build_int_compare(
            IntPredicate::UGT,
            raw_byte,
            self.context.i8_type().const_int(1, false),
            &format!("{name}_invalid_bool"),
        )?;
        self.runtime.abort_if(
            builder,
            wrapper,
            invalid_bool,
            &format!("{name}_bool"),
            AbortMessage::Text(
                "invalid Boolean byte (expected 0 or 1) passed to C ABI sequence parameter",
            ),
        )
    }

    fn emit_pod_slice_checks(
        &self,
        builder: &Builder<'ctx>,
        wrapper: FunctionValue<'ctx>,
        pod_structs: &[CPodStructDef],
        struct_idx: usize,
        struct_val: inkwell::values::BasicValueEnum<'ctx>,
        name: &str,
    ) -> Result<(), LlvmAdapterError> {
        let agg = struct_val.into_struct_value();
        for (field_idx, field) in pod_structs[struct_idx].fields.iter().enumerate() {
            match field.ty {
                CPodFieldType::Scalar(CScalarType::Bool) => {
                    let raw_byte = builder
                        .build_extract_value(
                            agg,
                            field_idx as u32,
                            &format!("{name}_f{field_idx}"),
                        )?
                        .into_int_value();
                    self.emit_bool_byte_check(
                        builder,
                        wrapper,
                        raw_byte,
                        &format!("{name}_{}", field.name),
                    )?;
                }
                CPodFieldType::Scalar(CScalarType::Char) => {
                    let ch = builder
                        .build_extract_value(
                            agg,
                            field_idx as u32,
                            &format!("{name}_f{field_idx}"),
                        )?
                        .into_int_value();
                    self.emit_char_scalar_check(
                        builder,
                        wrapper,
                        ch,
                        &format!("{name}_{}", field.name),
                    )?;
                }
                CPodFieldType::Scalar(_) => {}
                CPodFieldType::Struct(nested_idx) => {
                    let nested_def = &pod_structs[nested_idx];
                    if nested_def.has_char_field(pod_structs)
                        || nested_def.has_bool_field(pod_structs)
                    {
                        let nested = builder.build_extract_value(
                            agg,
                            field_idx as u32,
                            &format!("{name}_f{field_idx}"),
                        )?;
                        self.emit_pod_slice_checks(
                            builder,
                            wrapper,
                            pod_structs,
                            nested_idx,
                            nested,
                            &format!("{name}_{}", field.name),
                        )?;
                    }
                }
            }
        }
        Ok(())
    }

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

    fn pod_struct_llvm_type(
        &self,
        pod_structs: &[CPodStructDef],
        struct_idx: usize,
    ) -> inkwell::types::StructType<'ctx> {
        let field_types: Vec<inkwell::types::BasicTypeEnum<'ctx>> = pod_structs[struct_idx]
            .fields
            .iter()
            .map(|field| match field.ty {
                CPodFieldType::Scalar(scalar) => c_scalar_basic_type(self.context, scalar),
                CPodFieldType::Struct(nested_idx) => {
                    self.pod_struct_llvm_type(pod_structs, nested_idx).into()
                }
            })
            .collect();
        self.context.struct_type(&field_types, false)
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
        let status = status_phi.as_basic_value();
        builder.build_return(Some(&status))?;
        Ok(())
    }

    pub(super) fn lower_nullable_return(
        &self,
        builder: &Builder<'ctx>,
        wrapper: FunctionValue<'ctx>,
        export: &CFnAbiPlan,
        call_site: CallSiteValue<'ctx>,
        (bool_scalar_out, pod_bool_out): (bool, Option<(&[CPodStructDef], usize)>),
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
        builder.build_return(Some(&present))?;
        Ok(())
    }
}
