//! Completed owned temporary parents of copied fields have one final read boundary.
//! SPEC-0954：`call()?.field` 的可空 class 临时值同样在 receiver 完成后析构一次；
//! 包装为空时析构不触及载荷。
use super::*;
use crate::type_checking::{
    CallableResultSource, NominalKind, UnitAggregateProjectionKind, UnitCallTarget,
    UnitConstructionTarget,
};

impl DropPlanner<'_, '_> {
    /// `xs[i].id`：容器所有者存活到字段复制完成，最后一次使用的清理落在成员表达式之后，
    /// 不落在下标表达式之后。作借用操作数时由消费者在运算或调用完成后清理。
    #[inline(never)]
    pub(super) fn element_copy_field(
        &mut self,
        field: ExpressionId,
        read: super::super::element_field_read::ElementFieldRead,
        usage: DropExpressionUse,
        state: &mut ValueState,
    ) -> Result<bool, OwnershipCheckingError> {
        if !self.expression(read.element, DropExpressionUse::Place, state)? {
            return Ok(false);
        }
        if usage != DropExpressionUse::Place
            && !self.liveness.expression_after[field.index()].contains(&read.root)
        {
            self.drop_named_asap(PlannerDropPoint::AfterExpression(field), read.root, state);
        }
        Ok(true)
    }

    /// 插值操作数需要保留到整个字符串拼好的 MoveOnly 临时值：操作数本身，或
    /// `mk().label.text` 这类只借用字段时的临时父对象（SPEC-1371）。Copyable 字段在读取后
    /// 即由 [`Self::drop_copied_field_owner`] 清理父对象，不在此登记。
    pub(super) fn interpolated_temporary(
        &self,
        operand: ExpressionId,
    ) -> Result<Option<ExpressionId>, OwnershipCheckingError> {
        if self.is_move_only_temporary(operand) {
            return Ok(Some(operand));
        }
        let typed = self.checker.typed;
        if !typed
            .expression_type(self.checker.unit_expression(operand))
            .is_some_and(|ty| typed.copyability(ty) == Copyability::MoveOnly)
        {
            return Ok(None);
        }
        self.temporary_field_parent(operand)
    }

    /// `mk().f` 的自有临时父对象。操作数按地址求值（`Place`）时父对象不在字段读取处清理，
    /// 由使用字段的运算负责登记。
    pub(super) fn temporary_field_parent(
        &self,
        field: ExpressionId,
    ) -> Result<Option<ExpressionId>, OwnershipCheckingError> {
        Ok(self
            .checker
            .temporary_field_owner(field)?
            .map(|owner| owner.expression())
            .filter(|owner| self.is_move_only_temporary(*owner)))
    }

    /// `mk()[i]` 的临时容器，或 `mk().xs[i]` 的临时父对象；存活到元素读出。
    pub(super) fn indexed_temporary(
        &self,
        element: ExpressionId,
        receiver: ExpressionId,
    ) -> Result<Option<ExpressionId>, OwnershipCheckingError> {
        Ok(match self.checker.temporary_element_owner(element)? {
            Some(owner) => Some(owner.expression()),
            None => self.temporary_field_parent(receiver)?,
        })
    }

    /// `call()?.size`、`call()?.length` 只读取长度；调用得到的容器或文本在读取后析构一次。
    fn drop_measured_temporary(
        &mut self,
        receiver: ExpressionId,
    ) -> Result<(), OwnershipCheckingError> {
        let nodes = self.checker.parsed.ast().expressions();
        let mut owner = receiver;
        while let Expression::Group { expression } = nodes.get(owner)?.payload() {
            owner = *expression;
        }
        let node = nodes.get(owner)?;
        if matches!(node.payload(), Expression::Call { .. }) && self.is_move_only_temporary(owner) {
            self.push_fact(PlannerDropFact::new(
                PlannerDropPoint::AfterExpression(receiver),
                PlannerDropTarget::Temporary(owner),
                node.span(),
            ));
        }
        Ok(())
    }

    /// Elvis、`if`、`when`、`!!` 与 `?` 选出的值由该表达式独占，读完字段后与调用结果一样析构一次。
    fn is_joined_value(&self, expression: ExpressionId) -> Result<bool, OwnershipCheckingError> {
        let node = self.checker.parsed.ast().expressions().get(expression)?;
        Ok(matches!(
            node.payload(),
            Expression::If { .. }
                | Expression::When { .. }
                | Expression::NonNullAssert { .. }
                | Expression::Propagate { .. }
                | Expression::Binary {
                    operator: crate::parser::BinaryOperator::Elvis,
                    ..
                }
        ))
    }

