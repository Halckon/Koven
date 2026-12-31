//! POD struct LLVM layout conversion and Char/Boolean validation helpers for C ABI wrappers.

use inkwell::{
    IntPredicate,
    builder::Builder,
    values::{FunctionValue, IntValue},
};

use crate::{
    c_abi::{CPodFieldType, CPodStructDef, CScalarType},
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

    pub(super) fn emit_bool_byte_check(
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

    pub(super) fn emit_pod_slice_checks(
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

    pub(super) fn pod_struct_llvm_type(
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
}
