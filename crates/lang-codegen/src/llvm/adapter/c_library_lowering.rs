//! Library-mode LLVM lowering entrypoints (no synthetic `main`, C ABI wrappers).

#[path = "c_library_lowering_cb.rs"]
mod cb_helpers;
#[path = "c_library_lowering_cb_str.rs"]
mod cb_str_helpers;
#[path = "c_library_lowering_helpers.rs"]
mod helpers;
#[path = "c_library_lowering_inout_opt.rs"]
mod inout_opt_helpers;
#[path = "c_library_lowering_inout_str.rs"]
mod inout_str_helpers;
#[path = "c_library_lowering_out.rs"]
mod out_helpers;
#[path = "c_library_lowering_pod.rs"]
mod pod_helpers;
#[path = "c_library_lowering_ret.rs"]
mod ret_helpers;
#[path = "c_library_lowering_sig.rs"]
mod sig_helpers;

use std::path::Path;

use inkwell::{
    AddressSpace, IntPredicate,
    context::Context,
    targets::FileType,
    values::{BasicMetadataValueEnum, PointerValue},
};
use lang_frontend::source::SourceMap;

use crate::{
    c_abi::{CLibraryExportPlan, CParamPassing, CResultPlan, CScalarType},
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

use out_helpers::InOutWritebackKind;
use sig_helpers::{DeclaredWrapper, c_scalar_basic_type};

impl<'ctx, 'llvm, 'ssa, 'sources> ModuleLowerer<'ctx, 'llvm, 'ssa, 'sources> {
    pub(super) fn define_c_export_wrappers(
        &self,
        export_plan: &CLibraryExportPlan,
    ) -> Result<(), LlvmAdapterError> {
        let builder = self.context.create_builder();
        let ptr_type = self.context.ptr_type(AddressSpace::default());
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

            let DeclaredWrapper {
                function: wrapper,
                out_buf_base,
                out_nullable_idx,
                out_pod_idx,
            } = self.declare_c_export_wrapper(export)?;

            let entry_bb = self.context.append_basic_block(wrapper, "entry");
            builder.position_at_end(entry_bb);

            // Emit all entry allocas before any runtime-check branches so every `alloca`
            // remains strictly in the entry block (`stack_slot::require_entry_slots`).
            let mut cb_ctx_slots: Vec<Option<PointerValue<'ctx>>> =
                Vec::with_capacity(export.parameters.len());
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
                    CParamPassing::NullableScalarPtr | CParamPassing::NullablePodStructPtr(_) => {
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
                    CParamPassing::StringView
                    | CParamPassing::NullableStringView
                    | CParamPassing::InOutStringBuffer
                    | CParamPassing::NullableScalarInOutPtr
                    | CParamPassing::NullablePodStructInOutPtr(_)
                    | CParamPassing::ScalarSliceView
                    | CParamPassing::NullableScalarSliceView
                    | CParamPassing::PodStructSliceView(_)
                    | CParamPassing::NullablePodStructSliceView(_)
                    | CParamPassing::PodStructInOutPtr(_)
                    | CParamPassing::OpaqueHandlePtr(_)
                    | CParamPassing::NullableOpaqueHandlePtr(_)
                    | CParamPassing::OpaqueHandleInOutPtr(_)
                    | CParamPassing::NullableOpaqueHandleInOutPtr(_) => {
                        let ssa_ty = param.ssa_type.ok_or_else(|| {
                            LlvmAdapterError::Build("missing SSA slot type".into())
                        })?;
                        let slot_ty = self.type_map.basic_type(ssa_ty)?;
                        let slot =
                            builder.build_alloca(slot_ty, &format!("{}_slot", param.name))?;
                        param_slots.push(Some(slot));
                    }
                    CParamPassing::CallbackFn(_) => {
                        let ctx_ty = self
                            .context
                            .struct_type(&[ptr_type.into(), ptr_type.into()], false);
                        cb_ctx_slots.resize(param_slots.len(), None);
                        cb_ctx_slots.push(Some(
                            builder.build_alloca(ctx_ty, &format!("{}_cb_ctx", param.name))?,
                        ));
                        param_slots.push(if param.internal_shared_slot {
                            let ssa_ty = param.ssa_type.ok_or_else(|| {
                                LlvmAdapterError::Build("missing SSA callback type".into())
                            })?;
                            Some(builder.build_alloca(
                                self.type_map.basic_type(ssa_ty)?,
                                &format!("{}_slot", param.name),
                            )?)
                        } else {
                            None
                        });
                        continue;
                    }
                    CParamPassing::PodStructConstPtr(_) => {
                        if !param.internal_shared_slot {
                            param_slots.push(None);
                            continue;
                        }
                        let ssa_ty = param.ssa_type.ok_or_else(|| {
                            LlvmAdapterError::Build("missing SSA POD struct type".into())
                        })?;
                        let slot_ty = self.type_map.basic_type(ssa_ty)?;
                        let slot =
                            builder.build_alloca(slot_ty, &format!("{}_slot", param.name))?;
                        param_slots.push(Some(slot));
                    }
                }
            }

            cb_ctx_slots.resize(export.parameters.len(), None);
            let mut call_args: Vec<BasicMetadataValueEnum<'ctx>> =
                Vec::with_capacity(export.parameters.len());
            let mut inout_writebacks: Vec<(
                PointerValue<'ctx>,
                PointerValue<'ctx>,
                InOutWritebackKind<'ctx>,
                &str,
            )> = Vec::new();
            let mut inout_string_writebacks = Vec::new();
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
                        inout_writebacks.push((
                            ptr_val,
                            slot,
                            InOutWritebackKind::Scalar(scalar),
                            &param.name,
                        ));
                    }
                    CParamPassing::NullableScalarPtr => {
                        let raw_ptr = wrapper
                            .get_nth_param(phys_arg_idx)
                            .expect("wrapper NullableScalarPtr parameter")
                            .into_pointer_value();
                        phys_arg_idx += 1;
                        let arg = self.lower_nullable_scalar_param(
                            &builder,
                            wrapper,
                            param,
                            raw_ptr,
                            param_slots[idx],
                        )?;
                        call_args.push(arg);
                    }
                    CParamPassing::NullableScalarInOutPtr => {
                        let val_ptr = wrapper
                            .get_nth_param(phys_arg_idx)
                            .expect("wrapper NullableScalarInOutPtr val parameter")
                            .into_pointer_value();
                        let present_ptr = wrapper
                            .get_nth_param(phys_arg_idx + 1)
                            .expect("wrapper NullableScalarInOutPtr present parameter")
                            .into_pointer_value();
                        phys_arg_idx += 2;
                        let scalar = param.ty.ok_or_else(|| {
                            LlvmAdapterError::Build(
                                "missing scalar type for NullableScalarInOutPtr".into(),
                            )
                        })?;
                        let ssa_ty = param.ssa_type.ok_or_else(|| {
                            LlvmAdapterError::Build(
                                "missing SSA type for NullableScalarInOutPtr".into(),
                            )
                        })?;
                        let nullable_ty = self.type_map.basic_type(ssa_ty)?;
                        let slot = param_slots[idx]
                            .expect("NullableScalarInOutPtr always has an entry stack slot");
                        let arg = self.lower_nullable_scalar_inout_param(
                            &builder,
                            wrapper,
                            param,
                            val_ptr,
                            present_ptr,
                            slot,
                        )?;
                        call_args.push(arg);
                        inout_writebacks.push((
                            val_ptr,
                            slot,
                            InOutWritebackKind::NullableScalar(nullable_ty, scalar, present_ptr),
                            &param.name,
                        ));
                    }
                    CParamPassing::NullablePodStructPtr(struct_idx) => {
                        let raw_ptr = wrapper
                            .get_nth_param(phys_arg_idx)
                            .expect("wrapper NullablePodStructPtr parameter")
                            .into_pointer_value();
                        phys_arg_idx += 1;
                        let arg = self.lower_nullable_pod_struct_param(
                            &builder,
                            wrapper,
                            param,
                            raw_ptr,
                            param_slots[idx],
                            (&export_plan.pod_structs, struct_idx),
                        )?;
                        call_args.push(arg);
                    }
                    CParamPassing::NullablePodStructInOutPtr(struct_idx) => {
                        let val_ptr = wrapper
                            .get_nth_param(phys_arg_idx)
                            .expect("wrapper NullablePodStructInOutPtr val parameter")
                            .into_pointer_value();
                        let present_ptr = wrapper
                            .get_nth_param(phys_arg_idx + 1)
                            .expect("wrapper NullablePodStructInOutPtr present parameter")
                            .into_pointer_value();
                        phys_arg_idx += 2;
                        let ssa_ty = param.ssa_type.ok_or_else(|| {
                            LlvmAdapterError::Build(
                                "missing SSA type for NullablePodStructInOutPtr".into(),
                            )
                        })?;
                        let nullable_ty = self.type_map.basic_type(ssa_ty)?;
                        let slot = param_slots[idx]
                            .expect("NullablePodStructInOutPtr always has an entry stack slot");
                        let arg = self.lower_nullable_pod_struct_inout_param(
                            &builder,
                            wrapper,
                            param,
                            val_ptr,
                            present_ptr,
                            slot,
                            (&export_plan.pod_structs, struct_idx),
                        )?;
                        call_args.push(arg);
                        inout_writebacks.push((
                            val_ptr,
                            slot,
                            InOutWritebackKind::NullablePodStruct(
                                nullable_ty,
                                struct_idx,
                                present_ptr,
                            ),
                            &param.name,
                        ));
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
                        let slot = param_slots[idx]
                            .expect("StringView parameter always has an entry stack slot");
                        let arg = self.lower_string_view_param(
                            &builder, wrapper, param, raw_ptr, len, slot,
                        )?;
                        call_args.push(arg);
                    }
                    CParamPassing::NullableStringView => {
                        let raw_ptr = wrapper
                            .get_nth_param(phys_arg_idx)
                            .expect("wrapper NullableStringView ptr parameter")
                            .into_pointer_value();
                        let len = wrapper
                            .get_nth_param(phys_arg_idx + 1)
                            .expect("wrapper NullableStringView len parameter")
                            .into_int_value();
                        let present = wrapper
                            .get_nth_param(phys_arg_idx + 2)
                            .expect("wrapper NullableStringView present parameter")
                            .into_int_value();
                        phys_arg_idx += 3;
                        let slot = param_slots[idx]
                            .expect("NullableStringView parameter always has an entry stack slot");
                        let arg = self.lower_nullable_string_view_param(
                            &builder,
                            wrapper,
                            param,
                            (raw_ptr, len, present),
                            slot,
                        )?;
                        call_args.push(arg);
                    }
                    CParamPassing::InOutStringBuffer => {
                        let raw_ptr = wrapper
                            .get_nth_param(phys_arg_idx)
                            .expect("wrapper InOutStringBuffer ptr parameter")
                            .into_pointer_value();
                        let cap = wrapper
                            .get_nth_param(phys_arg_idx + 1)
                            .expect("wrapper InOutStringBuffer cap parameter")
                            .into_int_value();
                        let len_ptr = wrapper
                            .get_nth_param(phys_arg_idx + 2)
                            .expect("wrapper InOutStringBuffer len parameter")
                            .into_pointer_value();
                        phys_arg_idx += 3;
                        let slot = param_slots[idx]
                            .expect("InOutStringBuffer parameter always has an entry stack slot");
                        let ssa_ty = param.ssa_type.ok_or_else(|| {
                            LlvmAdapterError::Build("missing SSA StringOwner type".into())
                        })?;
                        let arg = self.lower_inout_string_param(
                            &builder,
                            wrapper,
                            param,
                            (raw_ptr, cap, len_ptr),
                            slot,
                        )?;
                        call_args.push(arg);
                        inout_string_writebacks.push((
                            raw_ptr,
                            cap,
                            len_ptr,
                            slot,
                            ssa_ty,
                            param.name.as_str(),
                        ));
                    }
                    CParamPassing::ScalarSliceView => {
                        let raw_ptr = wrapper
                            .get_nth_param(phys_arg_idx)
                            .expect("wrapper ScalarSliceView ptr parameter")
                            .into_pointer_value();
                        let len = wrapper
                            .get_nth_param(phys_arg_idx + 1)
                            .expect("wrapper ScalarSliceView len parameter")
                            .into_int_value();
                        phys_arg_idx += 2;
                        let slot = param_slots[idx]
                            .expect("ScalarSliceView parameter always has an entry stack slot");
                        let scalar = param.ty.ok_or_else(|| {
                            LlvmAdapterError::Build(
                                "missing scalar element type for ScalarSliceView".into(),
                            )
                        })?;
                        let arg = self.lower_slice_view_param(
                            &builder,
                            wrapper,
                            param,
                            (raw_ptr, len),
                            slot,
                            (scalar.size_bytes() as u64, scalar.alignment() as u64, None),
                        )?;
                        call_args.push(arg);
                    }
                    CParamPassing::NullableScalarSliceView => {
                        let raw_ptr = wrapper
                            .get_nth_param(phys_arg_idx)
                            .expect("wrapper NullableScalarSliceView ptr parameter")
                            .into_pointer_value();
                        let len = wrapper
                            .get_nth_param(phys_arg_idx + 1)
                            .expect("wrapper NullableScalarSliceView len parameter")
                            .into_int_value();
                        let present = wrapper
                            .get_nth_param(phys_arg_idx + 2)
                            .expect("wrapper NullableScalarSliceView present parameter")
                            .into_int_value();
                        phys_arg_idx += 3;
                        let slot = param_slots[idx].expect(
                            "NullableScalarSliceView parameter always has an entry stack slot",
                        );
                        let scalar = param.ty.ok_or_else(|| {
                            LlvmAdapterError::Build(
                                "missing scalar element type for NullableScalarSliceView".into(),
                            )
                        })?;
                        let arg = self.lower_nullable_slice_view_param(
                            &builder,
                            wrapper,
                            param,
                            (raw_ptr, len, present),
                            slot,
                            (scalar.size_bytes() as u64, scalar.alignment() as u64, None),
                        )?;
                        call_args.push(arg);
                    }
                    CParamPassing::NullablePodStructSliceView(struct_idx) => {
                        let raw_ptr = wrapper
                            .get_nth_param(phys_arg_idx)
                            .expect("wrapper NullablePodStructSliceView ptr parameter")
                            .into_pointer_value();
                        let len = wrapper
                            .get_nth_param(phys_arg_idx + 1)
                            .expect("wrapper NullablePodStructSliceView len parameter")
                            .into_int_value();
                        let present = wrapper
                            .get_nth_param(phys_arg_idx + 2)
                            .expect("wrapper NullablePodStructSliceView present parameter")
                            .into_int_value();
                        phys_arg_idx += 3;
                        let slot = param_slots[idx].expect(
                            "NullablePodStructSliceView parameter always has an entry stack slot",
                        );
                        let (elem_size, elem_align) =
                            export_plan.pod_structs[struct_idx].layout(&export_plan.pod_structs);
                        let arg = self.lower_nullable_slice_view_param(
                            &builder,
                            wrapper,
                            param,
                            (raw_ptr, len, present),
                            slot,
                            (
                                elem_size as u64,
                                elem_align as u64,
                                Some((&export_plan.pod_structs, struct_idx)),
                            ),
                        )?;
                        call_args.push(arg);
                    }
                    CParamPassing::PodStructSliceView(struct_idx) => {
                        let raw_ptr = wrapper
                            .get_nth_param(phys_arg_idx)
                            .expect("wrapper PodStructSliceView ptr parameter")
                            .into_pointer_value();
                        let len = wrapper
                            .get_nth_param(phys_arg_idx + 1)
                            .expect("wrapper PodStructSliceView len parameter")
                            .into_int_value();
                        phys_arg_idx += 2;
                        let slot = param_slots[idx]
                            .expect("PodStructSliceView parameter always has an entry stack slot");
                        let (elem_size, elem_align) =
                            export_plan.pod_structs[struct_idx].layout(&export_plan.pod_structs);
                        let arg = self.lower_slice_view_param(
                            &builder,
                            wrapper,
                            param,
                            (raw_ptr, len),
                            slot,
                            (
                                elem_size as u64,
                                elem_align as u64,
                                Some((&export_plan.pod_structs, struct_idx)),
                            ),
                        )?;
                        call_args.push(arg);
                    }
                    CParamPassing::PodStructConstPtr(struct_idx) => {
                        let raw_ptr = wrapper
                            .get_nth_param(phys_arg_idx)
                            .expect("wrapper PodStructConstPtr parameter")
                            .into_pointer_value();
                        phys_arg_idx += 1;
                        let is_null =
                            builder.build_is_null(raw_ptr, &format!("{}_is_null", param.name))?;
                        self.runtime.abort_if(
                            &builder,
                            wrapper,
                            is_null,
                            &param.name,
                            AbortMessage::Text("null pointer passed to C ABI struct parameter"),
                        )?;
                        let ssa_ty = param.ssa_type.ok_or_else(|| {
                            LlvmAdapterError::Build("missing SSA POD struct type".into())
                        })?;
                        let struct_ty = self.type_map.basic_type(ssa_ty)?;
                        let loaded = if export_plan.pod_structs[struct_idx]
                            .has_bool_field(&export_plan.pod_structs)
                        {
                            let c_ty =
                                self.pod_struct_c_llvm_type(&export_plan.pod_structs, struct_idx);
                            let raw = builder.build_load(
                                c_ty,
                                raw_ptr,
                                &format!("{}_raw", param.name),
                            )?;
                            self.pod_struct_from_c_value(
                                &builder,
                                wrapper,
                                (&export_plan.pod_structs, struct_idx),
                                struct_ty.into_struct_type(),
                                raw,
                                &param.name,
                            )?
                        } else {
                            let val = builder.build_load(
                                struct_ty,
                                raw_ptr,
                                &format!("{}_in", param.name),
                            )?;
                            if export_plan.pod_structs[struct_idx]
                                .has_char_field(&export_plan.pod_structs)
                            {
                                self.emit_pod_char_checks(
                                    &builder,
                                    wrapper,
                                    &export_plan.pod_structs,
                                    struct_idx,
                                    val,
                                    &param.name,
                                )?;
                            }
                            val
                        };
                        if let Some(slot) = param_slots[idx] {
                            builder.build_store(slot, loaded)?;
                            call_args.push(slot.into());
                        } else {
                            call_args.push(loaded.into());
                        }
                    }
                    CParamPassing::PodStructInOutPtr(struct_idx) => {
                        let raw_ptr = wrapper
                            .get_nth_param(phys_arg_idx)
                            .expect("wrapper PodStructInOutPtr parameter")
                            .into_pointer_value();
                        phys_arg_idx += 1;
                        let is_null =
                            builder.build_is_null(raw_ptr, &format!("{}_is_null", param.name))?;
                        self.runtime.abort_if(
                            &builder,
                            wrapper,
                            is_null,
                            &param.name,
                            AbortMessage::Text(
                                "null pointer passed to C ABI inout struct parameter",
                            ),
                        )?;
                        let ssa_ty = param.ssa_type.ok_or_else(|| {
                            LlvmAdapterError::Build("missing SSA POD struct type".into())
                        })?;
                        let struct_ty = self.type_map.basic_type(ssa_ty)?;
                        let slot = param_slots[idx]
                            .expect("PodStructInOutPtr always has an entry stack slot");
                        let loaded = if export_plan.pod_structs[struct_idx]
                            .has_bool_field(&export_plan.pod_structs)
                        {
                            let c_ty =
                                self.pod_struct_c_llvm_type(&export_plan.pod_structs, struct_idx);
                            let raw = builder.build_load(
                                c_ty,
                                raw_ptr,
                                &format!("{}_raw", param.name),
                            )?;
                            self.pod_struct_from_c_value(
                                &builder,
                                wrapper,
                                (&export_plan.pod_structs, struct_idx),
                                struct_ty.into_struct_type(),
                                raw,
                                &param.name,
                            )?
                        } else {
                            let val = builder.build_load(
                                struct_ty,
                                raw_ptr,
                                &format!("{}_in", param.name),
                            )?;
                            if export_plan.pod_structs[struct_idx]
                                .has_char_field(&export_plan.pod_structs)
                            {
                                self.emit_pod_char_checks(
                                    &builder,
                                    wrapper,
                                    &export_plan.pod_structs,
                                    struct_idx,
                                    val,
                                    &param.name,
                                )?;
                            }
                            val
                        };
                        builder.build_store(slot, loaded)?;
                        call_args.push(slot.into());
                        inout_writebacks.push((
                            raw_ptr,
                            slot,
                            InOutWritebackKind::PodStruct(struct_ty, struct_idx),
                            &param.name,
                        ));
                    }
                    CParamPassing::CallbackFn(cb_idx) => {
                        let c_fn_ptr = wrapper
                            .get_nth_param(phys_arg_idx)
                            .expect("cb fn")
                            .into_pointer_value();
                        let user_data = wrapper
                            .get_nth_param(phys_arg_idx + 1)
                            .expect("cb data")
                            .into_pointer_value();
                        phys_arg_idx += 2;
                        let ctx_slot = cb_ctx_slots[idx].expect("CallbackFn always has ctx_slot");
                        let arg = self.lower_callback_param(
                            &builder,
                            wrapper,
                            (
                                cb_idx,
                                &export_plan.callbacks[cb_idx],
                                export.target,
                                &export_plan.pod_structs,
                            ),
                            (c_fn_ptr, user_data, ctx_slot, param_slots[idx]),
                            &param.name,
                        )?;
                        call_args.push(arg);
                    }
                    CParamPassing::OpaqueHandlePtr(_) => {
                        let raw_ptr = wrapper
                            .get_nth_param(phys_arg_idx)
                            .expect("handle")
                            .into_pointer_value();
                        phys_arg_idx += 1;
                        let slot = param_slots[idx].expect("OpaqueHandlePtr slot");
                        call_args.push(self.lower_opaque_handle_param(
                            &builder,
                            wrapper,
                            raw_ptr,
                            slot,
                            &param.name,
                        )?);
                    }
                    CParamPassing::NullableOpaqueHandlePtr(_) => {
                        let raw_ptr = wrapper
                            .get_nth_param(phys_arg_idx)
                            .expect("nullable handle")
                            .into_pointer_value();
                        phys_arg_idx += 1;
                        let slot = param_slots[idx].expect("NullableOpaqueHandlePtr slot");
                        builder.build_store(slot, raw_ptr)?;
                        call_args.push(slot.into());
                    }
                    CParamPassing::OpaqueHandleInOutPtr(_)
                    | CParamPassing::NullableOpaqueHandleInOutPtr(_) => {
                        let nullable = matches!(
                            param.passing,
                            CParamPassing::NullableOpaqueHandleInOutPtr(_)
                        );
                        let pp = wrapper
                            .get_nth_param(phys_arg_idx)
                            .expect("inout handle")
                            .into_pointer_value();
                        phys_arg_idx += 1;
                        let slot = param_slots[idx].expect("OpaqueHandleInOutPtr slot");
                        call_args.push(self.lower_opaque_handle_inout_param(
                            &builder,
                            wrapper,
                            pp,
                            slot,
                            &param.name,
                            nullable,
                        )?);
                        inout_writebacks.push((
                            pp,
                            slot,
                            InOutWritebackKind::OpaqueHandle,
                            &param.name,
                        ));
                    }
                }
            }

            let out_buf_params = if let Some(base) = out_buf_base {
                Some(self.validate_string_buffer_out_params(&builder, wrapper, base)?)
            } else {
                None
            };
            let out_nullable_ptr = if let Some(idx) = out_nullable_idx {
                Some(self.validate_out_val_param(
                    &builder,
                    wrapper,
                    idx,
                    "null out_val pointer passed to C ABI nullable scalar return",
                )?)
            } else {
                None
            };
            let out_pod_ptr = if let Some(idx) = out_pod_idx {
                let msg = if matches!(export.result, CResultPlan::PodStructOut { .. }) {
                    "null out_val pointer passed to C ABI struct return"
                } else {
                    "null out_val pointer passed to C ABI scalar return"
                };
                Some(self.validate_out_val_param(&builder, wrapper, idx, msg)?)
            } else {
                None
            };

            let call_site = builder.build_call(internal, &call_args, "")?;

            // Write back isolated inout slots strictly in left-to-right parameter order.
            self.emit_inout_writebacks(&builder, &export_plan.pod_structs, inout_writebacks)?;

            self.emit_c_export_return(
                &builder,
                wrapper,
                export,
                export_plan,
                call_site,
                (out_buf_params, out_nullable_ptr, out_pod_ptr),
                &inout_string_writebacks,
            )?;
        }
        self.define_opaque_handle_free_wrappers(&export_plan.opaque_handles)?;
        Ok(())
    }
}
