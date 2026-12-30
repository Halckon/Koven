//! Map hash, and the value equality shared by Map keys and `==`. Struct helpers are shared by concrete SSA type so repeated
//! inline fields do not cause repeated expansions in callers or in nested helpers.
use super::*;
use crate::llvm::adapter::integer_range;
use inkwell::{FloatPredicate, module::Linkage, values::ValueKind};

mod tagged_key;
use tagged_key::TaggedKey;
mod nullable_key;
use nullable_key::NullableKey;
mod owned_element;
use owned_element::OwnedElement;

/// 计算键的哈希值（返回 size_t IntValue）。
#[allow(clippy::too_many_arguments)]
pub(super) fn build_key_hash<'ctx>(
    context: &'ctx Context,
    llvm: &LlvmModule<'ctx>,
    builder: &Builder<'ctx>,
    function: FunctionValue<'ctx>,
    types: &TypeMap<'ctx>,
    runtime: &RuntimeAbi<'ctx>,
    module: &Module,
    key_ty: SsaTypeId,
    key: BasicValueEnum<'ctx>,
    name: &str,
) -> Result<IntValue<'ctx>, LlvmAdapterError> {
    if let Some((inner, niche)) = module.nullable_map_key_payload(key_ty) {
        let helper = NullableKey {
            context,
            llvm,
            types,
            runtime,
            module,
            key_ty,
            inner,
            niche,
        }
        .hash()?;
        return call_key_helper(builder, helper, &[key.into()], name);
    }
    match module.type_kind(key_ty) {
        // Unit 只有一个值：没有可读取的位，哈希固定、恒等。
        Some(SsaTypeKind::Unit) => Ok(runtime.size_type().const_zero()),
        Some(SsaTypeKind::Integer { bits: 64, .. }) => {
            // MurmurHash3's fmix64 mixes all key bits before masking the bucket index.
            let ty = context.i64_type();
            let shift = ty.const_int(33, false);
            let mut hash = key.into_int_value();
            for multiplier in [0xff51_afd7_ed55_8ccd, 0xc4ce_b9fe_1a85_ec53] {
                let high = builder.build_right_shift(hash, shift, false, "key.high")?;
                let mixed = builder.build_xor(hash, high, "key.mixed")?;
                hash = builder.build_int_mul(mixed, ty.const_int(multiplier, false), "key.mul")?;
            }
            let high = builder.build_right_shift(hash, shift, false, "key.high")?;
            let hash = builder.build_xor(hash, high, "key.hash")?;
            Ok(builder.build_int_cast(hash, runtime.size_type(), name)?)
        }
        Some(SsaTypeKind::Integer { .. }) => {
            let int_val = key.into_int_value();
            let size_int = builder.build_int_cast(
                int_val,
                runtime.size_type(),
                &format!("{name}.cast_int"),
            )?;
            let multiplier = runtime.size_type().const_int(2654435761, false);
            let mul = builder.build_int_mul(size_int, multiplier, &format!("{name}.mul"))?;
            let shift = runtime.size_type().const_int(16, false);
            let shr = builder.build_right_shift(mul, shift, false, &format!("{name}.shr"))?;
            Ok(builder.build_xor(mul, shr, &format!("{name}.hash"))?)
        }
        Some(SsaTypeKind::Boolean) => {
            let bool_val = key.into_int_value();
            Ok(builder.build_int_z_extend(
                bool_val,
                runtime.size_type(),
                &format!("{name}.bool_hash"),
            )?)
        }
        Some(SsaTypeKind::Char) => {
            let char_val = key.into_int_value();
            let size_int = builder.build_int_cast(
                char_val,
                runtime.size_type(),
                &format!("{name}.char_cast"),
            )?;
            let multiplier = runtime.size_type().const_int(2654435761, false);
            Ok(builder.build_int_mul(size_int, multiplier, &format!("{name}.char_hash"))?)
        }
        Some(SsaTypeKind::TaggedUnion { variants, .. }) => {
            let helper = TaggedKey {
                context,
                llvm,
                types,
                runtime,
                module,
                key_ty,
                variants,
            }
            .hash()?;
            call_key_helper(builder, helper, &[key.into()], name)
        }
        Some(SsaTypeKind::Aggregate { fields, .. }) => {
            let aggregate = key.into_struct_value();
            let function_name = format!("koven.map.hash.t{}", key_ty.index());
            let size = runtime.size_type();
            let helper = if let Some(existing) = llvm.get_function(&function_name) {
                existing
            } else {
                let helper = llvm.add_function(
                    &function_name,
                    size.fn_type(&[aggregate.get_type().into()], false),
                    Some(Linkage::Internal),
                );
                let field_builder = context.create_builder();
                field_builder.position_at_end(context.append_basic_block(helper, "entry"));
                let aggregate = helper.get_first_param().ok_or_else(missing_parameter)?;
                let (basis, prime) = fnv_constants(size);
                let mut hash = basis;
                for (index, &field_ty) in fields.iter().enumerate() {
                    let field = field_builder.build_extract_value(
                        aggregate.into_struct_value(),
                        index as u32,
                        "key.field",
                    )?;
                    let field_hash = build_key_hash(
                        context,
                        llvm,
                        &field_builder,
                        helper,
                        types,
                        runtime,
                        module,
                        field_ty,
                        field,
                        "field",
                    )?;
                    let mixed = field_builder.build_xor(hash, field_hash, "key.field.mixed")?;
                    hash = field_builder.build_int_mul(mixed, prime, "key.field.hash")?;
                }
                if module.integer_range_endpoint(key_ty).is_some() {
                    // Empty ranges form one sequence regardless of their stored bounds.
                    let empty = field_builder
                        .build_extract_value(aggregate.into_struct_value(), 2, "key.range.empty")?
                        .into_int_value();
                    hash = field_builder
                        .build_select(empty, size.const_zero(), hash, "key.range.hash")?
                        .into_int_value();
                }
                field_builder.build_return(Some(&hash))?;
                helper
            };
            call_key_helper(builder, helper, &[key.into()], name)
        }
        Some(SsaTypeKind::StringOwner) => {
            // String: FNV-1a 哈希
            let str_struct = key.into_struct_value();
            let bytes_ptr = builder
                .build_extract_value(str_struct, 0, "str_ptr")?
                .into_pointer_value();
            let length = builder
                .build_extract_value(str_struct, 1, "str_len")?
                .into_int_value();

            let preheader = builder.get_insert_block().unwrap();
            let loop_check = context.append_basic_block(function, &format!("{name}.fnv_check"));
            let loop_body = context.append_basic_block(function, &format!("{name}.fnv_body"));
            let done = context.append_basic_block(function, &format!("{name}.fnv_done"));

            let (basis_val, prime) = fnv_constants(runtime.size_type());
            builder.build_unconditional_branch(loop_check)?;

            builder.position_at_end(loop_check);
            let idx_phi = builder.build_phi(runtime.size_type(), "fnv.idx")?;
            idx_phi.add_incoming(&[(&runtime.size_type().const_zero(), preheader)]);
            let hash_phi = builder.build_phi(runtime.size_type(), "fnv.hash")?;
            hash_phi.add_incoming(&[(&basis_val, preheader)]);

            let current_idx = idx_phi.as_basic_value().into_int_value();
            let current_hash = hash_phi.as_basic_value().into_int_value();

            let finished = builder.build_int_compare(
                IntPredicate::UGE,
                current_idx,
                length,
                "fnv.finished",
            )?;
            builder.build_conditional_branch(finished, done, loop_body)?;

            builder.position_at_end(loop_body);
            // SAFETY: the UTF-8 byte index is checked against length and uses an i8 layout.
            let byte_ptr = unsafe {
                builder.build_gep(context.i8_type(), bytes_ptr, &[current_idx], "byte_ptr")?
            };
            let byte_val = builder
                .build_load(context.i8_type(), byte_ptr, "byte")?
                .into_int_value();
            let byte_extended =
                builder.build_int_z_extend(byte_val, runtime.size_type(), "byte_ext")?;
            let xored = builder.build_xor(current_hash, byte_extended, "xored")?;
            let next_hash = builder.build_int_mul(xored, prime, "next_hash")?;
            let next_idx = builder.build_int_add(
                current_idx,
                runtime.size_type().const_int(1, false),
                "next_idx",
            )?;
            let loop_body_bb = builder.get_insert_block().unwrap();
            builder.build_unconditional_branch(loop_check)?;
            idx_phi.add_incoming(&[(&next_idx, loop_body_bb)]);
            hash_phi.add_incoming(&[(&next_hash, loop_body_bb)]);

            builder.position_at_end(done);
            Ok(current_hash)
        }
        _ => Err(LlvmAdapterError::Unsupported(format!(
            "不支持的 Map 键哈希类型: {key_ty:?}"
        ))),
    }
}

