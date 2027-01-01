//! Out-parameter validation and `inout` writeback helpers for C ABI export wrappers.

use inkwell::{
    AddressSpace, IntPredicate,
    builder::Builder,
    module::Linkage,
    types::BasicTypeEnum,
    values::{FunctionValue, IntValue, PointerValue},
};

use crate::{
    c_abi::{COpaqueHandleDef, CPodStructDef, CScalarType},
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
            AbortMessage::Text(
                "null out_ptr passed with non-zero out_cap to C ABI String return",
            ),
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
}
