//! LLVM arithmetic and comparison lowering for scalar SSA operations.

use super::*;

impl<'ctx> FunctionLowerer<'ctx, '_, '_, '_, '_> {
    pub(super) fn lower_binary(
        &mut self,
        operator: BinaryOperator,
        left: ValueId,
        right: ValueId,
        results: &[ValueId],
    ) -> Result<(), LlvmAdapterError> {
        let [result] = results else {
            return Err(invalid_result_count("binary", 1, results.len()));
        };
        let left_value = self.int_value(left)?;
        let right_value = self.int_value(right)?;
        let name = value_name(*result);
        let value = match operator {
            BinaryOperator::Add => self.builder.build_int_add(left_value, right_value, &name)?,
            BinaryOperator::Subtract => {
                self.builder.build_int_sub(left_value, right_value, &name)?
            }
            BinaryOperator::Multiply => {
                self.builder.build_int_mul(left_value, right_value, &name)?
            }
            BinaryOperator::Equal => {
                self.builder
                    .build_int_compare(IntPredicate::EQ, left_value, right_value, &name)?
            }
            BinaryOperator::LessThan => self.builder.build_int_compare(
                scalar::ordering_predicate(
                    self.module,
                    self.function,
                    left,
                    IntPredicate::SLT,
                    IntPredicate::ULT,
                )?,
                left_value,
                right_value,
                &name,
            )?,
        };
        self.values.insert(*result, value.into());
        Ok(())
    }

    pub(super) fn lower_checked(
        &mut self,
        operator: CheckedArithmeticOperator,
        left: ValueId,
        right: ValueId,
        results: &[ValueId],
    ) -> Result<(), LlvmAdapterError> {
        let [result, failed] = results else {
            return Err(invalid_result_count("checked arithmetic", 2, results.len()));
        };
        match operator {
            CheckedArithmeticOperator::Add
            | CheckedArithmeticOperator::Subtract
            | CheckedArithmeticOperator::Multiply => {
                self.lower_overflow_intrinsic(operator, left, right, *result, *failed)
            }
            CheckedArithmeticOperator::Divide
            | CheckedArithmeticOperator::Remainder
            | CheckedArithmeticOperator::RemainderOrNull => {
                self.lower_checked_division(operator, left, right, *result, *failed)
            }
        }
    }

    fn lower_overflow_intrinsic(
        &mut self,
        operator: CheckedArithmeticOperator,
        left: ValueId,
        right: ValueId,
        result: ValueId,
        failed: ValueId,
    ) -> Result<(), LlvmAdapterError> {
        let signed = scalar::integer_signed(self.module, self.function, left)?;
        let intrinsic_name = match (operator, signed) {
            (CheckedArithmeticOperator::Add, true) => "llvm.sadd.with.overflow",
            (CheckedArithmeticOperator::Add, false) => "llvm.uadd.with.overflow",
            (CheckedArithmeticOperator::Subtract, true) => "llvm.ssub.with.overflow",
            (CheckedArithmeticOperator::Subtract, false) => "llvm.usub.with.overflow",
            (CheckedArithmeticOperator::Multiply, true) => "llvm.smul.with.overflow",
            (CheckedArithmeticOperator::Multiply, false) => "llvm.umul.with.overflow",
            _ => return Err(unsupported("非法 overflow intrinsic operator")),
        };
        let int_type = self
            .dependencies
            .type_map
            .int_type(value_type(self.function, left)?)?;
        let intrinsic = Intrinsic::find(intrinsic_name)
            .and_then(|intrinsic| intrinsic.get_declaration(self.llvm, &[int_type.into()]))
            .ok_or_else(|| {
                LlvmAdapterError::Build(format!("无法声明 LLVM intrinsic {intrinsic_name}"))
            })?;
        let arguments = [
            BasicMetadataValueEnum::from(self.int_value(left)?),
            BasicMetadataValueEnum::from(self.int_value(right)?),
        ];
        let aggregate = match self
            .builder
            .build_call(
                intrinsic,
                &arguments,
                &format!("checked.{}", result.index()),
            )?
            .try_as_basic_value()
        {
            ValueKind::Basic(value) => value.into_struct_value(),
            ValueKind::Instruction(_) => {
                return Err(LlvmAdapterError::Build(
                    "overflow intrinsic 未返回 aggregate".to_owned(),
                ));
            }
        };
        let value = self
            .builder
            .build_extract_value(aggregate, 0, &value_name(result))?
            .into_int_value();
        let overflow = self
            .builder
            .build_extract_value(aggregate, 1, &value_name(failed))?
            .into_int_value();
        self.values.insert(result, value.into());
        self.values.insert(failed, overflow.into());
        Ok(())
    }

