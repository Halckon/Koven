//! Library-mode LLVM lowering entrypoints (no synthetic `main`, C ABI wrappers).

use std::path::Path;

use inkwell::{
    AddressSpace, IntPredicate,
    attributes::{Attribute, AttributeLoc},
    builder::Builder,
    context::Context,
    module::Linkage,
    targets::FileType,
    types::{BasicMetadataTypeEnum, BasicType, BasicTypeEnum},
    values::{BasicMetadataValueEnum, FunctionValue, IntValue, PointerValue, ValueKind},
};
use lang_frontend::{source::SourceMap, type_checking::MAX_STRING_BYTE_LENGTH};

use crate::{
    c_abi::{CArgExtension, CLibraryExportPlan, CParamPassing, CResultPlan, CScalarType},
    llvm::runtime::AbortMessage,
    ssa::model::Program,
};

use super::{
    super::{LlvmAdapterError, native_target_machine},
    ModuleLowerer,
    module_lowering::lower_verified_module,
};

#[cfg(test)]
pub(crate) fn render_verified_library_program_with_debug(
    program: &Program,
    sources: &SourceMap,
    c_exports: &CLibraryExportPlan,
) -> Result<String, LlvmAdapterError> {
    let (triple, target_machine) = native_target_machine()?;
    let context = Context::create();
    let llvm_module = lower_verified_module(
        &context,
        program,
        None,
        Some(c_exports),
        Some(sources),
        &triple,
        &target_machine,
    )?;
    Ok(llvm_module.print_to_string().to_string())
}

