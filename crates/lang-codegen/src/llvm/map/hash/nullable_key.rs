//! Bounded nullable Int keys: absence is independent of inactive payload and slot state.
use super::{
    BasicValueEnum, Context, FunctionValue, IntPredicate, Linkage, LlvmAdapterError, LlvmModule,
    Module, RuntimeAbi, SsaTypeId, TypeMap, build_key_equal, build_key_hash, missing_parameter,
};

pub(super) struct NullableKey<'a, 'ctx> {
    pub(super) context: &'ctx Context,
    pub(super) llvm: &'a LlvmModule<'ctx>,
    pub(super) types: &'a TypeMap<'ctx>,
    pub(super) runtime: &'a RuntimeAbi<'ctx>,
    pub(super) module: &'a Module,
    pub(super) key_ty: SsaTypeId,
    pub(super) inner: SsaTypeId,
}

impl<'ctx> NullableKey<'_, 'ctx> {
    pub(super) fn hash(&self) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let name = format!("koven.map.hash.t{}", self.key_ty.index());
        if let Some(helper) = self.llvm.get_function(&name) {
            return Ok(helper);
        }
        let key = self.types.basic_type(self.key_ty)?;
        let size = self.runtime.size_type();
        let helper = self.llvm.add_function(
            &name,
            size.fn_type(&[key.into()], false),
            Some(Linkage::Internal),
        );
        let builder = self.context.create_builder();
        builder.position_at_end(self.context.append_basic_block(helper, "entry"));
        let owner = helper
            .get_first_param()
            .ok_or_else(missing_parameter)?
            .into_struct_value();
        let present = builder
            .build_extract_value(owner, 0, "present")?
            .into_int_value();
        let absent = self.context.append_basic_block(helper, "absent");
        let payload = self.context.append_basic_block(helper, "payload");
        builder.build_conditional_branch(present, payload, absent)?;
        builder.position_at_end(absent);
        builder.build_return(Some(&size.const_zero()))?;
        builder.position_at_end(payload);
        let value = builder.build_extract_value(owner, 1, "key.payload")?;
        let hash = build_key_hash(
            self.context,
            self.llvm,
            &builder,
            helper,
            self.types,
            self.runtime,
            self.module,
            self.inner,
            value,
            "payload.hash",
        )?;
        let hash = builder.build_xor(hash, size.const_int(1, false), "present.hash")?;
        builder.build_return(Some(&hash))?;
        Ok(helper)
    }

    pub(super) fn equal(&self) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let name = format!("koven.map.equal.t{}", self.key_ty.index());
        if let Some(helper) = self.llvm.get_function(&name) {
            return Ok(helper);
        }
        let key = self.types.basic_type(self.key_ty)?;
        let boolean = self.context.bool_type();
        let helper = self.llvm.add_function(
            &name,
            boolean.fn_type(&[key.into(), key.into()], false),
            Some(Linkage::Internal),
        );
        let builder = self.context.create_builder();
        builder.position_at_end(self.context.append_basic_block(helper, "entry"));
        let extract = |index| helper.get_nth_param(index).ok_or_else(missing_parameter);
        let left = extract(0)?.into_struct_value();
        let right = extract(1)?.into_struct_value();
        let l = builder
            .build_extract_value(left, 0, "left.present")?
            .into_int_value();
        let r = builder
            .build_extract_value(right, 0, "right.present")?
            .into_int_value();
        let same = builder.build_int_compare(IntPredicate::EQ, l, r, "same.presence")?;
        let matched = self.context.append_basic_block(helper, "matched");
        let different = self.context.append_basic_block(helper, "different");
        let absent = self.context.append_basic_block(helper, "absent");
        let payload = self.context.append_basic_block(helper, "payload");
        builder.build_conditional_branch(same, matched, different)?;
        builder.position_at_end(different);
        builder.build_return(Some(&boolean.const_zero()))?;
        builder.position_at_end(matched);
        builder.build_conditional_branch(l, payload, absent)?;
        builder.position_at_end(absent);
        builder.build_return(Some(&boolean.const_all_ones()))?;
        builder.position_at_end(payload);
        let left: BasicValueEnum<'ctx> = builder.build_extract_value(left, 1, "left.payload")?;
        let right = builder.build_extract_value(right, 1, "right.payload")?;
        let equal = build_key_equal(
            self.context,
            self.llvm,
            &builder,
            helper,
            self.types,
            self.runtime,
            self.module,
            self.inner,
            left,
            right,
            "payload.equal",
        )?;
        builder.build_return(Some(&equal))?;
        Ok(helper)
    }
}
