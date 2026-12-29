//! Refine admission for direct inout places and authenticated exclusive loans.
use super::*;
use lang_frontend::{
    ownership_checking::{
        LoanKind, UnitLoanFact, UnitLoanTarget, UnitOwnershipPlace, UnitReceiverOwnershipFact,
        UnitReceiverOwnershipTarget,
    },
    type_checking::{UnitAggregateProjectionReceiver, UnitCallReceiverOrigin, UnitExpressionId},
};

impl Checker<'_, '_> {
    /// `&x` for an `Inout` parameter: a known local with supported storage, or an `Inout`
    /// parameter passed on, whose exclusive loan the ownership facts publish.
    pub(in crate::ssa::refine::subset) fn inout_argument(
        &mut self,
        call: ExpressionId,
        value: ExpressionId,
        parameter: UnitTypeId,
    ) -> bool {
        self.migrated = true;
        if let Some(element) = self
            .inputs
            .inout_element_argument(self.id(call), value, parameter)
        {
            return self.storage_type(parameter)
                && self.parameter_mode(element.owner) != Some(ParameterMode::Borrow)
                && self.named_container_binding(element.receiver, element.container)
                    == Some(element.owner)
                && self.is_int_index(element.index)
                && self.expression(element.index);
        }
        if let Some(field) = self
            .inputs
            .owned_inout_field(self.id(call), value, parameter)
        {
            let owner_ready = if field.narrowed.is_some() {
                self.view_symbols.contains(&field.owner)
                    && self.owned_proof(field.owner)
                    && !self.is_map_remove_symbol(field.owner)
                    && !self.owner_lent_across(self.id(call), field.owner)
            } else {
                matches!(
                    self.parameter_mode(field.owner),
                    None | Some(ParameterMode::Value)
                )
            };
            return self.known.contains(&field.owner)
                && owner_ready
                && self.class_field(field.owner_ty, field.field)
                && self.storage_type(field.target);
        }
        if self.inputs.is_field_projection(value) {
            return self.mutable_field_projection(value, parameter)
                && self.storage_type(parameter)
                && self.inputs.lent_exclusively(self.id(call), self.id(value))
                && self.field_path_unshared(self.id(call), value);
        }
        let Some(symbol) = self.direct_place_symbol(value) else {
            return false;
        };
        let (call, value_id) = (self.id(call), self.id(value));
        let typed = self.inputs.typed;
        self.known.contains(&symbol)
            && matches!(
                self.parameter_mode(symbol),
                None | Some(ParameterMode::Inout)
            )
            && typed.non_null_use(value_id).is_none()
            && self.symbol_type(symbol).is_some_and(|ty| {
                self.storage_type(ty) && self.expression_type_of(value_id) == Some(ty)
            })
            && (self.inputs.owned.loans().iter().any(|loan| {
                loan.call() == call
                    && loan.argument() == value_id
                    && loan.kind() == lang_frontend::ownership_checking::LoanKind::Exclusive
                    && matches!(loan.target(), lang_frontend::ownership_checking::UnitLoanTarget::Place(place)
                        if place.is_root() && place.root() == symbol)
            }) || self.inputs.owned.receiver_fact(call).is_some_and(|fact| {
                fact.source()
                    == lang_frontend::type_checking::UnitCallReceiverOrigin::Expression(value_id)
                    && fact.kind()
                        == lang_frontend::ownership_checking::UnitReceiverOwnershipKind::ExclusiveLoan
                    && matches!(fact.target(), lang_frontend::ownership_checking::UnitReceiverOwnershipTarget::Place(place)
                        if place.is_root() && place.root() == symbol)
            }))
    }

    /// 判空后的 `owner` 在 `call` 期间须整体取出，因此覆盖该调用的其他借用都不得经过它：
    /// 同一调用的其他独占字段实参除外，它们共用取出的载荷。
    fn owner_lent_across(
        &self,
        call: UnitExpressionId,
        owner: lang_frontend::name_resolution::UnitSymbolId,
    ) -> bool {
        self.inputs.owned.loans().iter().any(|loan| {
            matches!(loan.target(), UnitLoanTarget::Place(place) if place.root() == owner)
                && !(loan.call() == call && loan.kind() == LoanKind::Exclusive)
                && self.covers_call(loan.call(), call)
        }) || self.covering_receivers(call).any(|fact| {
            matches!(fact.target(), UnitReceiverOwnershipTarget::Place(place)
                if place.root() == owner)
        })
    }

