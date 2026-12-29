//! Text, String and print instruction lowering.
use super::super::*;
use crate::llvm::runtime::StandardStream;

impl<'ctx, 'llvm, 'ssa, 'functions, 'sources>
    FunctionLowerer<'ctx, 'llvm, 'ssa, 'functions, 'sources>
{
    /// Both owners are read through their loans; the helper never takes or drops them.
    fn lower_structural_equal(
        &mut self,
        loans: [LoanId; 2],
        results: &[ValueId],
    ) -> Result<(), LlvmAdapterError> {
        let [result] = results else {
            return Err(invalid_result_count("value equal", 1, results.len()));
        };
        let ty = self
            .function
            .entity(EntityId::Loan(loans[0]))
            .ok_or_else(|| LlvmAdapterError::InvalidSsa("missing equality operand".into()))?
            .ty
            .semantic_type();
        let owner = self.dependencies.type_map.basic_type(ty)?;
        let name = value_name(*result);
        let load = |loan, side| -> Result<_, LlvmAdapterError> {
            let place = self.access(PlaceAccess::Loan(loan))?;
            Ok(self
                .builder
                .build_load(owner, place, &format!("{name}.{side}"))?)
        };
        let value = crate::llvm::map::value_equal(
            self.context,
            self.llvm,
            &self.builder,
            self.llvm_function,
            self.dependencies.type_map,
            self.dependencies.runtime,
            self.module,
            ty,
            load(loans[0], "left")?,
            load(loans[1], "right")?,
            &name,
        )?;
        self.values.insert(*result, value.into());
        Ok(())
    }

    fn string_equality_view(
        &self,
        operand: EntityId,
    ) -> Result<(string::StringView<'ctx>, bool), LlvmAdapterError> {
        let ty = self
            .function
            .entity(operand)
            .ok_or_else(|| LlvmAdapterError::InvalidSsa("missing String equality operand".into()))?
            .ty
            .semantic_type();
        if self.module.map_result_value(ty).is_some() {
            return Ok((
                string::map_result_view(&self.builder, self.string_storage(operand)?)?,
                true,
            ));
        }
        Ok((
            self.string_view(operand)?,
            self.module.inline_nullable(ty).is_some(),
        ))
    }

    fn lower_scalar_string(
        &mut self,
        scalar: ValueId,
        result: ValueId,
    ) -> Result<(), LlvmAdapterError> {
        use crate::{llvm::decimal, ssa::model::SsaTypeKind};

        let name = value_name(result);
        let string_type = self
            .dependencies
            .type_map
            .basic_type(value_type(self.function, result)?)?
            .into_struct_type();
        let runtime = self.dependencies.runtime;
        let kind = self.module.type_kind(value_type(self.function, scalar)?);
        if let Some(kind @ (SsaTypeKind::Float32 | SsaTypeKind::Float64)) = kind {
            let single = matches!(kind, SsaTypeKind::Float32);
            return self.lower_float_string(scalar, result, single, string_type);
        }
        let value = self.int_value(scalar)?;
        let string = match kind {
            Some(SsaTypeKind::Boolean) => {
                let text = string::boolean_view(self.llvm, &self.builder, runtime, value, &name)?;
                string::build_owner(
                    &self.builder,
                    string_type,
                    text.bytes(),
                    text.length(),
                    runtime.size_type().const_zero(),
                    &name,
                )?
            }
            Some(SsaTypeKind::Char) => string::from_char(
                &self.builder,
                self.llvm_function,
                runtime,
                string_type,
                value,
                &name,
            )?,
            Some(SsaTypeKind::Integer { signed, .. }) => {
                let scratch = self.entry_alloca(
                    self.context
                        .i8_type()
                        .array_type(decimal::BUFFER_BYTES)
                        .into(),
                    &format!("{name}.decimal"),
                )?;
                let (text, length) = decimal::format_into(
                    &self.builder,
                    self.llvm_function,
                    scratch,
                    value,
                    *signed,
                )?;
                let length = self.builder.build_int_cast(
                    length,
                    runtime.size_type(),
                    &format!("{name}.length"),
                )?;
                let owned = runtime.allocate_string_bytes(
                    &self.builder,
                    self.llvm_function,
                    length,
                    &name,
                )?;
                self.builder.build_memcpy(owned, 1, text, 1, length)?;
                string::build_owner(&self.builder, string_type, owned, length, length, &name)?
            }
            _ => {
                return Err(LlvmAdapterError::InvalidSsa(
                    "invalid scalar for String conversion".to_owned(),
                ));
            }
        };
        self.values.insert(result, string.into());
        Ok(())
    }

    /// SPEC-0877：浮点文本先写入栈上缓冲，再按既有 String owner 构造复制。
    fn lower_float_string(
        &mut self,
        scalar: ValueId,
        result: ValueId,
        single: bool,
        string_type: inkwell::types::StructType<'ctx>,
    ) -> Result<(), LlvmAdapterError> {
        use crate::llvm::float_display;

        let name = value_name(result);
        let runtime = self.dependencies.runtime;
        let value = match self.value(scalar)? {
            inkwell::values::BasicValueEnum::FloatValue(value) => value,
            _ => {
                return Err(LlvmAdapterError::InvalidSsa(
                    "float display operand is not an LLVM float".to_owned(),
                ));
            }
        };
        let text = float_display::view(self.llvm, &self.builder, runtime, value, single, &name)?;
        let length = text.length();
        let owned =
            runtime.allocate_string_bytes(&self.builder, self.llvm_function, length, &name)?;
        self.builder
            .build_memcpy(owned, 1, text.bytes(), 1, length)?;
        let string = string::build_owner(&self.builder, string_type, owned, length, length, &name)?;
        self.values.insert(result, string.into());
        Ok(())
    }

    pub(super) fn lower_instruction_text(
        &mut self,
        instruction: &Instruction,
        results: Vec<ValueId>,
    ) -> Result<(), LlvmAdapterError> {
        match &instruction.operation {
            Operation::PrintLiteral { bytes } => {
                if !results.is_empty() {
                    return Err(invalid_result_count("print literal", 0, results.len()));
                }
                self.dependencies.runtime.emit_print_literal(
                    self.llvm,
                    &self.builder,
                    self.llvm_function,
                    bytes,
                    &format!(
                        "print.f{}.i{}",
                        self.function.id.index(),
                        instruction.id.index()
                    ),
                )?;
            }
            Operation::StreamWriteBytes { source, stderr } => {
                let [result] = results.as_slice() else {
                    return Err(invalid_result_count(
                        "standard byte write",
                        1,
                        results.len(),
                    ));
                };
                let name = value_name(*result);
                let stream = if *stderr {
                    StandardStream::Stderr
                } else {
                    StandardStream::Stdout
                };
                let (data, length) = self.byte_array_parts(*source, &name)?;
                let length = self.builder.build_int_z_extend_or_bit_cast(
                    length,
                    self.dependencies.runtime.size_type(),
                    &format!("{name}.size"),
                )?;
                let status = self.dependencies.runtime.emit_stream_write(
                    &self.builder,
                    stream,
                    data,
                    length,
                    &name,
                )?;
                self.values.insert(*result, status.into());
            }
            Operation::StdoutWrite { source } | Operation::StderrWrite { source } => {
                let stream = if matches!(instruction.operation, Operation::StdoutWrite { .. }) {
                    StandardStream::Stdout
                } else {
                    StandardStream::Stderr
                };
                let [result] = results.as_slice() else {
                    return Err(invalid_result_count(
                        "standard stream write",
                        1,
                        results.len(),
                    ));
                };
                let view = self.string_view(EntityId::Loan(*source))?;
                let status = self.dependencies.runtime.emit_stream_write(
                    &self.builder,
                    stream,
                    view.bytes(),
                    view.length(),
                    &value_name(*result),
                )?;
                self.values.insert(*result, status.into());
            }
            Operation::StringLiteral { string, bytes } => {
                let [result] = results.as_slice() else {
                    return Err(invalid_result_count("string literal", 1, results.len()));
                };
                let value = string::literal(
                    self.llvm,
                    &self.builder,
                    self.dependencies.type_map,
                    self.dependencies.runtime,
                    *string,
                    bytes,
                    &value_name(*result),
                )?;
                self.values.insert(*result, value.into());
            }
            Operation::StringAppend { owner, fragment } => {
                let [result] = results.as_slice() else {
                    return Err(invalid_result_count("string append", 1, results.len()));
                };
                let value = string::append(
                    self.context,
                    &self.builder,
                    self.llvm_function,
                    self.dependencies.runtime,
                    value_type(self.function, *owner)?,
                    self.value(*owner)?.into_struct_value(),
                    self.string_view(*fragment)?,
                    &value_name(*result),
                )?;
                self.values.insert(*result, value.into());
            }
            Operation::StringConcat { left, right } => {
                let [result] = results.as_slice() else {
                    return Err(invalid_result_count("string concat", 1, results.len()));
                };
                let value = string::concat(
                    self.context,
                    &self.builder,
                    self.llvm_function,
                    self.dependencies.runtime,
                    self.dependencies
                        .type_map
                        .basic_type(value_type(self.function, *result)?)?
                        .into_struct_type(),
                    self.string_view(*left)?,
                    self.string_view(*right)?,
                    &value_name(*result),
                )?;
                self.values.insert(*result, value.into());
            }
            Operation::StringFromScalar { scalar } => {
                let [result] = results.as_slice() else {
                    return Err(invalid_result_count("string from scalar", 1, results.len()));
                };
                self.lower_scalar_string(*scalar, *result)?;
            }
            Operation::StringClone { .. }
            | Operation::StringCopyBytes { .. }
            | Operation::StringCopySlice { .. } => self.lower_text_copy(instruction, &results)?,
            Operation::StringByteLength { .. }
            | Operation::StringByteAt { .. }
            | Operation::Utf8ErrorOffset { .. } => self.lower_text_read(instruction, &results)?,
            Operation::StringEqual { left, right } => {
                let [result] = results.as_slice() else {
                    return Err(invalid_result_count("string equal", 1, results.len()));
                };
                let (left, left_nullable) = self.string_equality_view(*left)?;
                let (right, right_nullable) = self.string_equality_view(*right)?;
                let value = string::equal(
                    self.context,
                    &self.builder,
                    self.llvm_function,
                    self.dependencies.runtime,
                    [left, right],
                    left_nullable || right_nullable,
                    &value_name(*result),
                )?;
                self.values.insert(*result, value.into());
            }
            Operation::StructuralEqual(loans) => self.lower_structural_equal(*loans, &results)?,
            Operation::StringCompare {
                operator,
                left,
                right,
            } => {
                let [result] = results.as_slice() else {
                    return Err(invalid_result_count("string compare", 1, results.len()));
                };
                let predicate = match operator {
                    ComparisonOperator::LessThan => IntPredicate::SLT,
                    ComparisonOperator::LessThanOrEqual => IntPredicate::SLE,
                    ComparisonOperator::GreaterThan => IntPredicate::SGT,
                    ComparisonOperator::GreaterThanOrEqual => IntPredicate::SGE,
                    ComparisonOperator::Equal | ComparisonOperator::NotEqual => {
                        return Err(unsupported("String ordering carries only <, <=, >, >="));
                    }
                };
                let value = string::compare(
                    self.context,
                    &self.builder,
                    self.llvm_function,
                    self.dependencies.runtime,
                    [self.string_view(*left)?, self.string_view(*right)?],
                    predicate,
                    &value_name(*result),
                )?;
                self.values.insert(*result, value.into());
            }
            Operation::PrintString { value } => {
                if !results.is_empty() {
                    return Err(invalid_result_count("print string", 0, results.len()));
                }
                string::print(
                    self.llvm,
                    &self.builder,
                    self.llvm_function,
                    self.dependencies.runtime,
                    self.string_view(EntityId::Loan(*value))?,
                    &format!(
                        "print.f{}.i{}",
                        self.function.id.index(),
                        instruction.id.index()
                    ),
                )?;
            }
            _ => {
                return Err(unsupported(
                    "internal dispatch invariant violated: operation belongs to another lowering family",
                ));
            }
        }
        Ok(())
    }
}