    fn lower_checked_division(
        &mut self,
        operator: CheckedArithmeticOperator,
        left: ValueId,
        right: ValueId,
        result: ValueId,
        failed: ValueId,
    ) -> Result<(), LlvmAdapterError> {
        let left_value = self.int_value(left)?;
        let right_value = self.int_value(right)?;
        let ty = left_value.get_type();
        let zero = ty.const_zero();
        let one = ty.const_int(1, false);
        let is_zero = self.builder.build_int_compare(
            IntPredicate::EQ,
            right_value,
            zero,
            &format!("v{}.zero", failed.index()),
        )?;
        let signed = scalar::integer_signed(self.module, self.function, left)?;
        let unsafe_divisor = if signed {
            let bits = ty.get_bit_width();
            let minimum = ty.const_int(1_u64 << (bits - 1), false);
            let minus_one = ty.const_all_ones();
            let is_min = self.builder.build_int_compare(
                IntPredicate::EQ,
                left_value,
                minimum,
                &format!("v{}.min", failed.index()),
            )?;
            let is_minus_one = self.builder.build_int_compare(
                IntPredicate::EQ,
                right_value,
                minus_one,
                &format!("v{}.minus_one", failed.index()),
            )?;
            let signed_overflow = self.builder.build_and(
                is_min,
                is_minus_one,
                &format!("v{}.signed_overflow", failed.index()),
            )?;
            self.builder.build_or(
                is_zero,
                signed_overflow,
                &format!("v{}.unsafe_rhs", result.index()),
            )?
        } else {
            is_zero
        };
        // Avoid LLVM poison on either invalid divisor. Using 1 gives the exact
        // recoverable remainder for the signed minimum / -1 pair.
        let failure = if operator == CheckedArithmeticOperator::RemainderOrNull {
            is_zero
        } else {
            unsafe_divisor
        };
        failure.set_name(&value_name(failed));
        let safe_right = self
            .builder
            .build_select(
                unsafe_divisor,
                one,
                right_value,
                &format!("v{}.safe_rhs", result.index()),
            )?
            .into_int_value();
        let value = match (operator, signed) {
            (CheckedArithmeticOperator::Divide, true) => {
                self.builder
                    .build_int_signed_div(left_value, safe_right, &value_name(result))?
            }
            (CheckedArithmeticOperator::Divide, false) => {
                self.builder
                    .build_int_unsigned_div(left_value, safe_right, &value_name(result))?
            }
            (
                CheckedArithmeticOperator::Remainder | CheckedArithmeticOperator::RemainderOrNull,
                true,
            ) => self
                .builder
                .build_int_signed_rem(left_value, safe_right, &value_name(result))?,
            (
                CheckedArithmeticOperator::Remainder | CheckedArithmeticOperator::RemainderOrNull,
                false,
            ) => {
                self.builder
                    .build_int_unsigned_rem(left_value, safe_right, &value_name(result))?
            }
            _ => return Err(unsupported("非法 checked division operator")),
        };
        self.values.insert(result, value.into());
        self.values.insert(failed, failure.into());
        Ok(())
    }

