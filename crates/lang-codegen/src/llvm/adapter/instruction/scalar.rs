//! Scalar, integer and comparison instruction lowering.
use super::super::*;
use inkwell::values::FloatValue;

impl<'ctx, 'llvm, 'ssa, 'functions, 'sources>
    FunctionLowerer<'ctx, 'llvm, 'ssa, 'functions, 'sources>
{
    pub(super) fn lower_instruction_scalar(
        &mut self,
        instruction: &Instruction,
        results: Vec<ValueId>,
    ) -> Result<(), LlvmAdapterError> {
        match &instruction.operation {
            Operation::Constant(constant) => {
                self.lower_constant(constant, &results)?;
            }
            Operation::FloatArithmetic {
                operator,
                left,
                right,
            } => {
                self.lower_float_arithmetic(*operator, *left, *right, &results)?;
            }
            Operation::Binary {
                operator,
                left,
                right,
            } => self.lower_binary(*operator, *left, *right, &results)?,
            Operation::CheckedArithmetic {
                operator,
                left,
                right,
            } => self.lower_checked(*operator, *left, *right, &results)?,
            Operation::IntegerRangeConstruct {
                first,
                bound,
                inclusive,
            } => self.lower_integer_range_construct(*first, *bound, *inclusive, &results)?,
            Operation::IntegerRangeContains { value, range } => {
                self.lower_integer_range_contains(*value, *range, &results)?
            }
            Operation::IntegerRangeEqual { left, right } => {
                self.lower_integer_range_equal(*left, *right, &results)?
            }
            Operation::IntegerRangeSize { range } => {
                self.lower_integer_range_size(*range, &results)?
            }
            Operation::CheckedIntegerConvert { operand } => {
                if !self.lower_float_conversion(*operand, &results)? {
                    self.lower_checked_integer_conversion(*operand, &results)?;
                }
            }
            Operation::IntegerBitwise {
                operator,
                left,
                right,
            } => {
                self.lower_integer_bitwise(*operator, *left, *right, &results)?;
            }
            Operation::Compare {
                operator,
                left,
                right,
            } => self.lower_comparison(*operator, *left, *right, &results)?,
            Operation::BooleanNot { operand } | Operation::IntegerNot { operand } => {
                let [result] = results.as_slice() else {
                    return Err(invalid_result_count("boolean not", 1, results.len()));
                };
                let value = self
                    .builder
                    .build_not(self.int_value(*operand)?, &value_name(*result))?;
                self.values.insert(*result, value.into());
            }
            _ => {
                return Err(unsupported(
                    "internal dispatch invariant violated: operation belongs to another lowering family",
                ));
            }
        }
        Ok(())
    }
    fn lower_float_arithmetic(
        &mut self,
        operator: crate::ssa::model::FloatOperator,
        left: ValueId,
        right: Option<ValueId>,
        results: &[ValueId],
    ) -> Result<(), LlvmAdapterError> {
        use crate::ssa::model::FloatOperator;
        let [result] = results else {
            return Err(invalid_result_count(
                "floating arithmetic",
                1,
                results.len(),
            ));
        };
        let left = self.value(left)?.into_float_value();
        let name = value_name(*result);
        let value = if let Some(right) = right {
            let right = self.value(right)?.into_float_value();
            match operator {
                FloatOperator::Add => self.builder.build_float_add(left, right, &name)?,
                FloatOperator::Subtract => self.builder.build_float_sub(left, right, &name)?,
                FloatOperator::Multiply => self.builder.build_float_mul(left, right, &name)?,
                FloatOperator::Divide => self.builder.build_float_div(left, right, &name)?,
                FloatOperator::Remainder => self.builder.build_float_rem(left, right, &name)?,
                FloatOperator::Minimum => {
                    self.float_intrinsic("llvm.minimum", &[left, right], &name)?
                }
                FloatOperator::Maximum => {
                    self.float_intrinsic("llvm.maximum", &[left, right], &name)?
                }
                // SPEC-0974：按位宽降为 libm `pow`/`powf`；Linux 链接已带 `-lm`。
                FloatOperator::Pow => self.float_intrinsic("llvm.pow", &[left, right], &name)?,
                unary => {
                    return Err(unsupported(&format!(
                        "floating {unary:?} has extra operand"
                    )));
                }
            }
        } else {
            let intrinsic = match operator {
                FloatOperator::Negate => {
                    let value = self.builder.build_float_neg(left, &name)?;
                    self.values.insert(*result, value.into());
                    return Ok(());
                }
                FloatOperator::Abs => "llvm.fabs",
                FloatOperator::Sqrt => "llvm.sqrt",
                FloatOperator::Floor => "llvm.floor",
                FloatOperator::Ceil => "llvm.ceil",
                FloatOperator::RoundHalfEven => "llvm.roundeven",
                binary => {
                    return Err(unsupported(&format!(
                        "floating {binary:?} lacks its right operand"
                    )));
                }
            };
            self.float_intrinsic(intrinsic, &[left], &name)?
        };
        self.values.insert(*result, value.into());
        Ok(())
    }

    /// 以操作数自身位宽重载调用 LLVM 浮点内建函数（SPEC-0879）。
    pub(super) fn float_intrinsic(
        &self,
        name: &str,
        operands: &[FloatValue<'ctx>],
        result: &str,
    ) -> Result<FloatValue<'ctx>, LlvmAdapterError> {
        let ty = operands[0].get_type();
        let intrinsic = Intrinsic::find(name)
            .and_then(|intrinsic| intrinsic.get_declaration(self.llvm, &[ty.into()]))
            .ok_or_else(|| LlvmAdapterError::Build(format!("无法声明 LLVM intrinsic {name}")))?;
        let arguments = operands
            .iter()
            .map(|operand| BasicMetadataValueEnum::from(*operand))
            .collect::<Vec<_>>();
        match self
            .builder
            .build_call(intrinsic, &arguments, result)?
            .try_as_basic_value()
        {
            ValueKind::Basic(value) => Ok(value.into_float_value()),
            ValueKind::Instruction(_) => {
                Err(LlvmAdapterError::Build(format!("{name} 未返回浮点值")))
            }
        }
    }
}
