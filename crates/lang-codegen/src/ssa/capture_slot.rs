//! ADR-0036：独占闭包捕获的持久根槽。
//!
//! 被可写闭包捕获的局部变量不再是 SSA 值，而是一个 typed 根槽：槽以一条独占借用表示，这条借用的身份就是
//! 槽的身份，跨 CFG 经显式参数传递。闭包环境只保存槽指针；thunk 从自己的环境入口取回对该槽的独占访问。
use std::collections::{BTreeMap, BTreeSet};

use super::{
    model::{
        ClosureCaptureMode, Definition, EntityId, EntityType, Function, FunctionId, Instruction,
        LoanId, LoanKind, ModelError, Module, Operation, SsaTypeId, SsaTypeKind, ValueId,
    },
    verify::{VerifyError, VerifyErrorKind, VerifyLocation},
};

impl Module {
    pub(crate) fn add_exclusive_reference_type(
        &mut self,
        target: SsaTypeId,
    ) -> Result<SsaTypeId, ModelError> {
        self.check_type_id(target)?;
        Ok(self.intern_type(SsaTypeKind::ExclusiveReference { target }))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CaptureSlot {
    /// 消费一个值并初始化根槽，结果是槽的根借用。
    Open { value: ValueId },
    /// 归还根借用，取出槽中的当前值。
    Close { slot: LoanId },
    /// thunk 入口：从只读环境取得第 `field` 个捕获所指根槽的独占访问。
    Project { environment: LoanId, field: usize },
}

impl CaptureSlot {
    pub(crate) const fn operand(self) -> EntityId {
        match self {
            Self::Open { value } => EntityId::Value(value),
            Self::Close { slot: loan }
            | Self::Project {
                environment: loan, ..
            } => EntityId::Loan(loan),
        }
    }

    #[cfg(test)]
    pub(in crate::ssa) fn write(self, output: &mut String) -> std::fmt::Result {
        use std::fmt::Write;
        output.write_str(match self {
            Self::Open { .. } => "capture_slot.open ",
            Self::Close { .. } => "capture_slot.close ",
            Self::Project { .. } => "capture_slot.project ",
        })?;
        super::render::write_entity_id(output, self.operand())?;
        match self {
            Self::Project { field, .. } => write!(output, ", {field}"),
            _ => Ok(()),
        }
    }

    /// 类型合同；所有权与入口身份分别由 `verify_ownership::capture_slot` 和 [`verify_module`] 核对。
    pub(in crate::ssa) fn contract(
        self,
        module: &Module,
        function: &Function,
        results: &[EntityType],
    ) -> bool {
        let operand = function.entity(self.operand()).map(|entity| entity.ty);
        let exclusive = |target| EntityType::Loan {
            kind: LoanKind::Exclusive,
            target,
        };
        match (self, operand) {
            (Self::Open { .. }, Some(EntityType::Value(ty))) => {
                stores_in_slot(|ty| module.type_kind(ty), ty) && results == [exclusive(ty)]
            }
            (
                Self::Close { .. },
                Some(EntityType::Loan {
                    kind: LoanKind::Exclusive,
                    target,
                }),
            ) => results == [EntityType::Value(target)],
            (
                Self::Project { field, .. },
                Some(EntityType::Loan {
                    kind: LoanKind::Shared,
                    target,
                }),
            ) => exclusive_field(module, target, field)
                .is_some_and(|captured| results == [exclusive(captured)]),
            _ => false,
        }
    }
}

/// 根槽可保存的类型：任意拥有完整存储的值。函数值和借用描述符另有表示，不进入根槽。
pub(in crate::ssa) fn stores_in_slot<'m>(
    kind: impl Fn(SsaTypeId) -> Option<&'m SsaTypeKind>,
    target: SsaTypeId,
) -> bool {
    let target = match kind(target) {
        Some(SsaTypeKind::InlineNullable { inner, .. } | SsaTypeKind::NullableHandle { inner }) => {
            *inner
        }
        _ => target,
    };
    !matches!(
        kind(target),
        None | Some(
            SsaTypeKind::Unit
                | SsaTypeKind::Uninhabited
                | SsaTypeKind::SharedReference { .. }
                | SsaTypeKind::ExclusiveReference { .. }
                | SsaTypeKind::RangeView { .. }
                | SsaTypeKind::FunctionPointer { .. }
                | SsaTypeKind::CallableView { .. }
                | SsaTypeKind::ScopedOwningCallable
                | SsaTypeKind::ConcreteClosure { .. }
        )
    )
}

/// `environment` 第 `field` 个字段作为独占捕获时，根槽中值的类型。
fn exclusive_field(module: &Module, environment: SsaTypeId, field: usize) -> Option<SsaTypeId> {
    module.types.iter().find_map(|kind| match kind {
        SsaTypeKind::ConcreteClosure {
            environment: owner,
            captures,
            ..
        } if *owner == environment => captures
            .get(field)
            .filter(|capture| capture.mode == ClosureCaptureMode::Exclusive)
            .map(|capture| capture.ty),
        _ => None,
    })
}

/// 闭包布局是否持有独占捕获。
pub(in crate::ssa) fn holds_exclusive_capture(types: &[SsaTypeKind], ty: SsaTypeId) -> bool {
    matches!(types.get(ty.index()), Some(SsaTypeKind::ConcreteClosure { captures, .. })
        if captures.iter().any(|capture| capture.mode == ClosureCaptureMode::Exclusive))
}

/// 独占闭包本身又接收函数值时不能借出：接收方可以在它执行期间经实参再次进入同一环境。
pub(in crate::ssa) fn may_reenter(types: &[SsaTypeKind], closure: SsaTypeId) -> bool {
    holds_exclusive_capture(types, closure)
        && matches!(types.get(closure.index()), Some(SsaTypeKind::ConcreteClosure { signature, .. })
        if signature.parameters.iter().any(|parameter| matches!(
            types.get(parameter.semantic_type().index()),
            Some(
                SsaTypeKind::CallableView { .. }
                    | SsaTypeKind::FunctionPointer { .. }
                    | SsaTypeKind::ConcreteClosure { .. }
                    | SsaTypeKind::ScopedOwningCallable
            )
        )))
}

/// 产生 `loan` 的根槽操作。
pub(in crate::ssa) fn defining(function: &Function, loan: LoanId) -> Option<CaptureSlot> {
    let Definition::InstructionResult { instruction, .. } =
        function.entity(EntityId::Loan(loan))?.definition
    else {
        return None;
    };
    match function.instruction(instruction)?.operation {
        Operation::CaptureSlot(slot) => Some(slot),
        _ => None,
    }
}

/// 模块级身份：独占投影只能出现在闭包 thunk 的真实入口上，独占闭包不能被别的闭包捕获，也不能以可重入的
/// 形态借出。
pub(in crate::ssa) fn verify_module(module: &Module, errors: &mut Vec<VerifyError>) {
    let instructions = || module.functions.iter().flat_map(|body| &body.instructions);
    if !instructions().any(|instruction| {
        matches!(
            instruction.operation,
            Operation::CaptureSlot(CaptureSlot::Project { .. })
        )
    }) && !module
        .types
        .iter()
        .any(|kind| matches!(kind, SsaTypeKind::ExclusiveReference { .. }))
    {
        return;
    }
    let mut layouts = BTreeMap::<FunctionId, BTreeSet<SsaTypeId>>::new();
    let mut bare_entries = BTreeSet::new();
    let mut reject = |instruction: &Instruction, reason| {
        errors.push(VerifyError {
            kind: VerifyErrorKind::OperationContract { reason },
            location: VerifyLocation::Instruction(instruction.id),
            origin: Some(instruction.origin.clone()),
        });
    };
    for function in &module.functions {
        for instruction in &function.instructions {
            match instruction.operation {
                Operation::ClosureConstruct { thunk, closure, .. } => {
                    let Some((environment, captures)) = module.concrete_closure(closure) else {
                        continue;
                    };
                    layouts.entry(thunk).or_default().insert(environment);
                    if captures
                        .iter()
                        .any(|capture| holds_exclusive_capture(&module.types, capture.ty))
                    {
                        reject(
                            instruction,
                            "a closure with exclusive captures cannot be captured",
                        );
                    }
                }
                Operation::DirectCall { callee, .. }
                | Operation::BorrowCall { callee, .. }
                | Operation::RangeCall { callee, .. }
                | Operation::FunctionAddress { target: callee }
                | Operation::ContainerGenerate {
                    initializer: callee,
                    ..
                } => {
                    bare_entries.insert(callee);
                }
                Operation::CallableViewOf { source }
                    if function
                        .entity(EntityId::Loan(source))
                        .is_some_and(|entity| {
                            may_reenter(&module.types, entity.ty.semantic_type())
                        }) =>
                {
                    reject(
                        instruction,
                        "an exclusive closure that takes callables cannot be lent",
                    );
                }
                _ => {}
            }
        }
    }
    for function in &module.functions {
        for instruction in &function.instructions {
            let Operation::CaptureSlot(CaptureSlot::Project { environment, .. }) =
                instruction.operation
            else {
                continue;
            };
            let entry = function
                .blocks
                .first()
                .and_then(|entry| entry.parameters.first());
            let target = function
                .entity(EntityId::Loan(environment))
                .map(|entity| entity.ty.semantic_type());
            // 没有形成点的 thunk 不可达；有形成点时每一处都必须使用同一个环境布局。
            let checked = function.receiver.is_none()
                && entry == Some(&EntityId::Loan(environment))
                && !bare_entries.contains(&function.id)
                && layouts
                    .get(&function.id)
                    .is_none_or(|formed| formed.iter().all(|formed| Some(*formed) == target));
            if !checked {
                reject(
                    instruction,
                    "an exclusive capture is projected only from its own thunk environment",
                );
            }
        }
    }
}
