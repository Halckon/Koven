//! Exact shared-loan proofs for arguments lent to one selected call.
use super::*;

impl RefineInputs<'_> {
    pub(in crate::ssa::refine) fn string_borrow_adaptation(
        &self,
        argument: UnitExpressionId,
        parameter: UnitTypeId,
    ) -> bool {
        let Some(UnitTypeKind::Nullable(inner)) = self.typed.types().get(parameter) else {
            return false;
        };
        matches!(
            self.typed.types().get(*inner),
            Some(UnitTypeKind::Builtin(
                lang_frontend::type_checking::BuiltinType::String
            ))
        ) && self
            .typed
            .expression_type(argument)
            .and_then(|ty| self.concrete(ty))
            == Some(*inner)
    }

    /// `T` 与 `T?` 使用同一存储布局（空即空指针），借用时只需改变视图类型。
    /// `String`、顺序容器与普通类满足；`Map` 与枚举的可空值另带标志，不在此列。
    pub(in crate::ssa::refine) fn niche_borrow_adaptation(
        &self,
        argument: UnitExpressionId,
        parameter: UnitTypeId,
    ) -> bool {
        use lang_frontend::type_checking::{IntrinsicTypeConstructor, NominalKind};
        if self.string_borrow_adaptation(argument, parameter) {
            return true;
        }
        let types = self.typed.types();
        let Some(UnitTypeKind::Nullable(inner)) = types.get(parameter) else {
            return false;
        };
        let niche = match types.get(*inner) {
            Some(UnitTypeKind::Intrinsic { constructor, .. }) => matches!(
                constructor,
                IntrinsicTypeConstructor::List
                    | IntrinsicTypeConstructor::MutableList
                    | IntrinsicTypeConstructor::Array
            ),
            Some(UnitTypeKind::Nominal { declaration, .. }) => self
                .typed
                .signatures()
                .declaration(*declaration)
                .and_then(|signature| signature.nominal())
                .is_some_and(|nominal| nominal.kind() == NominalKind::Class),
            _ => false,
        };
        niche
            && self
                .typed
                .expression_type(argument)
                .and_then(|ty| self.concrete(ty))
                == Some(*inner)
    }

    /// `f(s)` 把 `T` 借给 `T?` 形参。同布局的直接改视图；含资源的值类、枚举与 `Map` 的可空值
    /// 另带存在位，借出的是调用期间有效的栈上视图，所以调用不得返回由它派生的借用（SPEC-1525）。
    pub(in crate::ssa::refine) fn nullable_borrow_adaptation(
        &self,
        call: UnitExpressionId,
        argument: UnitExpressionId,
        parameter: UnitTypeId,
    ) -> bool {
        use lang_frontend::type_checking::{
            CallableResultSource, IntrinsicTypeConstructor, NominalKind,
        };
        if self.niche_borrow_adaptation(argument, parameter) {
            return true;
        }
        let types = self.typed.types();
        let Some(UnitTypeKind::Nullable(inner)) = types.get(parameter) else {
            return false;
        };
        let tagged = match types.get(*inner) {
            Some(UnitTypeKind::Intrinsic { constructor, .. }) => matches!(
                constructor,
                IntrinsicTypeConstructor::Map | IntrinsicTypeConstructor::MutableMap
            ),
            Some(UnitTypeKind::Nominal { declaration, .. }) => self
                .typed
                .signatures()
                .declaration(*declaration)
                .and_then(|signature| signature.nominal())
                .is_some_and(|nominal| {
                    matches!(
                        nominal.kind(),
                        NominalKind::ValueClass | NominalKind::EnumClass
                    )
                }),
            _ => false,
        };
        tagged
            && self.typed.copyability(*inner) == Copyability::MoveOnly
            && self
                .typed
                .expression_type(argument)
                .and_then(|ty| self.concrete(ty))
                == Some(*inner)
            && self
                .typed
                .call(call)
                .is_some_and(|call| call.result_source() == CallableResultSource::Owned)
    }

    /// 安全成员的 receiver 是调用得到的自有临时值，且恰由该读取之后的清理事实析构。
    pub(in crate::ssa::refine) fn temporary_receiver(
        &self,
        receiver: UnitExpressionId,
        root: ExpressionId,
    ) -> bool {
        let id = UnitExpressionId::new(self.source_unit, root);
        self.parsed
            .ast()
            .expressions()
            .get(root)
            .is_ok_and(|node| matches!(node.payload(), Expression::Call { .. }))
            && self.typed.expression_category(id)
                == Some(lang_frontend::type_checking::ExpressionCategory::Temporary)
            && self.owned.drops().iter().any(|drop| {
                drop.point() == UnitDropPoint::AfterExpression(receiver)
                    && drop.target() == UnitDropTarget::Temporary(id)
            })
    }

    /// 借给 `parameter` 时实际取得借用的类型：`T -> T?` 先借 `T`，再改成可空视图。
    pub(in crate::ssa::refine) fn lent_borrow_type(
        &self,
        call: UnitExpressionId,
        argument: UnitExpressionId,
        parameter: UnitTypeId,
    ) -> UnitTypeId {
        match self.typed.types().get(parameter) {
            Some(UnitTypeKind::Nullable(inner))
                if self.nullable_borrow_adaptation(call, argument, parameter) =>
            {
                *inner
            }
            _ => parameter,
        }
    }

    /// `T?` 查询键可原地借出的名字；`true` 表示名字本身声明为 `T?`，此处已判空，
    /// `false` 表示它是与 `T?` 同布局的 `T`。
    pub(in crate::ssa::refine) fn nullable_query_key(
        &self,
        key: ExpressionId,
        key_type: UnitTypeId,
    ) -> Option<(UnitSymbolId, bool)> {
        let nodes = self.parsed.ast().expressions();
        let mut root = key;
        while let Expression::Group { expression } = nodes.get(root).ok()?.payload() {
            root = *expression;
        }
        let node = nodes.get(root).ok()?;
        let id = UnitExpressionId::new(self.source_unit, root);
        if !matches!(node.payload(), Expression::Name)
            || self.scoped_when_use(id).is_some()
            || self
                .constant_owned
                .is_some_and(|owned| owned.materialization_at(id).is_some())
        {
            return None;
        }
        let span = node.span();
        let symbol = *self.references.get(&(span.start(), span.end()))?;
        if let Some(fact) = self.typed.non_null_use(id) {
            return (fact.symbol() == symbol
                && self.concrete(fact.declared_type()) == Some(key_type))
            .then_some((symbol, true));
        }
        (self.typed.expression_category(id) == Some(ExpressionCategory::Place)
            && self.niche_borrow_adaptation(id, key_type))
        .then_some((symbol, false))
    }

    /// The selected call lends either the named root or a borrow binding's proven origin.
    pub(in crate::ssa::refine) fn nullable_place_borrow(
        &self,
        call: UnitExpressionId,
        argument: UnitExpressionId,
        symbol: UnitSymbolId,
        parameter: UnitTypeId,
    ) -> bool {
        self.nullable_borrow_adaptation(call, argument, parameter)
            && self.typed.expression_category(argument) == Some(ExpressionCategory::Place)
            && self.owned.loans().iter().any(|loan| {
                loan.call() == call
                    && loan.argument() == argument
                    && loan.kind() == LoanKind::Shared
                    && (matches!(loan.target(), UnitLoanTarget::Place(place)
                        if place.is_root() && place.root() == symbol)
                        || self
                            .owned
                            .borrow_results()
                            .bindings()
                            .iter()
                            .any(|binding| {
                                binding.binding() == symbol && binding.origin() == loan.target()
                            }))
            })
    }

    /// Qualifies the shared field loan and the complete temporary that the call must clean up.
    pub(in crate::ssa::refine) fn temporary_field_argument(
        &self,
        call: UnitExpressionId,
        operand: ExpressionId,
        parameter: UnitTypeId,
    ) -> Option<(ExpressionId, bool)> {
        if call.source_unit() != self.source_unit {
            return None;
        }
        let nodes = self.parsed.ast().expressions();
        let argument = UnitExpressionId::new(self.source_unit, operand);
        let mut field = operand;
        let parent = 'projection: loop {
            while let Expression::Group { expression } = nodes.get(field).ok()?.payload() {
                field = *expression;
            }
            let id = UnitExpressionId::new(self.source_unit, field);
            let projection = self.typed.aggregate_projection(id)?;
            let UnitAggregateProjectionReceiver::Expression(mut receiver) = projection.receiver()
            else {
                return None;
            };
            if projection.expression() != id
                || projection.kind() != UnitAggregateProjectionKind::Field
                || receiver.source_unit() != self.source_unit
            {
                return None;
            }
            let receiver_ty = self.concrete(self.typed.expression_type(receiver)?)?;
            let UnitTypeKind::Nominal { declaration, .. } = self.typed.types().get(receiver_ty)?
            else {
                return None;
            };
            let kind = self
                .typed
                .signatures()
                .declaration(*declaration)?
                .nominal()?
                .kind();
            if !matches!(kind, NominalKind::Class | NominalKind::ValueClass) {
                return None;
            }
            loop {
                if self.typed.expression_category(receiver) == Some(ExpressionCategory::Temporary) {
                    break 'projection receiver;
                }
                let Expression::Group { expression } =
                    nodes.get(receiver.expression()).ok()?.payload()
                else {
                    break;
                };
                receiver = UnitExpressionId::new(self.source_unit, *expression);
            }
            field = receiver.expression();
        };
        let loan = self.owned.loans().iter().find(|loan| {
            loan.call() == call && loan.argument() == argument && loan.kind() == LoanKind::Shared
        })?;
        let UnitLoanTarget::Temporary(target) = loan.target() else {
            return None;
        };
        let actual = self.concrete(self.typed.expression_type(argument)?)?;
        // MoveOnly 字段以同布局的可空视图借出，父对象仍保留到调用返回（SPEC-1569）。
        let widened = self.niche_borrow_adaptation(argument, parameter);
        let copied = actual != parameter && !widened;
        if copied
            && (*target != argument
                || self.typed.copyability(actual) != Copyability::Copyable
                || !matches!(self.typed.types().get(parameter), Some(UnitTypeKind::Nullable(inner)) if *inner == actual))
        {
            return None;
        }
        if !copied && *target != parent {
            return None;
        }
        // A completed prefix still evaluates the parent. An Abort path has no drop fact,
        // and neither does a callee that never returns: it takes the parent with it.
        if (self.owned.call_may_dispatch(call) == Some(false)
            || self.typed.expression_falls_through(call) == Some(false))
            && self.owned.call_argument_completed(argument)
        {
            return Some((parent.expression(), copied));
        }
        let call_span = nodes.get(call.expression()).ok()?.span();
        let operand_span = nodes.get(operand).ok()?.span();
        self.owned
            .drops()
            .iter()
            .any(|drop| {
                drop.target() == UnitDropTarget::Temporary(parent)
                    && match drop.point() {
                        UnitDropPoint::CallReturn(id) => id == call,
                        UnitDropPoint::ControlTransfer(id) => {
                            id.source_unit() == self.source_unit
                                && nodes.get(id.expression()).is_ok_and(|node| {
                                    let span = node.span();
                                    operand_span.end() <= span.start()
                                        && span.end() <= call_span.end()
                                })
                        }
                        _ => false,
                    }
            })
            .then_some((parent.expression(), copied))
    }
}
