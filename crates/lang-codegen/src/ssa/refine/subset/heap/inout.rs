//! Refine admission for direct inout places and authenticated exclusive loans.
use super::*;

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
        if let Some(field) = self.inputs.inout_field(self.id(call), value, parameter) {
            let owner_ready = if field.narrowed.is_some() {
                self.view_symbols.contains(&field.owner)
                    && self.owned_proof(field.owner)
                    && !self.is_map_remove_symbol(field.owner)
                    && !self.owner_lent_across(self.id(call), field.owner)
            } else {
                matches!(
                    self.parameter_mode(field.owner),
                    None | Some(ParameterMode::Value | ParameterMode::Inout)
                )
            };
            return self.known.contains(&field.owner)
                && owner_ready
                && self.class_field(field.owner_ty, field.field)
                && self.storage_type(field.target);
        }
        if let Some(field) = self
            .inputs
            .receiver_field_projection(self.id(call), value, parameter)
        {
            return self.class_field(field.owner_type, field.field)
                && self.storage_type(self.c(parameter));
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
        call: lang_frontend::type_checking::UnitExpressionId,
        owner: lang_frontend::name_resolution::UnitSymbolId,
    ) -> bool {
        use lang_frontend::ownership_checking::{
            LoanKind, UnitLoanTarget, UnitReceiverOwnershipTarget,
        };
        let expressions = self.inputs.parsed.ast().expressions();
        let Ok(at) = expressions.get(call.expression()).map(|node| node.span()) else {
            return true;
        };
        let covers = |other: lang_frontend::type_checking::UnitExpressionId| {
            other.source_unit() == call.source_unit()
                && expressions.get(other.expression()).is_ok_and(|node| {
                    node.span().start() <= at.start() && at.end() <= node.span().end()
                })
        };
        self.inputs.owned.loans().iter().any(|loan| {
            matches!(loan.target(), UnitLoanTarget::Place(place) if place.root() == owner)
                && !(loan.call() == call && loan.kind() == LoanKind::Exclusive)
                && covers(loan.call())
        }) || expressions.iter().any(|(expression, _)| {
            let id = self.id(expression);
            covers(id)
                && self.inputs.owned.receiver_fact(id).is_some_and(|fact| {
                    matches!(fact.target(), UnitReceiverOwnershipTarget::Place(place)
                        if place.root() == owner)
                })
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