    pub(super) fn drop_copied_field_owner(
        &mut self,
        field: ExpressionId,
        receiver: ExpressionId,
    ) -> Result<(), OwnershipCheckingError> {
        let typed = self.checker.typed;
        let unit_field = self.checker.unit_expression(field);
        let mut constructor = receiver;
        // 安全成员读取支持可空与不可空临时 receiver，均在 receiver 完成后析构一次。
        let (field_type, nullable_receiver) =
            if let Some(projection) = typed.aggregate_projection(unit_field) {
                if projection.kind() != UnitAggregateProjectionKind::Field {
                    return Ok(());
                }
                // `make().child.x`：child 仍归父对象所有，读完叶子后清理整个父对象。可复制的
                // 中间值在它自己的读取处已清理过父对象。
                if typed
                    .expression_type(self.checker.unit_expression(receiver))
                    .is_some_and(|ty| typed.copyability(ty) == Copyability::MoveOnly)
                    && let Some(parent) = self.checker.temporary_field_owner(receiver)?
                {
                    constructor = parent.expression();
                }
                (projection.ty(), false)
            } else if let Some(safe) = typed.safe_member(unit_field) {
                // `make().child?.x` 只借用 child。判空的是字段，清理的是完整的非空父对象。
                if self.checker.expression_nominal_kind(receiver) == Some(NominalKind::Class)
                    && let Some(parent) = self.checker.temporary_field_owner(receiver)?
                {
                    constructor = parent.expression();
                    (safe.field_type(), false)
                } else {
                    (safe.field_type(), safe.receiver_type() != safe.inner_type())
                }
            } else if let Some(size) = typed.safe_size(unit_field) {
                // `make().xs?.size` 同样只借用 xs，读完长度后清理完整的父对象。
                if typed.copyability(size.receiver_type()) == Copyability::MoveOnly
                    && let Some(parent) = self.checker.temporary_field_owner(receiver)?
                {
                    constructor = parent.expression();
                    (size.result_type(), false)
                } else {
                    return self.drop_measured_temporary(receiver);
                }
            } else {
                return Ok(());
            };
        if typed.copyability(field_type) != Copyability::Copyable {
            return Ok(());
        }
        while let Expression::Group { expression } = self
            .checker
            .parsed
            .ast()
            .expressions()
            .get(constructor)?
            .payload()
        {
            constructor = *expression;
        }
        let declaration = if nullable_receiver {
            // 可空结果来自声明、方法或函数值的调用（含链式 `a?.next()?.field`）。
            let unit = self.checker.unit_expression(constructor);
            let Some(call) = typed.call(unit) else {
                return Ok(());
            };
            if !matches!(
                call.target(),
                UnitCallTarget::Declaration(_)
                    | UnitCallTarget::Symbol(_)
                    | UnitCallTarget::FunctionValue
            ) || call.result_source() != CallableResultSource::Owned
            {
                return Ok(());
            }
            let Some(UnitTypeKind::Nullable(inner)) = typed
                .expression_type(unit)
                .and_then(|ty| typed.types().get(ty))
            else {
                return Ok(());
            };
            let Some(UnitTypeKind::Nominal { declaration, .. }) = typed.types().get(*inner) else {
                return Ok(());
            };
            *declaration
        } else if let Some(descriptor) = self
            .checker
            .construction_descriptors
            .get(&self.checker.unit_expression(constructor))
        {
            let UnitConstructionTarget::Nominal(declaration) = descriptor.target() else {
                return Ok(());
            };
            declaration
        } else {
            let unit = self.checker.unit_expression(constructor);
            let owned = match self.checker.typed.call(unit) {
                Some(call) => {
                    matches!(
                        call.target(),
                        UnitCallTarget::Declaration(_)
                            | UnitCallTarget::Symbol(_)
                            | UnitCallTarget::FunctionValue
                    ) && call.result_source() == CallableResultSource::Owned
                }
                None => self.is_joined_value(constructor)?,
            };
            if !owned {
                return Ok(());
            }
            let Some(UnitTypeKind::Nominal { declaration, .. }) = self
                .checker
                .typed
                .expression_type(unit)
                .and_then(|ty| self.checker.typed.types().get(ty))
            else {
                return Ok(());
            };
            *declaration
        };
        if !self.is_move_only_temporary(constructor)
            || !self
                .checker
                .typed
                .signatures()
                .declaration(declaration)
                .and_then(|signature| signature.nominal())
                .is_some_and(|nominal| {
                    matches!(nominal.kind(), NominalKind::Class | NominalKind::ValueClass)
                })
        {
            return Ok(());
        }
        self.push_fact(PlannerDropFact::new(
            PlannerDropPoint::AfterExpression(receiver),
            PlannerDropTarget::Temporary(constructor),
            self.checker
                .parsed
                .ast()
                .expressions()
                .get(constructor)?
                .span(),
        ));
        Ok(())
    }
}