fn fnv_constants(size: IntType<'_>) -> (IntValue<'_>, IntValue<'_>) {
    let (basis, prime) = if size.get_bit_width() >= 64 {
        (14695981039346656037, 1099511628211)
    } else {
        (2166136261, 16777619)
    };
    (size.const_int(basis, false), size.const_int(prime, false))
}

/// 按 Guide 03 比较同一类型的两个值（返回 i1 Boolean IntValue）。Map 键与 `==` 共用；
/// 浮点、`Box<T>` 与顺序容器不能作键，只由 `==` 到达。只读取两侧，不取得所有权。
#[allow(clippy::too_many_arguments)]
pub(in crate::llvm) fn build_key_equal<'ctx>(
    context: &'ctx Context,
    llvm: &LlvmModule<'ctx>,
    builder: &Builder<'ctx>,
    function: FunctionValue<'ctx>,
    types: &TypeMap<'ctx>,
    runtime: &RuntimeAbi<'ctx>,
    module: &Module,
    key_ty: SsaTypeId,
    left: BasicValueEnum<'ctx>,
    right: BasicValueEnum<'ctx>,
    name: &str,
) -> Result<IntValue<'ctx>, LlvmAdapterError> {
    if let Some((inner, niche)) = module.nullable_map_key_payload(key_ty) {
        let helper = NullableKey {
            context,
            llvm,
            types,
            runtime,
            module,
            key_ty,
            inner,
            niche,
        }
        .equal()?;
        return call_key_helper(builder, helper, &[left.into(), right.into()], name);
    }
    match module.type_kind(key_ty) {
        Some(SsaTypeKind::Unit) => Ok(context.bool_type().const_all_ones()),
        Some(SsaTypeKind::Integer { .. } | SsaTypeKind::Boolean | SsaTypeKind::Char) => {
            let left_int = left.into_int_value();
            let right_int = right.into_int_value();
            Ok(builder.build_int_compare(
                IntPredicate::EQ,
                left_int,
                right_int,
                &format!("{name}.eq"),
            )?)
        }
        Some(SsaTypeKind::Float32 | SsaTypeKind::Float64) => Ok(builder.build_float_compare(
            FloatPredicate::OEQ,
            left.into_float_value(),
            right.into_float_value(),
            &format!("{name}.eq"),
        )?),
        Some(
            SsaTypeKind::NullableHandle { .. }
            | SsaTypeKind::HeapOwner { boxed: true, .. }
            | SsaTypeKind::SequentialContainer { .. },
        ) => {
            let helper = OwnedElement {
                context,
                llvm,
                types,
                runtime,
                module,
                owner_ty: key_ty,
            }
            .equal()?;
            call_key_helper(builder, helper, &[left.into(), right.into()], name)
        }
        Some(SsaTypeKind::Aggregate { .. }) if module.integer_range_endpoint(key_ty).is_some() => {
            let left = integer_range::fields(builder, left.into_struct_value(), "key.left")?;
            let right = integer_range::fields(builder, right.into_struct_value(), "key.right")?;
            integer_range::equal(builder, left, right, name)
        }
        Some(SsaTypeKind::TaggedUnion { variants, .. }) => {
            let helper = TaggedKey {
                context,
                llvm,
                types,
                runtime,
                module,
                key_ty,
                variants,
            }
            .equal()?;
            call_key_helper(builder, helper, &[left.into(), right.into()], name)
        }
        Some(SsaTypeKind::Aggregate { fields, .. }) => {
            let aggregate_type = left.into_struct_value().get_type();
            let function_name = format!("koven.map.equal.t{}", key_ty.index());
            let boolean = context.bool_type();
            let helper = if let Some(existing) = llvm.get_function(&function_name) {
                existing
            } else {
                let helper = llvm.add_function(
                    &function_name,
                    boolean.fn_type(&[aggregate_type.into(), aggregate_type.into()], false),
                    Some(Linkage::Internal),
                );
                let field_builder = context.create_builder();
                field_builder.position_at_end(context.append_basic_block(helper, "entry"));
                let l = helper
                    .get_nth_param(0)
                    .ok_or_else(missing_parameter)?
                    .into_struct_value();
                let r = helper
                    .get_nth_param(1)
                    .ok_or_else(missing_parameter)?
                    .into_struct_value();
                let mut equal = boolean.const_all_ones();
                for (index, &field_ty) in fields.iter().enumerate() {
                    let left_field =
                        field_builder.build_extract_value(l, index as u32, "key.left.field")?;
                    let right_field =
                        field_builder.build_extract_value(r, index as u32, "key.right.field")?;
                    let same = build_key_equal(
                        context,
                        llvm,
                        &field_builder,
                        helper,
                        types,
                        runtime,
                        module,
                        field_ty,
                        left_field,
                        right_field,
                        "field",
                    )?;
                    equal = field_builder.build_and(equal, same, "key.fields.equal")?;
                }
                field_builder.build_return(Some(&equal))?;
                helper
            };
            call_key_helper(builder, helper, &[left.into(), right.into()], name)
        }
        Some(SsaTypeKind::StringOwner) => {
            let left_struct = left.into_struct_value();
            let right_struct = right.into_struct_value();
            let left_view = super::super::string::view(builder, left_struct, &format!("{name}.l"))?;
            let right_view =
                super::super::string::view(builder, right_struct, &format!("{name}.r"))?;
            super::super::string::equal(
                context,
                builder,
                function,
                runtime,
                [left_view, right_view],
                false,
                &format!("{name}.streq"),
            )
        }
        _ => Err(LlvmAdapterError::Unsupported(format!(
            "不支持的 Map 键类型比较: {key_ty:?}"
        ))),
    }
}

fn missing_parameter() -> LlvmAdapterError {
    LlvmAdapterError::Build("Map key helper requires its aggregate operand".into())
}

fn call_key_helper<'ctx>(
    builder: &Builder<'ctx>,
    helper: FunctionValue<'ctx>,
    values: &[BasicMetadataValueEnum<'ctx>],
    name: &str,
) -> Result<IntValue<'ctx>, LlvmAdapterError> {
    match builder
        .build_call(helper, values, name)?
        .try_as_basic_value()
    {
        ValueKind::Basic(BasicValueEnum::IntValue(result)) => Ok(result),
        _ => Err(LlvmAdapterError::Build(
            "Map key helper must return an integer".into(),
        )),
    }
}
