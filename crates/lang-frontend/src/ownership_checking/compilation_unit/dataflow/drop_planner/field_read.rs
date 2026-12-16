//! Completed owned temporary parents of copied fields have one final read boundary.
//! SPEC-0954：`call()?.field` 的可空 class 临时值同样在 receiver 完成后析构一次；
//! 包装为空时析构不触及载荷。
use super::*;
use crate::type_checking::{
    CallableResultSource, NominalKind, UnitAggregateProjectionKind, UnitCallTarget,
    UnitConstructionTarget,
};

impl DropPlanner<'_, '_> {
    pub(super) fn drop_copied_field_owner(
        &mut self,
        field: ExpressionId,
        receiver: ExpressionId,
    ) -> Result<(), OwnershipCheckingError> {
        let typed = self.checker.typed;
        let unit_field = self.checker.unit_expression(field);
        // 安全成员读取只在可空 receiver 上计入：不可空 receiver 不分支，留给既有路径。
        let (field_type, nullable_receiver) =
            if let Some(projection) = typed.aggregate_projection(unit_field) {
                if projection.kind() != UnitAggregateProjectionKind::Field {
                    return Ok(());
                }
                (projection.ty(), false)
            } else if let Some(safe) = typed.safe_member(unit_field) {
                if safe.receiver_type() == safe.inner_type() {
                    return Ok(());
                }
                (safe.field_type(), true)
            } else {
                return Ok(());
            };
        if typed.copyability(field_type) != Copyability::Copyable {
            return Ok(());
        }
        let mut constructor = receiver;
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
            // 可空结果只来自声明调用；构造表达式本身从不可空。
            let unit = self.checker.unit_expression(constructor);
            let Some(call) = typed.call(unit) else {
                return Ok(());
            };
            if !matches!(call.target(), UnitCallTarget::Declaration(_))
                || call.receiver().is_some()
                || call.result_source() != CallableResultSource::Owned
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
            let Some(call) = self.checker.typed.call(unit) else {
                return Ok(());
            };
            if !matches!(call.target(), UnitCallTarget::Declaration(_))
                || call.receiver().is_some()
                || call.result_source() != CallableResultSource::Owned
            {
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
                .is_some_and(|nominal| nominal.kind() == NominalKind::Class)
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
