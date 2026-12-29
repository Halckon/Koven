//! Guide 03 equality of owners that store their value out of line: `Box<T>`, a nullable
//! handle, and the sequential containers. One helper per concrete type borrows both sides,
//! so nested and recursive layouts call each other instead of expanding in every caller.
use super::{
    BasicValueEnum, Builder, Context, FunctionValue, IntPredicate, IntValue, Linkage,
    LlvmAdapterError, LlvmModule, Module, RuntimeAbi, SsaTypeId, SsaTypeKind, TypeMap,
    build_key_equal, missing_parameter,
};

pub(super) struct OwnedElement<'a, 'ctx> {
    pub(super) context: &'ctx Context,
    pub(super) llvm: &'a LlvmModule<'ctx>,
    pub(super) types: &'a TypeMap<'ctx>,
    pub(super) runtime: &'a RuntimeAbi<'ctx>,
    pub(super) module: &'a Module,
    pub(super) owner_ty: SsaTypeId,
}

impl<'ctx> OwnedElement<'_, 'ctx> {
    /// The `(left, right) -> i1` helper of `owner_ty`, declared before its body so a
    /// recursive layout can refer to it.
    pub(super) fn equal(&self) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let name = format!("koven.value.equal.t{}", self.owner_ty.index());
        if let Some(helper) = self.llvm.get_function(&name) {
            return Ok(helper);
        }
        let owner = self.types.basic_type(self.owner_ty)?;
        let boolean = self.context.bool_type();
        let helper = self.llvm.add_function(
            &name,
            boolean.fn_type(&[owner.into(), owner.into()], false),
            Some(Linkage::Internal),
        );
        let builder = self.context.create_builder();
        builder.position_at_end(self.context.append_basic_block(helper, "entry"));
        let left = helper.get_nth_param(0).ok_or_else(missing_parameter)?;
        let right = helper.get_nth_param(1).ok_or_else(missing_parameter)?;
        if let Some((_, element)) = self.module.sequential_container(self.owner_ty) {
            self.sequence_body(&builder, helper, element, [left, right])?;
        } else if let Some(payload) = self.module.box_payload(self.owner_ty) {
            let equal = if self.module.type_kind(payload) == Some(&SsaTypeKind::Unit) {
                boolean.const_all_ones()
            } else {
                let stored = self.types.value_storage_type(payload)?;
                let load = |owner: BasicValueEnum<'ctx>, name| {
                    builder.build_load(stored, owner.into_pointer_value(), name)
                };
                let left = load(left, "left.payload")?;
                let right = load(right, "right.payload")?;
                self.value_equal(&builder, helper, payload, [left, right])?
            };
            builder.build_return(Some(&equal))?;
        } else if let Some(SsaTypeKind::NullableHandle { inner }) =
            self.module.type_kind(self.owner_ty)
        {
            self.nullable_handle_body(&builder, helper, *inner, [left, right])?;
        } else {
            return Err(LlvmAdapterError::Unsupported(format!(
                "type t{} has no owned element equality",
                self.owner_ty.index()
            )));
        }
        Ok(helper)
    }

    fn value_equal(
        &self,
        builder: &Builder<'ctx>,
        helper: FunctionValue<'ctx>,
        ty: SsaTypeId,
        [left, right]: [BasicValueEnum<'ctx>; 2],
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        build_key_equal(
            self.context,
            self.llvm,
            builder,
            helper,
            self.types,
            self.runtime,
            self.module,
            ty,
            left,
            right,
            "element.equal",
        )
    }

    /// Two absent handles are equal; only two present handles are followed.
    fn nullable_handle_body(
        &self,
        builder: &Builder<'ctx>,
        helper: FunctionValue<'ctx>,
        inner: SsaTypeId,
        owners: [BasicValueEnum<'ctx>; 2],
    ) -> Result<(), LlvmAdapterError> {
        let [left, right] = owners.map(BasicValueEnum::into_pointer_value);
        let left_null = builder.build_is_null(left, "left.null")?;
        let right_null = builder.build_is_null(right, "right.null")?;
        let either = builder.build_or(left_null, right_null, "either.null")?;
        let both = builder.build_and(left_null, right_null, "both.null")?;
        let absent = self.context.append_basic_block(helper, "absent");
        let present = self.context.append_basic_block(helper, "present");
        builder.build_conditional_branch(either, absent, present)?;
        builder.position_at_end(absent);
        builder.build_return(Some(&both))?;
        builder.position_at_end(present);
        let equal = self.value_equal(builder, helper, inner, owners)?;
        builder.build_return(Some(&equal))?;
        Ok(())
    }

    /// Different lengths return before any element is read; otherwise elements are compared
    /// by ascending index up to the first difference.
    fn sequence_body(
        &self,
        builder: &Builder<'ctx>,
        helper: FunctionValue<'ctx>,
        element: SsaTypeId,
        owners: [BasicValueEnum<'ctx>; 2],
    ) -> Result<(), LlvmAdapterError> {
        let layout = self.types.container_layout(self.owner_ty)?;
        let boolean = self.context.bool_type();
        let size = self.runtime.size_type();
        let [left, right] = owners.map(BasicValueEnum::into_struct_value);
        let buffer = |owner, name| {
            builder
                .build_extract_value(owner, 0, name)
                .map(BasicValueEnum::into_pointer_value)
        };
        let left_buffer = buffer(left, "left.buffer")?;
        let right_buffer = buffer(right, "right.buffer")?;
        let length = crate::llvm::container::length(builder, left, size, "left.length")?;
        let other = crate::llvm::container::length(builder, right, size, "right.length")?;
        let same = builder.build_int_compare(IntPredicate::EQ, length, other, "same.length")?;
        let entry = builder.get_insert_block().ok_or_else(missing_parameter)?;
        let check = self.context.append_basic_block(helper, "check");
        let body = self.context.append_basic_block(helper, "body");
        let advance = self.context.append_basic_block(helper, "advance");
        let equal = self.context.append_basic_block(helper, "equal");
        let different = self.context.append_basic_block(helper, "different");
        builder.build_conditional_branch(same, check, different)?;

        builder.position_at_end(check);
        let index = builder.build_phi(size, "index")?;
        index.add_incoming(&[(&size.const_zero(), entry)]);
        let current = index.as_basic_value().into_int_value();
        let remains = builder.build_int_compare(IntPredicate::ULT, current, length, "remains")?;
        builder.build_conditional_branch(remains, body, equal)?;

        builder.position_at_end(body);
        let load = |buffer, name| -> Result<BasicValueEnum<'ctx>, LlvmAdapterError> {
            if layout.stride == 0 {
                return Ok(layout.element.const_zero());
            }
            // SAFETY: the loop guard keeps index below the equal logical lengths, and both
            // buffers were allocated for that many target-derived element strides.
            let slot = unsafe { builder.build_gep(layout.element, buffer, &[current], name)? };
            Ok(builder.build_load(layout.element, slot, name)?)
        };
        let elements = [
            load(left_buffer, "left.element")?,
            load(right_buffer, "right.element")?,
        ];
        let matched = self.value_equal(builder, helper, element, elements)?;
        builder.build_conditional_branch(matched, advance, different)?;

        builder.position_at_end(advance);
        let next = builder.build_int_add(current, size.const_int(1, false), "next")?;
        builder.build_unconditional_branch(check)?;
        index.add_incoming(&[(&next, advance)]);

        builder.position_at_end(equal);
        builder.build_return(Some(&boolean.const_all_ones()))?;
        builder.position_at_end(different);
        builder.build_return(Some(&boolean.const_zero()))?;
        Ok(())
    }
}
