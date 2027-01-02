//! Callback trampoline lowering for synchronous borrowed C ABI callbacks.

use inkwell::{
    AddressSpace, IntPredicate,
    attributes::{Attribute, AttributeLoc},
    module::Linkage,
    types::{BasicMetadataTypeEnum, BasicType, BasicTypeEnum},
    values::{BasicMetadataValueEnum, FunctionValue, PointerValue, ValueKind},
};

use crate::c_abi::{
    CArgExtension, CCallbackNullableRet, CCallbackParamKind, CCallbackSignature, CPodStructDef,
    CScalarType, CTarget,
};

use super::super::super::LlvmAdapterError;
use super::super::ModuleLowerer;
use super::c_scalar_basic_type;

impl<'ctx, 'llvm, 'ssa, 'sources> ModuleLowerer<'ctx, 'llvm, 'ssa, 'sources> {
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
            Vec::with_capacity(cb_sig.params.len() + 2);
        for p in &cb_sig.params {
            match p.kind {
                CCallbackParamKind::Scalar(ty) => {
                    let scalar_ty = c_scalar_basic_type(self.context, ty);
                    if p.is_loan {
                        tramp_params.push(ptr_type.into());
                    } else {
                        tramp_params.push(scalar_ty.into());
                    }
                    c_params.push(scalar_ty.into());
                }
                CCallbackParamKind::NullableScalar(_)
                | CCallbackParamKind::PodStruct(_)
                | CCallbackParamKind::NullablePodStruct(_) => {
                    if p.is_loan {
                        tramp_params.push(ptr_type.into());
                    } else {
                        tramp_params.push(self.type_map.basic_type(p.ssa_type)?.into());
                    }
                    c_params.push(ptr_type.into());
                }
                CCallbackParamKind::StringView
                | CCallbackParamKind::ScalarSliceView(_)
                | CCallbackParamKind::PodStructSliceView(_) => {
                    tramp_params.push(ptr_type.into());
                    c_params.push(ptr_type.into());
                    c_params.push(self.runtime.size_type().into());
                }
                CCallbackParamKind::NullableStringView
                | CCallbackParamKind::NullableScalarSliceView(_)
                | CCallbackParamKind::NullablePodStructSliceView(_) => {
                    tramp_params.push(ptr_type.into());
                    c_params.push(ptr_type.into());
                    c_params.push(self.runtime.size_type().into());
                    c_params.push(self.context.bool_type().into());
                }
                CCallbackParamKind::OpaqueHandle(_)
                | CCallbackParamKind::NullableOpaqueHandle(_) => {
                    tramp_params.push(ptr_type.into());
                    c_params.push(ptr_type.into());
                }
            }
        }
        if cb_sig.ret_string.is_some() {
            c_params.push(ptr_type.into()); // uint8_t *out_ptr
            c_params.push(self.runtime.size_type().into()); // size_t out_cap
            c_params.push(ptr_type.into()); // size_t *out_len
        } else if cb_sig.ret_pod_struct.is_some() || cb_sig.ret_nullable.is_some() {
            c_params.push(ptr_type.into()); // T/S *out_val
        }
        c_params.push(ptr_type.into()); // void *user_data