    /// `outer` 是 `call` 本身，或在 `call` 执行期间仍未完成的外层表达式。
    fn covers_call(&self, outer: UnitExpressionId, call: UnitExpressionId) -> bool {
        let expressions = self.inputs.parsed.ast().expressions();
        outer.source_unit() == call.source_unit()
            && match (
                expressions.get(outer.expression()),
                expressions.get(call.expression()),
            ) {
                (Ok(outer), Ok(call)) => {
                    outer.span().start() <= call.span().start()
                        && call.span().end() <= outer.span().end()
                }
                _ => true,
            }
    }

    fn covering_receivers(
        &self,
        call: UnitExpressionId,
    ) -> impl Iterator<Item = &UnitReceiverOwnershipFact> {
        self.inputs
            .parsed
            .ast()
            .expressions()
            .iter()
            .map(move |(expression, _)| self.id(expression))
            .filter(move |&outer| self.covers_call(outer, call))
            .filter_map(move |outer| self.inputs.owned.receiver_fact(outer))
    }

    /// `this` 或 `inout` 形参的直接字段只借出该字段，与同一对象的其他字段互不影响。其余字段链须
    /// 独占借用根或中间对象，因此覆盖该调用的借用除它自己外都不得经过同一个根。
    fn field_path_unshared(&self, call: UnitExpressionId, value: ExpressionId) -> bool {
        let mut depth = 0;
        let mut owner = value;
        // `None` 表示根是当前接收者；它的字段在所有权事实中直接以字段符号为根。
        let root = loop {
            let step = self
                .inputs
                .typed
                .aggregate_projection(self.id(self.ungrouped(owner)));
            match step.map(|step| step.receiver()) {
                Some(UnitAggregateProjectionReceiver::Expression(receiver)) => {
                    depth += 1;
                    owner = receiver.expression();
                }
                Some(UnitAggregateProjectionReceiver::This(_)) => {
                    depth += 1;
                    break None;
                }
                None => break self.reference(self.ungrouped(owner)),
            }
        };
        let lent_root =
            root.is_none_or(|root| self.parameter_mode(root) == Some(ParameterMode::Inout));
        if depth == 1 && lent_root {
            return true;
        }
        let shares = |place: &UnitOwnershipPlace| match root {
            Some(root) => place.root() == root,
            None => !self.known.contains(&place.root()),
        };
        let argument = self.id(value);
        // 可复制的共享实参先复制再传，独占借用取得时已不再经过原字段。
        let copied = |loan: &UnitLoanFact| {
            loan.kind() == LoanKind::Shared
                && self
                    .expression_type_of(loan.argument())
                    .is_some_and(|ty| self.copyability_of(ty) == Copyability::Copyable)
        };
        !self.inputs.owned.loans().iter().any(|loan| {
            let itself = loan.call() == call && loan.argument() == argument;
            !itself
                && !copied(loan)
                && match loan.target() {
                    UnitLoanTarget::Place(place) => shares(place),
                    UnitLoanTarget::This(_) => root.is_none(),
                    UnitLoanTarget::Temporary(_) => false,
                }
                && self.covers_call(loan.call(), call)
        }) && !self.covering_receivers(call).any(|fact| {
            fact.source() != UnitCallReceiverOrigin::Expression(argument)
                && match fact.target() {
                    UnitReceiverOwnershipTarget::Place(place) => shares(place),
                    UnitReceiverOwnershipTarget::This(_) => root.is_none(),
                    _ => false,
                }
        })
    }

    pub(in crate::ssa::refine::subset) fn direct_place_symbol(
        &self,
        mut expression: ExpressionId,
    ) -> Option<lang_frontend::name_resolution::UnitSymbolId> {
        loop {
            let node = self
                .inputs
                .parsed
                .ast()
                .expressions()
                .get(expression)
                .ok()?;
            match node.payload() {
                Expression::Name => return self.reference(expression),
                Expression::This if self.inputs.receiver.is_none() => {
                    return self.reference(expression);
                }
                Expression::Group { expression: inner } => expression = *inner,
                _ => return None,
            }
        }
    }
}
