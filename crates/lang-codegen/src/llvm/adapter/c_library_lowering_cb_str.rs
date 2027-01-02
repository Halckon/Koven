//! String-buffer return lowering for synchronous borrowed C ABI callback trampolines.

use inkwell::{
    AddressSpace, IntPredicate,
    attributes::{Attribute, AttributeLoc},
    builder::Builder,
    types::FunctionType,
    values::{BasicMetadataValueEnum, CallSiteValue, FunctionValue, PointerValue, ValueKind},
};
use lang_frontend::type_checking::MAX_STRING_BYTE_LENGTH;

use crate::{
    c_abi::{CArgExtension, CScalarType, CTarget},
    llvm::runtime::AbortMessage,
    ssa::model::SsaTypeId,
};

use super::super::super::LlvmAdapterError;
use super::super::ModuleLowerer;

impl<'ctx, 'llvm, 'ssa, 'sources> ModuleLowerer<'ctx, 'llvm, 'ssa, 'sources> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn lower_cb_string_return(
        &self,
        builder: &Builder<'ctx>,
        tramp: FunctionValue<'ctx>,
        (c_fn_ty, c_fn_ptr, user_data): (
            FunctionType<'ctx>,
            PointerValue<'ctx>,
            PointerValue<'ctx>,
        ),
        base_args: &[BasicMetadataValueEnum<'ctx>],
        scalar_ext_locs: &[(u32, CScalarType)],
        target: CTarget,
        ret_ssa_ty: SsaTypeId,
        nullable: bool,
        len_slot: PointerValue<'ctx>,
    ) -> Result<(), LlvmAdapterError> {
        let ptr_type = self.context.ptr_type(AddressSpace::default());
        let size_type = self.runtime.size_type();
        let zero_size = size_type.const_zero();
        let i32_type = self.context.i32_type();
        let ok_code = i32_type.const_zero();
        let small_code = i32_type.const_int(1, false);
        let null_code = i32_type.const_int(2, false);
        let string_ty = self.type_map.basic_type(ret_ssa_ty)?.into_struct_type();

        let apply_param_exts = |call: CallSiteValue<'ctx>| {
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