        let (tramp_fn_ty, c_fn_ty) = if let Some(ret_ssa_ty) = cb_sig.ret_string {
            let ret_basic_ty = self.type_map.basic_type(ret_ssa_ty)?;
            (
                ret_basic_ty.fn_type(&tramp_params, false),
                self.context.i32_type().fn_type(&c_params, false),
            )
        } else if let Some((_, ret_ssa_ty)) = cb_sig.ret_pod_struct {
            let ret_basic_ty = self.type_map.basic_type(ret_ssa_ty)?;
            (
                ret_basic_ty.fn_type(&tramp_params, false),
                self.context.void_type().fn_type(&c_params, false),
            )
        } else if let Some((_, ret_ssa_ty)) = cb_sig.ret_nullable {
            let ret_basic_ty = self.type_map.basic_type(ret_ssa_ty)?;
            (
                ret_basic_ty.fn_type(&tramp_params, false),
                self.context.i8_type().fn_type(&c_params, false),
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

        // Allocate all entry stack slots before branching.
        let mut pod_slots: Vec<Option<PointerValue<'ctx>>> =
            Vec::with_capacity(cb_sig.params.len());
        for (i, p) in cb_sig.params.iter().enumerate() {
            match p.kind {
                CCallbackParamKind::NullableScalar(ty) => {
                    let slot_ty = if ty == CScalarType::Bool {
                        self.context.i8_type().into()
                    } else {
                        c_scalar_basic_type(self.context, ty)
                    };
                    pod_slots.push(Some(
                        builder.build_alloca(slot_ty, &format!("cb_null_scalar_slot{i}"))?,
                    ));
                }
                CCallbackParamKind::NullablePodStruct(struct_idx) => {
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
                CCallbackParamKind::PodStruct(struct_idx) => {
                    if pod_structs[struct_idx].has_bool_field(pod_structs) {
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
        let ret_nullable_slot = if let Some((kind, _)) = cb_sig.ret_nullable {
            let slot_ty: BasicTypeEnum<'ctx> = match kind {
                CCallbackNullableRet::Scalar(CScalarType::Bool) => self.context.i8_type().into(),
                CCallbackNullableRet::Scalar(ty) => c_scalar_basic_type(self.context, ty),
                CCallbackNullableRet::PodStruct(struct_idx) => {
                    if pod_structs[struct_idx].has_bool_field(pod_structs) {
                        self.pod_struct_c_llvm_type(pod_structs, struct_idx).into()
                    } else {
                        self.pod_struct_llvm_type(pod_structs, struct_idx).into()
                    }
                }
            };
            Some(builder.build_alloca(slot_ty, "cb_ret_null_slot")?)
        } else {
            None
        };
        let ret_string_len_slot = if cb_sig.ret_string.is_some() {
            Some(builder.build_alloca(self.runtime.size_type(), "cb_ret_str_len_slot")?)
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
            Vec::with_capacity(cb_sig.params.len() + 3);
        let mut scalar_ext_locs: Vec<(u32, CScalarType)> = Vec::new();
        for (i, p) in cb_sig.params.iter().enumerate() {
            let arg_val = tramp
                .get_nth_param((i + 1) as u32)
                .expect("trampoline param");
            let c_idx = call_args.len() as u32;
            match p.kind {
                CCallbackParamKind::Scalar(ty) => {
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
                CCallbackParamKind::NullableScalar(ty) => {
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
                CCallbackParamKind::NullablePodStruct(struct_idx) => {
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
                CCallbackParamKind::StringView
                | CCallbackParamKind::ScalarSliceView(_)
                | CCallbackParamKind::PodStructSliceView(_) => {
                    let agg_ty = self.type_map.basic_type(p.ssa_type)?;
                    let view = builder
                        .build_load(agg_ty, arg_val.into_pointer_value(), &format!("cb_view{i}"))?
                        .into_struct_value();
                    let s_ptr = builder.build_extract_value(view, 0, &format!("cb_view{i}_ptr"))?;
                    let s_len = builder.build_extract_value(view, 1, &format!("cb_view{i}_len"))?;
                    call_args.push(s_ptr.into());
                    call_args.push(s_len.into());
                }
                CCallbackParamKind::NullableStringView
                | CCallbackParamKind::NullableScalarSliceView(_)
                | CCallbackParamKind::NullablePodStructSliceView(_) => {
                    let agg_ty = self.type_map.basic_type(p.ssa_type)?;
                    let view = builder
                        .build_load(
                            agg_ty,
                            arg_val.into_pointer_value(),
                            &format!("cb_opt_view{i}"),
                        )?
                        .into_struct_value();
                    let s_ptr = builder
                        .build_extract_value(view, 0, &format!("cb_opt_view{i}_ptr"))?
                        .into_pointer_value();
                    let s_len =
                        builder.build_extract_value(view, 1, &format!("cb_opt_view{i}_len"))?;
                    let is_not_null =
                        builder.build_is_not_null(s_ptr, &format!("cb_opt_view{i}_present"))?;
                    call_args.push(s_ptr.into());
                    call_args.push(s_len.into());
                    scalar_ext_locs.push((c_idx + 2, CScalarType::Bool));
                    call_args.push(is_not_null.into());
                }
                CCallbackParamKind::PodStruct(struct_idx) => {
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
                CCallbackParamKind::OpaqueHandle(_)
                | CCallbackParamKind::NullableOpaqueHandle(_) => {
                    let val = builder.build_load(
                        ptr_type,
                        arg_val.into_pointer_value(),
                        &format!("cb_handle{i}"),
                    )?;
                    call_args.push(val.into());
                }
            }
        }
        let scalar_ext_locs_copy = scalar_ext_locs.clone();
        if let Some(ret_ssa_ty) = cb_sig.ret_string {
            let len_slot = ret_string_len_slot.expect("ret_string_len_slot");
            self.lower_cb_string_return(
                &builder,
                tramp,
                (c_fn_ty, c_fn_ptr, user_data),
                &call_args,
                &scalar_ext_locs_copy,
                target,
                ret_ssa_ty,
                cb_sig.ret_string_nullable,
                len_slot,
            )?;
            return Ok(tramp);
        }
        if let Some(slot) = ret_pod_slot.or(ret_nullable_slot) {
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
        } else if let Some((kind, ret_ssa_ty)) = cb_sig.ret_nullable {
            let slot = ret_nullable_slot.expect("ret_nullable_slot");
            let nullable_ty = self.type_map.basic_type(ret_ssa_ty)?.into_struct_type();
            let payload_ty = nullable_ty
                .get_field_type_at_index(1)
                .ok_or_else(|| LlvmAdapterError::Build("missing InlineNullable payload".into()))?;
            let present_raw = match call.try_as_basic_value() {
                ValueKind::Basic(v) => v.into_int_value(),
                ValueKind::Instruction(_) => {
                    return Err(LlvmAdapterError::Build(
                        "C ABI nullable callback trampoline expected bool return value".to_owned(),
                    ));
                }
            };
            let present = builder.build_int_compare(
                IntPredicate::NE,
                present_raw,
                self.context.i8_type().const_zero(),
                "cb_ret_null_present",
            )?;
            let some_bb = self.context.append_basic_block(tramp, "cb_ret_null_some");
            let none_bb = self.context.append_basic_block(tramp, "cb_ret_null_none");
            builder.build_conditional_branch(present, some_bb, none_bb)?;

            builder.position_at_end(none_bb);
            let null_val = nullable_ty.const_zero();
            builder.build_return(Some(&null_val))?;

            builder.position_at_end(some_bb);
            let payload: inkwell::values::BasicValueEnum<'ctx> = match kind {
                CCallbackNullableRet::Scalar(CScalarType::Bool) => {
                    let raw_byte = builder
                        .build_load(self.context.i8_type(), slot, "cb_ret_null_bool_raw")?
                        .into_int_value();
                    builder
                        .build_int_compare(
                            IntPredicate::NE,
                            raw_byte,
                            self.context.i8_type().const_zero(),
                            "cb_ret_null_bool",
                        )?
                        .into()
                }
                CCallbackNullableRet::Scalar(ty) => {
                    let val = builder.build_load(
                        c_scalar_basic_type(self.context, ty),
                        slot,
                        "cb_ret_null_val",
                    )?;
                    if ty == CScalarType::Char {
                        self.emit_char_scalar_check(
                            &builder,
                            tramp,
                            val.into_int_value(),
                            "cb_ret_null",
                        )?;
                    }
                    val
                }
                CCallbackNullableRet::PodStruct(struct_idx) => {
                    if pod_structs[struct_idx].has_bool_field(pod_structs) {
                        let c_ty = self.pod_struct_c_llvm_type(pod_structs, struct_idx);
                        let raw = builder.build_load(c_ty, slot, "cb_ret_null_pod_raw")?;
                        self.pod_struct_from_c_value(
                            &builder,
                            tramp,
                            (pod_structs, struct_idx),
                            payload_ty.into_struct_type(),
                            raw,
                            "cb_ret_null_pod",
                        )?
                    } else {
                        let val = builder.build_load(payload_ty, slot, "cb_ret_null_pod")?;
                        if pod_structs[struct_idx].has_char_field(pod_structs) {
                            self.emit_pod_char_checks(
                                &builder,
                                tramp,
                                pod_structs,
                                struct_idx,
                                val,
                                "cb_ret_null_pod",
                            )?;
                        }
                        val
                    }
                }
            };
            let with_tag = builder.build_insert_value(
                nullable_ty.get_undef(),
                self.context.bool_type().const_all_ones(),
                0,
                "cb_ret_null_tag",
            )?;
            let some_val = builder
                .build_insert_value(with_tag, payload, 1, "cb_ret_null_some_val")?
                .into_struct_value();
            builder.build_return(Some(&some_val))?;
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

    #[allow(clippy::too_many_arguments)]
    fn lower_cb_string_return(
        &self,
        builder: &inkwell::builder::Builder<'ctx>,
        tramp: FunctionValue<'ctx>,
        (c_fn_ty, c_fn_ptr, user_data): (
            inkwell::types::FunctionType<'ctx>,
            PointerValue<'ctx>,
            PointerValue<'ctx>,
        ),
        base_args: &[BasicMetadataValueEnum<'ctx>],
        scalar_ext_locs: &[(u32, CScalarType)],
        target: CTarget,
        ret_ssa_ty: crate::ssa::model::SsaTypeId,
        nullable: bool,
        len_slot: PointerValue<'ctx>,
    ) -> Result<(), LlvmAdapterError> {
        use crate::llvm::runtime::AbortMessage;
        use lang_frontend::type_checking::MAX_STRING_BYTE_LENGTH;

        let ptr_type = self.context.ptr_type(AddressSpace::default());
        let size_type = self.runtime.size_type();
        let zero_size = size_type.const_zero();
        let i32_type = self.context.i32_type();
        let ok_code = i32_type.const_zero();
        let small_code = i32_type.const_int(1, false);
        let null_code = i32_type.const_int(2, false);
        let string_ty = self.type_map.basic_type(ret_ssa_ty)?.into_struct_type();

        let apply_param_exts = |call: inkwell::values::CallSiteValue<'ctx>| {
            for &(c_idx, ty) in scalar_ext_locs {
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
        };

        // Stage 1: probe required length with (NULL, 0, &len_slot).
        builder.build_store(len_slot, zero_size)?;
        let mut probe_args = base_args.to_vec();
        probe_args.push(ptr_type.const_null().into());
        probe_args.push(zero_size.into());
        probe_args.push(len_slot.into());
        probe_args.push(user_data.into());
        let probe_call =
            builder.build_indirect_call(c_fn_ty, c_fn_ptr, &probe_args, "cb_str_probe")?;
        apply_param_exts(probe_call);
        let status1 = match probe_call.try_as_basic_value() {
            ValueKind::Basic(v) => v.into_int_value(),
            ValueKind::Instruction(_) => {
                return Err(LlvmAdapterError::Build(
                    "C ABI String callback trampoline expected int32 status".to_owned(),
                ));
            }
        };
        if nullable {
            let is_null1 =
                builder.build_int_compare(IntPredicate::EQ, status1, null_code, "cb_str_null1")?;
            let null_bb = self.context.append_basic_block(tramp, "cb_str_null");
            let present_bb = self.context.append_basic_block(tramp, "cb_str_present");
            builder.build_conditional_branch(is_null1, null_bb, present_bb)?;
            builder.position_at_end(null_bb);
            let null_val = string_ty.const_zero();
            builder.build_return(Some(&null_val))?;
            builder.position_at_end(present_bb);
        }
        let len1 = builder
            .build_load(size_type, len_slot, "cb_str_len1")?
            .into_int_value();
        let too_long = builder.build_int_compare(
            IntPredicate::UGT,
            len1,
            size_type.const_int(MAX_STRING_BYTE_LENGTH, false),
            "cb_str_too_long",
        )?;
        self.runtime.abort_if(
            builder,
            tramp,
            too_long,
            "cb_str_len",
            AbortMessage::Text(
                "byte length exceeds maximum Koven String length in callback return",
            ),
        )?;

        let is_ok1 = builder.build_int_compare(IntPredicate::EQ, status1, ok_code, "cb_str_ok1")?;
        let is_small1 =
            builder.build_int_compare(IntPredicate::EQ, status1, small_code, "cb_str_small1")?;
        let empty_bb = self.context.append_basic_block(tramp, "cb_str_empty");
        let check_small_bb = self.context.append_basic_block(tramp, "cb_str_check_small");
        let alloc_bb = self.context.append_basic_block(tramp, "cb_str_alloc");
        let bad_status_bb = self.context.append_basic_block(tramp, "cb_str_bad_status");
        builder.build_conditional_branch(is_ok1, empty_bb, check_small_bb)?;

        builder.position_at_end(empty_bb);
        let nonzero_on_ok =
            builder.build_int_compare(IntPredicate::NE, len1, zero_size, "cb_str_nz_on_ok")?;
        self.runtime.abort_if(
            builder,
            tramp,
            nonzero_on_ok,
            "cb_str_probe_ok",
            AbortMessage::Text("C ABI String callback returned 0 with non-zero out_len for cap=0"),
        )?;
        let empty_owner = crate::llvm::string::build_owner(
            builder,
            string_ty,
            self.runtime.empty_string_bytes()?,
            zero_size,
            zero_size,
            "cb_str_empty_owner",
        )?;
        builder.build_return(Some(&empty_owner))?;

        builder.position_at_end(check_small_bb);
        builder.build_conditional_branch(is_small1, alloc_bb, bad_status_bb)?;

        builder.position_at_end(bad_status_bb);
        self.runtime.abort_if(
            builder,
            tramp,
            self.context.bool_type().const_all_ones(),
            "cb_str_status",
            AbortMessage::Text("invalid status code returned from C ABI String callback"),
        )?;
        builder.build_unreachable()?;

        // Stage 2: allocate exact buffer, call again, validate status/len/UTF-8.
        builder.position_at_end(alloc_bb);
        let zero_on_small =
            builder.build_int_compare(IntPredicate::EQ, len1, zero_size, "cb_str_zero_on_small")?;
        self.runtime.abort_if(
            builder,
            tramp,
            zero_on_small,
            "cb_str_probe_small",
            AbortMessage::Text("C ABI String callback returned 1 with zero out_len for cap=0"),
        )?;
        let buf = self
            .runtime
            .allocate_string_bytes(builder, tramp, len1, "cb_str_buf")?;
        let mut fill_args = base_args.to_vec();
        fill_args.push(buf.into());
        fill_args.push(len1.into());
        fill_args.push(len_slot.into());
        fill_args.push(user_data.into());
        let fill_call =
            builder.build_indirect_call(c_fn_ty, c_fn_ptr, &fill_args, "cb_str_fill")?;
        apply_param_exts(fill_call);
        let status2 = match fill_call.try_as_basic_value() {
            ValueKind::Basic(v) => v.into_int_value(),
            ValueKind::Instruction(_) => {
                return Err(LlvmAdapterError::Build(
                    "C ABI String callback trampoline expected int32 status".to_owned(),
                ));
            }
        };
        let len2 = builder
            .build_load(size_type, len_slot, "cb_str_len2")?
            .into_int_value();
        let bad_status2 =
            builder.build_int_compare(IntPredicate::NE, status2, ok_code, "cb_str_bad_status2")?;
        let bad_len2 =
            builder.build_int_compare(IntPredicate::NE, len2, len1, "cb_str_bad_len2")?;
        let bad_fill = builder.build_or(bad_status2, bad_len2, "cb_str_bad_fill")?;
        self.runtime.abort_if(
            builder,
            tramp,
            bad_fill,
            "cb_str_fill_err",
            AbortMessage::Text("C ABI String callback failed or changed length on second call"),
        )?;

        let utf8_scanner =
            crate::llvm::utf8::define_error_offset(self.context, self.llvm, size_type)?;
        let err_offset = match builder
            .build_call(utf8_scanner, &[buf.into(), len1.into()], "cb_str_utf8_off")?
            .try_as_basic_value()
        {
            ValueKind::Basic(v) => v.into_int_value(),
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
            "cb_str_invalid_utf8",
        )?;
        self.runtime.abort_if(
            builder,
            tramp,
            invalid_utf8,
            "cb_str_utf8",
            AbortMessage::Text("invalid UTF-8 returned from C ABI String callback"),
        )?;
        let owner =
            crate::llvm::string::build_owner(builder, string_ty, buf, len1, len1, "cb_str_owner")?;
        builder.build_return(Some(&owner))?;
        Ok(())
    }
}
