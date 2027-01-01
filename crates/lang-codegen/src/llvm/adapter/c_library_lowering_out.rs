//! Out-parameter validation and `inout` writeback helpers for C ABI export wrappers.

use inkwell::{
    AddressSpace, IntPredicate,
    attributes::{Attribute, AttributeLoc},
    builder::Builder,
    module::Linkage,
    types::{BasicMetadataTypeEnum, BasicType, BasicTypeEnum},
    values::{
        BasicMetadataValueEnum, CallSiteValue, FunctionValue, IntValue, PointerValue, ValueKind,
    },
};

use crate::{
    c_abi::{
        CArgExtension, CCallbackSignature, CFnAbiPlan, COpaqueHandleDef, CPodStructDef,
        CScalarType, CTarget,
    },
    llvm::runtime::AbortMessage,
};

use super::super::super::LlvmAdapterError;
use super::super::ModuleLowerer;
use super::c_scalar_basic_type;

pub(super) enum InOutWritebackKind<'ctx> {
    Scalar(CScalarType),
    PodStruct(BasicTypeEnum<'ctx>, usize),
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
    pub(super) fn define_callback_trampoline(
        &self,
        cb_idx: usize,
        cb_sig: &CCallbackSignature,
        target: CTarget,
        pod_structs: &[CPodStructDef],
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let name = format!("koven.c_abi.cb_trampoline.{cb_idx}");
        if let Some(existing) = self.llvm.get_function(&name) {
            return Ok(existing);
        }
        let ptr_type = self.context.ptr_type(AddressSpace::default());
        let mut tramp_params: Vec<BasicMetadataTypeEnum<'ctx>> = vec![ptr_type.into()];
        let mut c_params: Vec<BasicMetadataTypeEnum<'ctx>> =
            Vec::with_capacity(cb_sig.params.len() + 1);
        for p in &cb_sig.params {
            match p.kind {
                crate::c_abi::CCallbackParamKind::Scalar(ty) => {
                    let scalar_ty = c_scalar_basic_type(self.context, ty);
                    if p.is_loan {
                        tramp_params.push(ptr_type.into());
                    } else {
                        tramp_params.push(scalar_ty.into());
                    }
                    c_params.push(scalar_ty.into());
                }
                crate::c_abi::CCallbackParamKind::NullableScalar(_) => {
                    if p.is_loan {
                        tramp_params.push(ptr_type.into());
                    } else {
                        tramp_params.push(self.type_map.basic_type(p.ssa_type)?.into());
                    }
                    c_params.push(ptr_type.into());
                }
                crate::c_abi::CCallbackParamKind::PodStruct(_)
                | crate::c_abi::CCallbackParamKind::NullablePodStruct(_) => {
                    if p.is_loan {
                        tramp_params.push(ptr_type.into());
                    } else {
                        tramp_params.push(self.type_map.basic_type(p.ssa_type)?.into());
                    }
                    c_params.push(ptr_type.into());
                }
                crate::c_abi::CCallbackParamKind::StringView => {
                    tramp_params.push(ptr_type.into());
                    c_params.push(ptr_type.into());
                    c_params.push(self.runtime.size_type().into());
                }
                crate::c_abi::CCallbackParamKind::OpaqueHandle(_) => {
                    tramp_params.push(ptr_type.into());
                    c_params.push(ptr_type.into());
                }
            }
        }
        if cb_sig.ret_pod_struct.is_some() {
            c_params.push(ptr_type.into()); // S *out_val
        }
        c_params.push(ptr_type.into()); // void *user_data

        let (tramp_fn_ty, c_fn_ty) = if let Some((_, ret_ssa_ty)) = cb_sig.ret_pod_struct {
            let ret_basic_ty = self.type_map.basic_type(ret_ssa_ty)?;
            (
                ret_basic_ty.fn_type(&tramp_params, false),
                self.context.void_type().fn_type(&c_params, false),
            )
        } else {
            match cb_sig.ret {
                None => (
                    self.context.void_type().fn_type(&tramp_params, false),
                    self.context.void_type().fn_type(&c_params, false),
                ),
                Some(CScalarType::Bool) => (
                    self.context.bool_type().fn_type(&tramp_params, false),
                    self.context.i8_type().fn_type(&c_params, false),
                ),
                Some(ret) => {
                    let rty = c_scalar_basic_type(self.context, ret);
                    (
                        rty.fn_type(&tramp_params, false),
                        rty.fn_type(&c_params, false),
                    )
                }
            }
        };

        let tramp = self
            .llvm
            .add_function(&name, tramp_fn_ty, Some(Linkage::Internal));
        let builder = self.context.create_builder();
        let entry_bb = self.context.append_basic_block(tramp, "entry");
        builder.position_at_end(entry_bb);

        // Allocate any POD/nullable stack slots at the very start of entry block.
        let mut pod_slots: Vec<Option<PointerValue<'ctx>>> =
            Vec::with_capacity(cb_sig.params.len());
        for (i, p) in cb_sig.params.iter().enumerate() {
            match p.kind {
                crate::c_abi::CCallbackParamKind::NullableScalar(ty) => {
                    let slot_ty = if ty == CScalarType::Bool {
                        self.context.i8_type().into()
                    } else {
                        c_scalar_basic_type(self.context, ty)
                    };
                    pod_slots.push(Some(
                        builder.build_alloca(slot_ty, &format!("cb_null_scalar_slot{i}"))?,
                    ));
                }
                crate::c_abi::CCallbackParamKind::NullablePodStruct(struct_idx) => {
                    let slot_ty: BasicTypeEnum<'ctx> =
                        if pod_structs[struct_idx].has_bool_field(pod_structs) {
                            self.pod_struct_c_llvm_type(pod_structs, struct_idx).into()
                        } else {
                            self.pod_struct_llvm_type(pod_structs, struct_idx).into()
                        };
                    pod_slots.push(Some(
                        builder.build_alloca(slot_ty, &format!("cb_null_pod_slot{i}"))?,
                    ));
                }
                crate::c_abi::CCallbackParamKind::PodStruct(struct_idx) => {
                    let needs_bool_conv = pod_structs[struct_idx].has_bool_field(pod_structs);
                    if needs_bool_conv {
                        let c_ty = self.pod_struct_c_llvm_type(pod_structs, struct_idx);
                        pod_slots.push(Some(
                            builder.build_alloca(c_ty, &format!("cb_pod_c_slot{i}"))?,
                        ));
                    } else if !p.is_loan {
                        let agg_ty = self.type_map.basic_type(p.ssa_type)?;
                        pod_slots.push(Some(
                            builder.build_alloca(agg_ty, &format!("cb_pod_slot{i}"))?,
                        ));
                    } else {
                        pod_slots.push(None);
                    }
                }
                _ => pod_slots.push(None),
            }
        }
        let ret_pod_slot = if let Some((struct_idx, ret_ssa_ty)) = cb_sig.ret_pod_struct {
            let slot_ty: BasicTypeEnum<'ctx> =
                if pod_structs[struct_idx].has_bool_field(pod_structs) {
                    self.pod_struct_c_llvm_type(pod_structs, struct_idx).into()
                } else {
                    self.type_map.basic_type(ret_ssa_ty)?
                };
            Some(builder.build_alloca(slot_ty, "cb_ret_pod_slot")?)
        } else {
            None
        };

        let ctx_ty = self
            .context
            .struct_type(&[ptr_type.into(), ptr_type.into()], false);
        let env_ptr = tramp.get_nth_param(0).expect("env").into_pointer_value();
        let c_fn_slot = builder.build_struct_gep(ctx_ty, env_ptr, 0, "cb_fn_slot")?;
        let data_slot = builder.build_struct_gep(ctx_ty, env_ptr, 1, "cb_data_slot")?;
        let c_fn_ptr = builder
            .build_load(ptr_type, c_fn_slot, "cb_fn")?
            .into_pointer_value();
        let user_data = builder
            .build_load(ptr_type, data_slot, "cb_user_data")?
            .into_pointer_value();

        let mut call_args: Vec<BasicMetadataValueEnum<'ctx>> =
            Vec::with_capacity(cb_sig.params.len() + 2);
        let mut scalar_ext_locs: Vec<(u32, CScalarType)> = Vec::new();
        for (i, p) in cb_sig.params.iter().enumerate() {
            let arg_val = tramp
                .get_nth_param((i + 1) as u32)
                .expect("trampoline param");
            let c_idx = call_args.len() as u32;
            match p.kind {
                crate::c_abi::CCallbackParamKind::Scalar(ty) => {
                    let val = if p.is_loan {
                        let scalar_ty = c_scalar_basic_type(self.context, ty);
                        builder.build_load(
                            scalar_ty,
                            arg_val.into_pointer_value(),
                            &format!("cb_arg{i}"),
                        )?
                    } else {
                        arg_val
                    };
                    scalar_ext_locs.push((c_idx, ty));
                    call_args.push(val.into());
                }
                crate::c_abi::CCallbackParamKind::NullableScalar(ty) => {
                    let nullable_ty = self.type_map.basic_type(p.ssa_type)?;
                    let nullable_val = if p.is_loan {
                        builder
                            .build_load(
                                nullable_ty,
                                arg_val.into_pointer_value(),
                                &format!("cb_null_in{i}"),
                            )?
                            .into_struct_value()
                    } else {
                        arg_val.into_struct_value()
                    };
                    let present = builder
                        .build_extract_value(nullable_val, 0, &format!("cb_null{i}_present"))?
                        .into_int_value();
                    let slot = pod_slots[i].expect("nullable scalar slot");
                    let some_bb = self
                        .context
                        .append_basic_block(tramp, &format!("cb_null{i}_some"));
                    let cont_bb = self
                        .context
                        .append_basic_block(tramp, &format!("cb_null{i}_cont"));
                    builder.build_conditional_branch(present, some_bb, cont_bb)?;

                    builder.position_at_end(some_bb);
                    let payload = builder.build_extract_value(
                        nullable_val,
                        1,
                        &format!("cb_null{i}_payload"),
                    )?;
                    if ty == CScalarType::Bool {
                        let byte = builder.build_int_z_extend(
                            payload.into_int_value(),
                            self.context.i8_type(),
                            &format!("cb_null{i}_byte"),
                        )?;
                        builder.build_store(slot, byte)?;
                    } else {
                        builder.build_store(slot, payload)?;
                    }
                    builder.build_unconditional_branch(cont_bb)?;

                    builder.position_at_end(cont_bb);
                    let out_ptr = builder
                        .build_select(
                            present,
                            slot,
                            ptr_type.const_null(),
                            &format!("cb_null{i}_ptr"),
                        )?
                        .into_pointer_value();
                    call_args.push(out_ptr.into());
                }
                crate::c_abi::CCallbackParamKind::NullablePodStruct(struct_idx) => {
                    let nullable_ty = self.type_map.basic_type(p.ssa_type)?;
                    let nullable_val = if p.is_loan {
                        builder
                            .build_load(
                                nullable_ty,
                                arg_val.into_pointer_value(),
                                &format!("cb_npod_in{i}"),
                            )?
                            .into_struct_value()
                    } else {
                        arg_val.into_struct_value()
                    };
                    let present = builder
                        .build_extract_value(nullable_val, 0, &format!("cb_npod{i}_present"))?
                        .into_int_value();
                    let slot = pod_slots[i].expect("nullable POD slot");
                    let some_bb = self
                        .context
                        .append_basic_block(tramp, &format!("cb_npod{i}_some"));
                    let cont_bb = self
                        .context
                        .append_basic_block(tramp, &format!("cb_npod{i}_cont"));
                    builder.build_conditional_branch(present, some_bb, cont_bb)?;

                    builder.position_at_end(some_bb);
                    let payload = builder.build_extract_value(
                        nullable_val,
                        1,
                        &format!("cb_npod{i}_payload"),
                    )?;
                    if pod_structs[struct_idx].has_bool_field(pod_structs) {
                        let c_ty = self.pod_struct_c_llvm_type(pod_structs, struct_idx);
                        let c_val = self.pod_struct_to_c_value(
                            &builder,
                            (pod_structs, struct_idx),
                            c_ty,
                            payload,
                            &format!("cb_npod{i}"),
                        )?;
                        builder.build_store(slot, c_val)?;
                    } else {
                        builder.build_store(slot, payload)?;
                    }
                    builder.build_unconditional_branch(cont_bb)?;

                    builder.position_at_end(cont_bb);
                    let out_ptr = builder
                        .build_select(
                            present,
                            slot,
                            ptr_type.const_null(),
                            &format!("cb_npod{i}_ptr"),
                        )?
                        .into_pointer_value();
                    call_args.push(out_ptr.into());
                }
                crate::c_abi::CCallbackParamKind::StringView => {
                    let str_ty = self.type_map.basic_type(p.ssa_type)?;
                    let owner = builder
                        .build_load(str_ty, arg_val.into_pointer_value(), &format!("cb_str{i}"))?
                        .into_struct_value();
                    let s_ptr = builder.build_extract_value(owner, 0, &format!("cb_str{i}_ptr"))?;
                    let s_len = builder.build_extract_value(owner, 1, &format!("cb_str{i}_len"))?;
                    call_args.push(s_ptr.into());
                    call_args.push(s_len.into());
                }
                crate::c_abi::CCallbackParamKind::PodStruct(struct_idx) => {
                    let needs_bool_conv = pod_structs[struct_idx].has_bool_field(pod_structs);
                    let val: inkwell::values::BasicValueEnum<'ctx> = if needs_bool_conv {
                        let agg_ty = self.type_map.basic_type(p.ssa_type)?;
                        let internal_val = if p.is_loan {
                            builder.build_load(
                                agg_ty,
                                arg_val.into_pointer_value(),
                                &format!("cb_pod_in{i}"),
                            )?
                        } else {
                            arg_val
                        };
                        let c_ty = self.pod_struct_c_llvm_type(pod_structs, struct_idx);
                        let c_val = self.pod_struct_to_c_value(
                            &builder,
                            (pod_structs, struct_idx),
                            c_ty,
                            internal_val,
                            &format!("cb_pod{i}"),
                        )?;
                        let slot = pod_slots[i].expect("POD bool slot");
                        builder.build_store(slot, c_val)?;
                        slot.into()
                    } else if p.is_loan {
                        arg_val
                    } else {
                        let slot = pod_slots[i].expect("POD by-value slot");
                        builder.build_store(slot, arg_val)?;
                        slot.into()
                    };
                    call_args.push(val.into());
                }
                crate::c_abi::CCallbackParamKind::OpaqueHandle(_) => {
                    let val = builder.build_load(
                        ptr_type,
                        arg_val.into_pointer_value(),
                        &format!("cb_handle{i}"),
                    )?;
                    call_args.push(val.into());
                }
            }
        }
        if let Some(slot) = ret_pod_slot {
            call_args.push(slot.into());
        }
        call_args.push(user_data.into());

        let call = builder.build_indirect_call(c_fn_ty, c_fn_ptr, &call_args, "")?;
        for (c_idx, ty) in scalar_ext_locs {
            let ext = CArgExtension::for_scalar(target, ty);
            if let Some(attr_name) = ext.llvm_attribute_name() {
                let kind = Attribute::get_named_enum_kind_id(attr_name);
                if kind != 0 {
                    call.add_attribute(
                        AttributeLoc::Param(c_idx),
                        self.context.create_enum_attribute(kind, 0),
                    );
                }
            }
        }
        if let Some((struct_idx, ret_ssa_ty)) = cb_sig.ret_pod_struct {
            let slot = ret_pod_slot.expect("ret_pod_slot");
            let internal_ty = self.type_map.basic_type(ret_ssa_ty)?.into_struct_type();
            let ret_val = if pod_structs[struct_idx].has_bool_field(pod_structs) {
                let c_ty = self.pod_struct_c_llvm_type(pod_structs, struct_idx);
                let raw = builder.build_load(c_ty, slot, "cb_ret_pod_raw")?;
                self.pod_struct_from_c_value(
                    &builder,
                    tramp,
                    (pod_structs, struct_idx),
                    internal_ty,
                    raw,
                    "cb_ret_pod",
                )?
            } else {
                let val = builder.build_load(internal_ty, slot, "cb_ret_pod")?;
                if pod_structs[struct_idx].has_char_field(pod_structs) {
                    self.emit_pod_char_checks(
                        &builder,
                        tramp,
                        pod_structs,
                        struct_idx,
                        val,
                        "cb_ret_pod",
                    )?;
                }
                val
            };
            builder.build_return(Some(&ret_val))?;
        } else if let Some(ret) = cb_sig.ret {
            if ret != CScalarType::Bool {
                let ext = CArgExtension::for_scalar(target, ret);
                if let Some(attr_name) = ext.llvm_attribute_name() {
                    let kind = Attribute::get_named_enum_kind_id(attr_name);
                    if kind != 0 {
                        call.add_attribute(
                            AttributeLoc::Return,
                            self.context.create_enum_attribute(kind, 0),
                        );
                    }
                }
            }
            let ret_val = match call.try_as_basic_value() {
                ValueKind::Basic(v) => v,
                ValueKind::Instruction(_) => {
                    return Err(LlvmAdapterError::Build(
                        "C ABI callback trampoline expected scalar return value".to_owned(),
                    ));
                }
            };
            if ret == CScalarType::Bool {
                let norm = builder.build_int_compare(
                    IntPredicate::NE,
                    ret_val.into_int_value(),
                    self.context.i8_type().const_zero(),
                    "cb_ret_bool",
                )?;
                builder.build_return(Some(&norm))?;
            } else {
                if ret == CScalarType::Char {
                    self.emit_char_scalar_check(
                        &builder,
                        tramp,
                        ret_val.into_int_value(),
                        "cb_ret",
                    )?;
                }
                builder.build_return(Some(&ret_val))?;
            }
        } else {
            builder.build_return(None)?;
        }
        Ok(tramp)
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
        let h_is_null = builder.build_is_null(loaded_handle, &format!("{name}_is_null"))?;
        self.runtime.abort_if(
            builder,
            wrapper,
            h_is_null,
            name,
            AbortMessage::Text("null inout handle passed to C ABI parameter"),
        )?;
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
            builder.build_store(out_pod_ptr.expect("out_val"), ret_val)?;
            let status =
                self.lower_inout_string_writebacks(builder, wrapper, inout_string_writebacks)?;
            builder.build_return(Some(&status))?;
        }
        Ok(())
    }
}
