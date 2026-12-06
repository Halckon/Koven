//! SPEC-0882/0883：浮点或 Char 参与的显式数值转换；纯整数转换仍由 `lower_checked_integer_conversion` 处理。
//!
//! 浮点→整数先向零截断，再以目标值域在浮点域判界：下界是精确可表示的 `-2^(n-1)` 或 `0`，
//! 上界用严格小于精确可表示的 `2^k`，NaN 与无穷在有序比较中自然失败。成功值取自饱和转换
//! intrinsic，失败路径上的值从不被语义使用，也绝不是 poison。
use super::super::*;
use crate::ssa::model::SsaTypeKind;
use inkwell::{FloatPredicate, types::IntType, values::FloatValue};

/// 转换两端的数值类别。
#[derive(Clone, Copy)]
enum Numeric {
    Integer {
        signed: bool,
    },
    Float,
    /// SPEC-0883：Unicode 标量值，i32 存储。
    Char,
}

impl<'ctx, 'llvm, 'ssa, 'functions, 'sources>
    FunctionLowerer<'ctx, 'llvm, 'ssa, 'functions, 'sources>
{
    fn numeric_kind(&self, value: ValueId) -> Result<Numeric, LlvmAdapterError> {
        match self.module.type_kind(value_type(self.function, value)?) {
            Some(SsaTypeKind::Integer { signed, .. }) => Ok(Numeric::Integer { signed: *signed }),
            Some(SsaTypeKind::Float32 | SsaTypeKind::Float64) => Ok(Numeric::Float),
            Some(SsaTypeKind::Char) => Ok(Numeric::Char),
            _ => Err(LlvmAdapterError::InvalidSsa(
                "数值转换的 operand 或结果不是数值类型".to_owned(),
            )),
        }
    }

    /// 处理至少一端为浮点的转换并返回 `true`；两端均为整数时返回 `false` 交还整数路径。
    pub(super) fn lower_float_conversion(
        &mut self,
        operand: ValueId,
        results: &[ValueId],
    ) -> Result<bool, LlvmAdapterError> {
        let [result, failed] = results else {
            return Err(invalid_result_count("numeric conversion", 2, results.len()));
        };
        let name = value_name(*result);
        let target_type = self
            .dependencies
            .type_map
            .basic_type(value_type(self.function, *result)?)?;
        let never_fails = self.context.bool_type().const_zero();
        let (converted, failure): (BasicValueEnum<'ctx>, IntValue<'ctx>) =
            match (self.numeric_kind(operand)?, self.numeric_kind(*result)?) {
                (Numeric::Integer { .. }, Numeric::Integer { .. }) => return Ok(false),
                (Numeric::Integer { signed }, Numeric::Float) => {
                    let source = self.int_value(operand)?;
                    let ty = target_type.into_float_type();
                    let value = if signed {
                        self.builder.build_signed_int_to_float(source, ty, &name)?
                    } else {
                        self.builder
                            .build_unsigned_int_to_float(source, ty, &name)?
                    };
                    (value.into(), never_fails)
                }
                (Numeric::Float, Numeric::Float) => {
                    let source = self.value(operand)?.into_float_value();
                    let ty = target_type.into_float_type();
                    let value = self.builder.build_float_cast(source, ty, &name)?;
                    (value.into(), never_fails)
                }
                (Numeric::Float, Numeric::Integer { signed }) => {
                    let source = self.value(operand)?.into_float_value();
                    self.float_to_integer(source, target_type.into_int_type(), signed, &name)?
                }
                // `c.code`：Char 与 Int 同为 i32，码点总在 Int 值域内。
                (Numeric::Char, Numeric::Integer { .. }) => {
                    (self.int_value(operand)?.into(), never_fails)
                }
                (Numeric::Integer { .. }, Numeric::Char) => {
                    let source = self.int_value(operand)?;
                    (source.into(), self.invalid_code_point(source, &name)?)
                }
                _ => {
                    return Err(LlvmAdapterError::InvalidSsa(
                        "Char 只与 Int 互相转换".to_owned(),
                    ));
                }
            };
        self.values.insert(*result, converted);
        self.values.insert(*failed, failure.into());
        Ok(true)
    }

    /// 不是 Unicode 标量值时为真：`code > 0x10FFFF`（无符号比较同时覆盖负数）或落在代理区。
    fn invalid_code_point(
        &mut self,
        code: IntValue<'ctx>,
        name: &str,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        let i32_type = code.get_type();
        let above = self.builder.build_int_compare(
            IntPredicate::UGT,
            code,
            i32_type.const_int(0x10FFFF, false),
            &format!("{name}.above"),
        )?;
        let offset = self.builder.build_int_sub(
            code,
            i32_type.const_int(0xD800, false),
            &format!("{name}.surrogate_offset"),
        )?;
        let surrogate = self.builder.build_int_compare(
            IntPredicate::ULT,
            offset,
            i32_type.const_int(0x800, false),
            &format!("{name}.surrogate"),
        )?;
        Ok(self
            .builder
            .build_or(above, surrogate, &format!("{name}.failed"))?)
    }

    fn float_to_integer(
        &mut self,
        source: FloatValue<'ctx>,
        target: IntType<'ctx>,
        signed: bool,
        name: &str,
    ) -> Result<(BasicValueEnum<'ctx>, IntValue<'ctx>), LlvmAdapterError> {
        let bits = target.get_bit_width();
        let float = source.get_type();
        let truncated =
            self.float_intrinsic("llvm.trunc", &[source], &format!("{name}.truncated"))?;
        let minimum = if signed {
            -(2f64.powi(bits as i32 - 1))
        } else {
            0.0
        };
        let limit = 2f64.powi((bits - u32::from(signed)) as i32);
        let at_least = self.builder.build_float_compare(
            FloatPredicate::OGE,
            truncated,
            float.const_float(minimum),
            &format!("{name}.at_least"),
        )?;
        let below = self.builder.build_float_compare(
            FloatPredicate::OLT,
            truncated,
            float.const_float(limit),
            &format!("{name}.below"),
        )?;
        let representable =
            self.builder
                .build_and(at_least, below, &format!("{name}.representable"))?;
        let failure = self
            .builder
            .build_not(representable, &format!("{name}.failed"))?;
        let intrinsic_name = if signed {
            "llvm.fptosi.sat"
        } else {
            "llvm.fptoui.sat"
        };
        let intrinsic = Intrinsic::find(intrinsic_name)
            .and_then(|intrinsic| {
                intrinsic.get_declaration(self.llvm, &[target.into(), float.into()])
            })
            .ok_or_else(|| {
                LlvmAdapterError::Build(format!("无法声明 LLVM intrinsic {intrinsic_name}"))
            })?;
        let converted = match self
            .builder
            .build_call(intrinsic, &[source.into()], name)?
            .try_as_basic_value()
        {
            ValueKind::Basic(value) => value,
            ValueKind::Instruction(_) => {
                return Err(LlvmAdapterError::Build(format!(
                    "{intrinsic_name} 未返回整数值"
                )));
            }
        };
        Ok((converted, failure))
    }
}