    pub(super) fn lower_comparison(
        &mut self,
        operator: ComparisonOperator,
        left: ValueId,
        right: ValueId,
        results: &[ValueId],
    ) -> Result<(), LlvmAdapterError> {
        let [result] = results else {
            return Err(invalid_result_count("comparison", 1, results.len()));
        };
        let ty = value_type(self.function, left)?;
        if self.module.is_null_only(ty) {
            let equal = match operator {
                ComparisonOperator::Equal => true,
                ComparisonOperator::NotEqual => false,
                _ => return Err(unsupported("null-only comparison requires equality")),
            };
            self.values.insert(
                *result,
                self.context
                    .bool_type()
                    .const_int(u64::from(equal), false)
                    .into(),
            );
            return Ok(());
        }
        if let Some(payload) = self.module.map_result_value(ty) {
            if matches!(
                self.module.type_kind(payload),
                Some(
                    crate::ssa::model::SsaTypeKind::Float32
                        | crate::ssa::model::SsaTypeKind::Float64
                )
            ) {
                return self
                    .lower_nullable_scalar_comparison(operator, left, right, *result, false);
            }
            return self.lower_map_result_comparison(operator, left, right, *result);
        }
        if let Some(inner) = self.module.inline_nullable_scalar_equality_inner(ty) {
            use crate::ssa::model::SsaTypeKind;
            let integer = matches!(
                inner,
                SsaTypeKind::Boolean | SsaTypeKind::Char | SsaTypeKind::Integer { .. }
            );
            return self.lower_nullable_scalar_comparison(operator, left, right, *result, integer);
        }
        if matches!(
            self.module.type_kind(ty),
            Some(crate::ssa::model::SsaTypeKind::Float32 | crate::ssa::model::SsaTypeKind::Float64)
        ) {
            use inkwell::FloatPredicate;
            let predicate = match operator {
                ComparisonOperator::Equal => FloatPredicate::OEQ,
                ComparisonOperator::NotEqual => FloatPredicate::UNE,
                ComparisonOperator::LessThan => FloatPredicate::OLT,
                ComparisonOperator::LessThanOrEqual => FloatPredicate::OLE,
                ComparisonOperator::GreaterThan => FloatPredicate::OGT,
                ComparisonOperator::GreaterThanOrEqual => FloatPredicate::OGE,
            };
            let value = self.builder.build_float_compare(
                predicate,
                self.value(left)?.into_float_value(),
                self.value(right)?.into_float_value(),
                &value_name(*result),
            )?;
            self.values.insert(*result, value.into());
            return Ok(());
        }
        let predicate = scalar::comparison_predicate(self.module, self.function, left, operator)?;
        let value = self.builder.build_int_compare(
            predicate,
            self.int_value(left)?,
            self.int_value(right)?,
            &value_name(*result),
        )?;
        self.values.insert(*result, value.into());
        Ok(())
    }

    fn lower_nullable_scalar_comparison(
        &mut self,
        operator: ComparisonOperator,
        left: ValueId,
        right: ValueId,
        result: ValueId,
        integer: bool,
    ) -> Result<(), LlvmAdapterError> {
        let negate = match operator {
            ComparisonOperator::Equal => false,
            ComparisonOperator::NotEqual => true,
            _ => return Err(unsupported("nullable scalar comparison requires equality")),
        };
        let source = self.builder.get_insert_block().ok_or_else(|| {
            LlvmAdapterError::Build("nullable comparison requires a current block".into())
        })?;
        let left_null = self.nullable_is_null(left, "nullable.left.null")?;
        let right_null = self.nullable_is_null(right, "nullable.right.null")?;
        let either_null = self
            .builder
            .build_or(left_null, right_null, "nullable.either.null")?;
        let both_null = self
            .builder
            .build_and(left_null, right_null, "nullable.both.null")?;
        let compare = self
            .context
            .append_basic_block(self.llvm_function, "nullable.compare.present");
        let join = self
            .context
            .append_basic_block(self.llvm_function, "nullable.compare.join");
        self.builder
            .build_conditional_branch(either_null, join, compare)?;

        // The shared comparison extracts payloads only when both tags are present.
        self.builder.position_at_end(compare);
        let payload = |value| {
            if let Some((_, payload)) = self.inline_nullable_payload(value)? {
                return Ok(payload);
            }
            if self
                .module
                .map_result_value(value_type(self.function, value)?)
                .is_some()
            {
                return Ok(self.builder.build_extract_value(
                    self.struct_value(value)?,
                    1,
                    "map.payload",
                )?);
            }
            Err(unsupported(
                "nullable scalar comparison requires tagged payloads",
            ))
        };
        let (left, right) = (payload(left)?, payload(right)?);
        let equal = if integer {
            self.builder.build_int_compare(
                IntPredicate::EQ,
                left.into_int_value(),
                right.into_int_value(),
                "nullable.payload.equal",
            )?
        } else {
            self.builder.build_float_compare(
                inkwell::FloatPredicate::OEQ,
                left.into_float_value(),
                right.into_float_value(),
                "nullable.payload.equal",
            )?
        };
        self.builder.build_unconditional_branch(join)?;

        self.builder.position_at_end(join);
        let phi = self
            .builder
            .build_phi(self.context.bool_type(), "nullable.equal")?;
        phi.add_incoming(&[(&both_null, source), (&equal, compare)]);
        let equal = phi.as_basic_value().into_int_value();
        let value = if negate {
            self.builder.build_not(equal, &value_name(result))?
        } else {
            equal
        };
        self.values.insert(result, value.into());
        Ok(())
    }
}