pub(crate) fn emit_verified_library_object(
    program: &Program,
    sources: &SourceMap,
    c_exports: &CLibraryExportPlan,
    path: &Path,
) -> Result<(), LlvmAdapterError> {
    let (triple, target_machine) = native_target_machine()?;
    let context = Context::create();
    let llvm_module = lower_verified_module(
        &context,
        program,
        None,
        Some(c_exports),
        Some(sources),
        &triple,
        &target_machine,
    )?;
    let object = target_machine
        .write_to_memory_buffer(&llvm_module, FileType::Object)
        .map_err(|error| LlvmAdapterError::Object(error.to_string()))?;
    std::fs::write(path, object.as_slice())
        .map_err(|error| LlvmAdapterError::Object(format!("write library object: {error}")))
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

impl<'ctx, 'llvm, 'ssa, 'sources> ModuleLowerer<'ctx, 'llvm, 'ssa, 'sources> {
    pub(super) fn define_c_export_wrappers(
        &self,
        export_plan: &CLibraryExportPlan,
    ) -> Result<(), LlvmAdapterError> {
        let builder = self.context.create_builder();
        let ptr_type = self.context.ptr_type(AddressSpace::default());
        let size_type = self.runtime.size_type();
        for export in &export_plan.exports {
            let internal_id = export.internal_function.ok_or_else(|| {
                LlvmAdapterError::Build(format!(
                    "C export `{}` is not bound to an SSA function",
                    export.export_name
                ))
            })?;
            let internal = self
                .functions
                .get(&internal_id)
                .ok_or_else(|| {
                    LlvmAdapterError::Build(format!(
                        "missing internal function for C export `{}`",
                        export.export_name
                    ))
                })?
                .value;

            let mut param_types: Vec<BasicMetadataTypeEnum<'ctx>> = Vec::new();
            for param in &export.parameters {
                match param.passing {
                    CParamPassing::ByValue => {
                        let scalar = param.ty.ok_or_else(|| {
                            LlvmAdapterError::Build("missing scalar type for ByValue param".into())
                        })?;
                        param_types.push(c_scalar_basic_type(self.context, scalar).into());
                    }
                    CParamPassing::InOutPointer | CParamPassing::NullableScalarPtr => {
                        param_types.push(ptr_type.into());
                    }
                    CParamPassing::StringView => {
                        param_types.push(ptr_type.into());
                        param_types.push(size_type.into());
                    }
                }
            }

            match export.result {
                CResultPlan::StringBuffer => {
                    param_types.push(ptr_type.into());
                    param_types.push(size_type.into());
                    param_types.push(ptr_type.into());
                }
                CResultPlan::NullableScalarOut { .. } => {
                    param_types.push(ptr_type.into());
                }
                CResultPlan::Void | CResultPlan::Direct { .. } => {}
            }

            let fn_type = match export.result {
                CResultPlan::Void => self.context.void_type().fn_type(&param_types, false),
                CResultPlan::Direct { ty, .. } => {
                    c_scalar_basic_type(self.context, ty).fn_type(&param_types, false)
                }
                CResultPlan::StringBuffer => self.context.i32_type().fn_type(&param_types, false),
                CResultPlan::NullableScalarOut { .. } => {
                    self.context.bool_type().fn_type(&param_types, false)
                }
            };

            let wrapper =
                self.llvm
                    .add_function(&export.export_name, fn_type, Some(Linkage::External));

            // Intentionally do NOT attach `nonnull` on pointer parameters so LLVM
            // cannot fold away our runtime null-pointer boundary checks.
            let mut phys_idx = 0u32;
            for param in &export.parameters {
                match param.passing {
                    CParamPassing::ByValue
                    | CParamPassing::InOutPointer
                    | CParamPassing::NullableScalarPtr => {
                        if let Some(llvm_param) = wrapper.get_nth_param(phys_idx) {
                            llvm_param.set_name(&param.name);
                        }
                        apply_ext_attr(
                            self.context,
                            wrapper,
                            AttributeLoc::Param(phys_idx),
                            param.extension,
                        );
                        phys_idx += 1;
                    }
                    CParamPassing::StringView => {
                        if let Some(ptr_param) = wrapper.get_nth_param(phys_idx) {
                            ptr_param.set_name(&format!("{}_ptr", param.name));
                        }
                        if let Some(len_param) = wrapper.get_nth_param(phys_idx + 1) {
                            len_param.set_name(&format!("{}_len", param.name));
                        }
                        phys_idx += 2;
                    }
                }
            }
            let out_buf_base = if export.result == CResultPlan::StringBuffer {
                let base = phys_idx;
                if let Some(p) = wrapper.get_nth_param(base) {
                    p.set_name("out_ptr");
                }
                if let Some(p) = wrapper.get_nth_param(base + 1) {
                    p.set_name("out_cap");
                }
                if let Some(p) = wrapper.get_nth_param(base + 2) {
                    p.set_name("out_len");
                }
                Some(base)
            } else {
                None
            };
            let out_nullable_idx = if matches!(export.result, CResultPlan::NullableScalarOut { .. })
            {
                let idx = phys_idx;
                if let Some(p) = wrapper.get_nth_param(idx) {
                    p.set_name("out_val");
                }
                Some(idx)
            } else {
                None
            };
            match export.result {
                CResultPlan::Direct { extension, .. } => {
                    apply_ext_attr(self.context, wrapper, AttributeLoc::Return, extension);
                }
                CResultPlan::NullableScalarOut { .. } => {
                    apply_ext_attr(
                        self.context,
                        wrapper,
                        AttributeLoc::Return,
                        CArgExtension::for_scalar(export.target, CScalarType::Bool),
                    );
                }
                CResultPlan::Void | CResultPlan::StringBuffer => {}
            }

            let entry_bb = self.context.append_basic_block(wrapper, "entry");
            builder.position_at_end(entry_bb);

            // Emit all entry allocas before any runtime-check branches so every `alloca`
            // remains strictly in the entry block (`stack_slot::require_entry_slots`).
            let mut param_slots: Vec<Option<PointerValue<'ctx>>> =
                Vec::with_capacity(export.parameters.len());
            for param in &export.parameters {
                match param.passing {
                    CParamPassing::ByValue => {
                        if !param.internal_shared_slot {
                            param_slots.push(None);
                            continue;
                        }
                        let scalar = param.ty.ok_or_else(|| {
                            LlvmAdapterError::Build("missing scalar type for shared slot".into())
                        })?;
                        let slot = builder.build_alloca(
                            c_scalar_basic_type(self.context, scalar),
                            &format!("{}_slot", param.name),
                        )?;
                        param_slots.push(Some(slot));
                    }
                    CParamPassing::InOutPointer => {
                        let scalar = param.ty.ok_or_else(|| {
                            LlvmAdapterError::Build("missing scalar type for inout slot".into())
                        })?;
                        let slot = builder.build_alloca(
                            c_scalar_basic_type(self.context, scalar),
                            &format!("{}_slot", param.name),
                        )?;
                        param_slots.push(Some(slot));
                    }
                    CParamPassing::NullableScalarPtr => {
                        if !param.internal_shared_slot {
                            param_slots.push(None);
                            continue;
                        }
                        let ssa_ty = param.ssa_type.ok_or_else(|| {
                            LlvmAdapterError::Build("missing SSA InlineNullable type".into())
                        })?;
                        let slot_ty = self.type_map.basic_type(ssa_ty)?;
                        let slot =
                            builder.build_alloca(slot_ty, &format!("{}_slot", param.name))?;
                        param_slots.push(Some(slot));
                    }
                    CParamPassing::StringView => {
                        let ssa_ty = param.ssa_type.ok_or_else(|| {
                            LlvmAdapterError::Build("missing SSA StringOwner type".into())
                        })?;
                        let slot_ty = self.type_map.basic_type(ssa_ty)?;
                        let slot =
                            builder.build_alloca(slot_ty, &format!("{}_slot", param.name))?;
                        param_slots.push(Some(slot));
                    }
                }
            }

            let mut call_args: Vec<BasicMetadataValueEnum<'ctx>> =
                Vec::with_capacity(export.parameters.len());
            let mut inout_writebacks: Vec<(
                PointerValue<'ctx>,
                PointerValue<'ctx>,
                CScalarType,
                &str,
            )> = Vec::new();
            let mut phys_arg_idx = 0u32;
            for (idx, param) in export.parameters.iter().enumerate() {
                match param.passing {
                    CParamPassing::ByValue => {
                        let llvm_param = wrapper
                            .get_nth_param(phys_arg_idx)
                            .expect("wrapper parameter count matches export plan");
                        phys_arg_idx += 1;
                        if param.ty == Some(CScalarType::Char) {
                            self.emit_char_scalar_check(
                                &builder,
                                wrapper,
                                llvm_param.into_int_value(),
                                &param.name,
                            )?;
                        }
                        if let Some(slot) = param_slots[idx] {
                            builder.build_store(slot, llvm_param)?;
                            call_args.push(slot.into());
                        } else {
                            call_args.push(llvm_param.into());
                        }
                    }
                    CParamPassing::InOutPointer => {
                        let ptr_val = wrapper
                            .get_nth_param(phys_arg_idx)
                            .expect("wrapper parameter count matches export plan")
                            .into_pointer_value();
                        phys_arg_idx += 1;
                        let is_null =
                            builder.build_is_null(ptr_val, &format!("{}_is_null", param.name))?;
                        self.runtime.abort_if(
                            &builder,
                            wrapper,
                            is_null,
                            &param.name,
                            AbortMessage::Text("null pointer passed to C ABI inout parameter"),
                        )?;
                        let scalar = param.ty.ok_or_else(|| {
                            LlvmAdapterError::Build("missing scalar type for inout param".into())
                        })?;
                        let slot = param_slots[idx]
                            .expect("InOutPointer parameter always has an entry stack slot");
                        if scalar == CScalarType::Bool {
                            let raw_byte = builder
                                .build_load(
                                    self.context.i8_type(),
                                    ptr_val,
                                    &format!("{}_raw_bool", param.name),
                                )?
                                .into_int_value();
                            let normalized = builder.build_int_compare(
                                IntPredicate::NE,
                                raw_byte,
                                self.context.i8_type().const_zero(),
                                &format!("{}_in_bool", param.name),
                            )?;
                            builder.build_store(slot, normalized)?;
                        } else {
                            let loaded = builder.build_load(
                                c_scalar_basic_type(self.context, scalar),
                                ptr_val,
                                &format!("{}_in", param.name),
                            )?;
                            if scalar == CScalarType::Char {
                                self.emit_char_scalar_check(
                                    &builder,
                                    wrapper,
                                    loaded.into_int_value(),
                                    &param.name,
                                )?;
                            }
                            builder.build_store(slot, loaded)?;
                        }
                        call_args.push(slot.into());
                        inout_writebacks.push((ptr_val, slot, scalar, &param.name));
                    }
                    CParamPassing::NullableScalarPtr => {
                        let raw_ptr = wrapper
                            .get_nth_param(phys_arg_idx)
                            .expect("wrapper NullableScalarPtr parameter")
                            .into_pointer_value();
                        phys_arg_idx += 1;
                        let scalar = param.ty.ok_or_else(|| {
                            LlvmAdapterError::Build("missing scalar type for nullable param".into())
                        })?;
                        let ssa_ty = param.ssa_type.ok_or_else(|| {
                            LlvmAdapterError::Build("missing SSA InlineNullable type".into())
                        })?;
                        let nullable_ty = self.type_map.basic_type(ssa_ty)?.into_struct_type();
                        let is_null =
                            builder.build_is_null(raw_ptr, &format!("{}_is_null", param.name))?;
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
                                self.emit_char_scalar_check(
                                    &builder,
                                    wrapper,
                                    val.into_int_value(),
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
                            .build_insert_value(
                                with_tag,
                                loaded,
                                1,
                                &format!("{}_some_val", param.name),
                            )?
                            .into_struct_value();
                        let some_exit_bb = builder.get_insert_block().ok_or_else(|| {
                            LlvmAdapterError::Build("missing insert block for nullable some".into())
                        })?;
                        builder.build_unconditional_branch(merge_bb)?;

                        builder.position_at_end(merge_bb);
                        let nullable_phi =
                            builder.build_phi(nullable_ty, &format!("{}_nullable", param.name))?;
                        nullable_phi
                            .add_incoming(&[(&null_val, null_bb), (&some_val, some_exit_bb)]);
                        let nullable_val = nullable_phi.as_basic_value();
                        if let Some(slot) = param_slots[idx] {
                            builder.build_store(slot, nullable_val)?;
                            call_args.push(slot.into());
                        } else {
                            call_args.push(nullable_val.into());
                        }
                    }
                    CParamPassing::StringView => {
                        let raw_ptr = wrapper
                            .get_nth_param(phys_arg_idx)
                            .expect("wrapper StringView ptr parameter")
                            .into_pointer_value();
                        let len = wrapper
                            .get_nth_param(phys_arg_idx + 1)
                            .expect("wrapper StringView len parameter")
                            .into_int_value();
                        phys_arg_idx += 2;

                        let zero_size = size_type.const_zero();
                        let is_empty = builder.build_int_compare(
                            IntPredicate::EQ,
                            len,
                            zero_size,
                            &format!("{}_is_empty", param.name),
                        )?;
                        let is_non_empty =
                            builder.build_not(is_empty, &format!("{}_is_non_empty", param.name))?;
                        let is_null =
                            builder.build_is_null(raw_ptr, &format!("{}_is_null", param.name))?;
                        let null_non_empty = builder.build_and(
                            is_non_empty,
                            is_null,
                            &format!("{}_null_non_empty", param.name),
                        )?;
                        self.runtime.abort_if(
                            &builder,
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
                            &builder,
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

                        let utf8_scanner = crate::llvm::utf8::define_error_offset(
                            self.context,
                            self.llvm,
                            size_type,
                        )?;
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
                            &builder,
                            wrapper,
                            invalid_utf8,
                            &format!("{}_utf8", param.name),
                            AbortMessage::Text("invalid UTF-8 passed to C ABI String parameter"),
                        )?;

                        let ssa_ty = param.ssa_type.ok_or_else(|| {
                            LlvmAdapterError::Build("missing SSA StringOwner type".into())
                        })?;
                        let string_struct_ty = self.type_map.basic_type(ssa_ty)?.into_struct_type();
                        let string_val = crate::llvm::string::build_owner(
                            &builder,
                            string_struct_ty,
                            safe_ptr,
                            len,
                            zero_size,
                            &format!("{}_view", param.name),
                        )?;
                        let slot = param_slots[idx]
                            .expect("StringView parameter always has an entry stack slot");
                        builder.build_store(slot, string_val)?;
                        call_args.push(slot.into());
                    }
                }
            }
            let out_buf_params = if let Some(base) = out_buf_base {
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
                    &builder,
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
                    &builder,
                    wrapper,
                    null_with_cap,
                    "out_ptr",
                    AbortMessage::Text(
                        "null out_ptr passed with non-zero out_cap to C ABI String return",
                    ),
                )?;
                Some((out_ptr, out_cap, out_len))
            } else {
                None
            };
            let out_nullable_ptr = if let Some(idx) = out_nullable_idx {
                let ptr = wrapper
                    .get_nth_param(idx)
                    .expect("wrapper NullableScalarOut out_val parameter")
                    .into_pointer_value();
                let is_null = builder.build_is_null(ptr, "out_val_is_null")?;
                self.runtime.abort_if(
                    &builder,
                    wrapper,
                    is_null,
                    "out_val",
                    AbortMessage::Text(
                        "null out_val pointer passed to C ABI nullable scalar return",
                    ),
                )?;
                Some(ptr)
            } else {
                None
            };

            let call_site = builder.build_call(internal, &call_args, "")?;

            // Write back isolated inout slots strictly in left-to-right parameter order.
            for (c_ptr, slot, scalar, name) in inout_writebacks {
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

            match export.result {
                CResultPlan::Void => {
                    builder.build_return(None)?;
                }
                CResultPlan::Direct { .. } => {
                    let ret_val = match call_site.try_as_basic_value() {
                        ValueKind::Basic(value) => value,
                        ValueKind::Instruction(_) => {
                            return Err(LlvmAdapterError::Build(format!(
                                "C export `{}` expected scalar return value from internal function",
                                export.export_name
                            )));
                        }
                    };
                    builder.build_return(Some(&ret_val))?;
                }
                CResultPlan::StringBuffer => {
                    let ssa_ty = export.result_ssa_type.ok_or_else(|| {
                        LlvmAdapterError::Build("missing SSA StringOwner return type".into())
                    })?;
                    let (out_ptr, out_cap, out_len) =
                        out_buf_params.expect("StringBuffer return always has out_buf_params");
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

                    let fits = builder.build_int_compare(
                        IntPredicate::ULE,
                        ret_len,
                        out_cap,
                        "out_fits",
                    )?;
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
                    self.runtime.emit_drop(&builder, ssa_ty, ret_val)?;
                    let status = status_phi.as_basic_value();
                    builder.build_return(Some(&status))?;
                }
                CResultPlan::NullableScalarOut { ty } => {
                    let out_val = out_nullable_ptr
                        .expect("NullableScalarOut return always has out_val pointer");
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
                    if ty == CScalarType::Bool {
                        let out_byte = builder.build_int_z_extend(
                            payload.into_int_value(),
                            self.context.i8_type(),
                            "out_bool_byte",
                        )?;
                        builder.build_store(out_val, out_byte)?;
                    } else {
                        builder.build_store(out_val, payload)?;
                    }
                    builder.build_unconditional_branch(done_bb)?;

                    builder.position_at_end(done_bb);
                    builder.build_return(Some(&present))?;
                }
            }
        }
        Ok(())
    }

    fn emit_char_scalar_check(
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
}
