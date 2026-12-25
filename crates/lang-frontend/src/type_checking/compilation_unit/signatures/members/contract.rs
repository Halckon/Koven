//! interface 替换与 override 比较的规范化 callable 合同。
//!
//! 调用方经接口上界只看得到接口签名，因此实现不能改变任何影响调用检查或交付的部分：
//! 收紧类型参数上界会绕过 Copyable/Transferable 等检查，改变结果来源会让调用方按错误的
//! owner 建立 loan。这些内容不参与 overload shape，只在 shape 匹配后比较。

use std::collections::BTreeMap;

use crate::{
    name_resolution::UnitSymbolId,
    parser::FunctionForm,
    type_checking::{
        BorrowReturnOrigin, CallableResultSource, Capability, CompilationUnitTypeError,
        ParameterMode, UnitCallableSignature, UnitTypeId, UnitTypeKind, UnitTypeParameterBound,
    },
};

use super::{FunctionFacts, ShapeType, SignatureCollector, receiver_mode};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct MemberContract {
    pub(super) receiver_mode: ParameterMode,
    modes: Vec<ParameterMode>,
    return_type: ShapeType,
    bounds: Vec<ContractBound>,
    result: ContractResult,
    /// 签名内各函数类型的参数模式，按结构先序排列；shape 相同时位置一一对应。
    function_modes: Vec<ParameterMode>,
}

/// 类型参数上界。类型参数按 slot 表示，接口实参已代入。
#[derive(Clone, Debug, PartialEq, Eq)]
enum ContractBound {
    Any,
    Interface(ShapeType),
    Capability(Capability),
    /// 上界自身已有诊断，不再派生合同不符。
    Error,
}

/// 结果交付方式。来源按参数位置或 receiver 比较，与参数名和源码范围无关。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ContractResult {
    Owned,
    Borrow(BorrowReturnOrigin),
    Carrier(BorrowReturnOrigin),
    /// 来源子句已有诊断，不再派生合同不符。
    Error,
}

impl MemberContract {
    /// 判断两个同 shape 成员能否互相替换；已诊断的部分视为相容，避免级联。
    pub(super) fn matches(&self, other: &Self) -> bool {
        self.receiver_mode == other.receiver_mode
            && self.modes == other.modes
            && self.return_type == other.return_type
            && self.function_modes == other.function_modes
            && self.bounds.len() == other.bounds.len()
            && self.bounds.iter().zip(&other.bounds).all(|(left, right)| {
                left == right
                    || matches!(left, ContractBound::Error)
                    || matches!(right, ContractBound::Error)
            })
            && (self.result == other.result
                || self.result == ContractResult::Error
                || other.result == ContractResult::Error)
    }
}

impl SignatureCollector<'_> {
    /// 建立代入接口实参后的合同；返回类型没有稳定 shape 时返回 `None`。
    pub(super) fn member_contract(
        &mut self,
        callable: &UnitCallableSignature,
        facts: FunctionFacts,
        parameter_types: &[UnitTypeId],
        return_type_id: UnitTypeId,
        slots: &BTreeMap<UnitSymbolId, usize>,
        substitutions: &BTreeMap<UnitSymbolId, UnitTypeId>,
    ) -> Result<Option<MemberContract>, CompilationUnitTypeError> {
        let Some(return_type) = self.shape_type(return_type_id, slots) else {
            return Ok(None);
        };
        let mut function_modes = Vec::new();
        for &ty in parameter_types {
            self.collect_function_modes(ty, &mut function_modes);
        }
        self.collect_function_modes(return_type_id, &mut function_modes);
        let mut bounds = Vec::with_capacity(callable.type_parameters().len());
        for symbol in callable.type_parameters() {
            let bound = self
                .type_parameters
                .get(symbol)
                .map(|parameter| parameter.bound())
                .ok_or(CompilationUnitTypeError::MissingDeclarationSymbol)?;
            bounds.push(match bound {
                UnitTypeParameterBound::Any => ContractBound::Any,
                UnitTypeParameterBound::Capability(capability) => {
                    ContractBound::Capability(capability)
                }
                UnitTypeParameterBound::Error => ContractBound::Error,
                UnitTypeParameterBound::Interface(interface) => {
                    let interface = self.substitute_type(interface, substitutions)?;
                    match self.shape_type(interface, slots) {
                        Some(shape) => {
                            self.collect_function_modes(interface, &mut function_modes);
                            ContractBound::Interface(shape)
                        }
                        None => ContractBound::Error,
                    }
                }
            });
        }
        let result = match callable.result_source() {
            CallableResultSource::Borrow(contract) => ContractResult::Borrow(contract.origin()),
            CallableResultSource::Carrier(contract) => ContractResult::Carrier(contract.origin()),
            // 无效的来源子句会恢复成 Owned；以源码是否写出子句区分真正的 owned 结果。
            CallableResultSource::Owned => match facts.form {
                FunctionForm::Explicit {
                    result_source: Some(_),
                    ..
                } => ContractResult::Error,
                _ => ContractResult::Owned,
            },
        };
        Ok(Some(MemberContract {
            receiver_mode: receiver_mode(facts.modifiers.receiver_mode),
            modes: callable
                .parameters()
                .iter()
                .map(|parameter| parameter.mode())
                .collect(),
            return_type,
            bounds,
            result,
            function_modes,
        }))
    }

    /// 函数类型的参数模式属于类型身份，但 overload shape 有意忽略它，因此在合同中单独保存。
    fn collect_function_modes(&self, ty: UnitTypeId, modes: &mut Vec<ParameterMode>) {
        match self.types.get(ty) {
            Some(UnitTypeKind::Nullable(inner)) => self.collect_function_modes(*inner, modes),
            Some(UnitTypeKind::Function {
                parameters,
                return_type,
                ..
            }) => {
                for parameter in parameters {
                    modes.push(parameter.mode());
                    self.collect_function_modes(parameter.ty(), modes);
                }
                self.collect_function_modes(*return_type, modes);
            }
            Some(
                UnitTypeKind::Nominal { arguments, .. } | UnitTypeKind::Intrinsic { arguments, .. },
            ) => {
                for &argument in arguments {
                    self.collect_function_modes(argument, modes);
                }
            }
            _ => {}
        }
    }
}
