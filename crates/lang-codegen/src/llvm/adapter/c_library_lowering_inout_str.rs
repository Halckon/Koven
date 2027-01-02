//! In-out `String` buffer parameter preparation and write-back helpers for C ABI export wrappers.

use inkwell::{
    IntPredicate,
    builder::Builder,
    values::{BasicMetadataValueEnum, FunctionValue, IntValue, PointerValue, ValueKind},
};
use lang_frontend::type_checking::MAX_STRING_BYTE_LENGTH;

use crate::{c_abi::CParamPlan, llvm::runtime::AbortMessage, ssa::model::SsaTypeId};

use super::super::super::LlvmAdapterError;
use super::super::ModuleLowerer;

impl<'ctx, 'llvm, 'ssa, 'sources> ModuleLowerer<'ctx, 'llvm, 'ssa, 'sources> {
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
            SsaTypeId,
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
