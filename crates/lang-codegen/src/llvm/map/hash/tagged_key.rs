//! Map helpers compare tags and read only the active payload.

use inkwell::basic_block::BasicBlock;

use super::{
    BasicValueEnum, Builder, Context, FunctionValue, IntPredicate, IntValue, Linkage,
    LlvmAdapterError, LlvmModule, Module, RuntimeAbi, SsaTypeId, StructValue, TypeMap,
    build_key_equal, build_key_hash, fnv_constants, missing_parameter,
};
use crate::llvm::tagged;

pub(super) struct TaggedKey<'a, 'ctx> {
    pub(super) context: &'ctx Context,
    pub(super) llvm: &'a LlvmModule<'ctx>,
    pub(super) types: &'a TypeMap<'ctx>,
    pub(super) runtime: &'a RuntimeAbi<'ctx>,
    pub(super) module: &'a Module,
    pub(super) key_ty: SsaTypeId,
    pub(super) variants: &'a [SsaTypeId],
}

impl<'ctx> TaggedKey<'_, 'ctx> {
    pub(super) fn hash(&self) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let name = format!("koven.map.hash.t{}", self.key_ty.index());
        if let Some(helper) = self.llvm.get_function(&name) {
            return Ok(helper);
        }
        let layout = self.types.tagged_layout(self.key_ty)?;
        let size = self.runtime.size_type();
        let helper = self.llvm.add_function(
            &name,
            size.fn_type(&[layout.value.into()], false),
            Some(Linkage::Internal),
        );
        let builder = self.context.create_builder();
        builder.position_at_end(self.context.append_basic_block(helper, "entry"));
        let owner = helper
            .get_first_param()
            .ok_or_else(missing_parameter)?
            .into_struct_value();
        let tag = tagged::discriminant(&builder, self.types, self.key_ty, owner, "key.tag")?;
        let (basis, prime) = fnv_constants(size);
        let tag_hash = builder.build_int_cast(tag, size, "key.tag.size")?;
        let seeded = builder.build_xor(basis, tag_hash, "key.tag.mixed")?;
        let seeded = builder.build_int_mul(seeded, prime, "key.tag.hash")?;

        let invalid = self.context.append_basic_block(helper, "invalid.tag");
        let cases = self.switch_cases(helper);
        builder.build_switch(tag, invalid, &cases)?;
        builder.position_at_end(invalid);
        builder.build_unreachable()?;

        for (index, (&variant, &(_, block))) in self.variants.iter().zip(&cases).enumerate() {
            builder.position_at_end(block);
            let payload = self.load_payload(&builder, owner, index, variant)?;
            let hash = build_key_hash(
                self.context,
                self.llvm,
                &builder,
                helper,
                self.types,
                self.runtime,
                self.module,
                variant,
                payload,
                "key.payload.hash",
            )?;
            let mixed = builder.build_xor(seeded, hash, "key.mixed")?;
            let hash = builder.build_int_mul(mixed, prime, "key.hash")?;
            builder.build_return(Some(&hash))?;
        }
        Ok(helper)
    }

    pub(super) fn equal(&self) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let name = format!("koven.map.equal.t{}", self.key_ty.index());
        if let Some(helper) = self.llvm.get_function(&name) {
            return Ok(helper);
        }
        let layout = self.types.tagged_layout(self.key_ty)?;
        let boolean = self.context.bool_type();
        let helper = self.llvm.add_function(
            &name,
            boolean.fn_type(&[layout.value.into(), layout.value.into()], false),
            Some(Linkage::Internal),
        );
        let builder = self.context.create_builder();
        builder.position_at_end(self.context.append_basic_block(helper, "entry"));
        let left = helper
            .get_nth_param(0)
            .ok_or_else(missing_parameter)?
            .into_struct_value();
        let right = helper
            .get_nth_param(1)
            .ok_or_else(missing_parameter)?
            .into_struct_value();
        let left_tag =
            tagged::discriminant(&builder, self.types, self.key_ty, left, "key.left.tag")?;
        let right_tag =
            tagged::discriminant(&builder, self.types, self.key_ty, right, "key.right.tag")?;
        let tags_equal =
            builder.build_int_compare(IntPredicate::EQ, left_tag, right_tag, "key.tags.equal")?;
        let dispatch = self.context.append_basic_block(helper, "payload");
        let different = self.context.append_basic_block(helper, "different");
        builder.build_conditional_branch(tags_equal, dispatch, different)?;
        builder.position_at_end(different);
        builder.build_return(Some(&boolean.const_zero()))?;

        builder.position_at_end(dispatch);
        let cases = self.switch_cases(helper);
        builder.build_switch(left_tag, different, &cases)?;
        for (index, (&variant, &(_, block))) in self.variants.iter().zip(&cases).enumerate() {
            builder.position_at_end(block);
            let left = self.load_payload(&builder, left, index, variant)?;
            let right = self.load_payload(&builder, right, index, variant)?;
            let equal = build_key_equal(
                self.context,
                self.llvm,
                &builder,
                helper,
                self.types,
                self.runtime,
                self.module,
                variant,
                left,
                right,
                "key.payload.equal",
            )?;
            builder.build_return(Some(&equal))?;
        }
        Ok(helper)
    }

    fn switch_cases(&self, helper: FunctionValue<'ctx>) -> Vec<(IntValue<'ctx>, BasicBlock<'ctx>)> {
        self.variants
            .iter()
            .enumerate()
            .map(|(index, _)| {
                (
                    self.context.i32_type().const_int(index as u64, false),
                    self.context
                        .append_basic_block(helper, &format!("case{index}")),
                )
            })
            .collect()
    }

    fn load_payload(
        &self,
        builder: &Builder<'ctx>,
        owner: StructValue<'ctx>,
        index: usize,
        variant: SsaTypeId,
    ) -> Result<BasicValueEnum<'ctx>, LlvmAdapterError> {
        let payload = self.types.aggregate_type(variant)?;
        if self
            .types
            .tagged_layout(self.key_ty)?
            .payload_store_size(index)
            == Some(0)
        {
            return Ok(payload.const_zero().into());
        }
        let place = tagged::payload_place(
            builder,
            self.types,
            self.key_ty,
            index,
            owner,
            "key.payload",
        )?;
        Ok(builder.build_load(payload, place, "key.payload.value")?)
    }
}
