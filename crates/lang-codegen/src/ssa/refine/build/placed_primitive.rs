//! SPEC-1575：`replace`、`swap` 的操作数是容器元素、元素之内的字段、多层字段或值类字段。
//!
//! 下标按源码次序求值一次并立即检查边界，其余操作数就绪后才独占各位置；交换之后没有剩余的借用。
//! 具名绑定、自有对象的直接字段等单层形状仍走原有专用路径。
use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::UnitDropPoint,
    parser::CallArgument,
    source::Span,
    type_checking::{OwnershipPrimitiveKind, UnitExpressionId, UnitTypeId},
};

use super::{
    Builder, Lowered,
    element_field::ReceiverAddress,
    inline_place::{LoanSource, Reach},
    value::field::OwnerLoan,
};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, SsaTypeId},
    refine::body::{ROp, Slot},
};

impl Builder<'_, '_> {
    /// 操作数不全是具名绑定的 `replace` 与 `swap`；其余形状返回 `None`。
    pub(super) fn projected_primitive(
        &mut self,
        call: UnitExpressionId,
        kind: OwnershipPrimitiveKind,
        arguments: &[CallArgument],
        (value_type, target): (UnitTypeId, SsaTypeId),
        span: Span,
    ) -> Result<Option<Lowered>, LoweringError> {
        if self.inputs.placed_primitive(call, arguments) {
            return self
                .placed_primitive(call, kind, arguments, (value_type, target), span)
                .map(Some);
        }
        if let Some(operands) = self.inputs.projected_swap(call, arguments) {
            return self
                .swap_projected(call, operands, value_type, target, span)
                .map(Some);
        }
        let [_, replacement] = arguments else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        if let Some(element) = self.inputs.inout_array_element_replace(call, arguments) {
            let replacement = replacement.value;
            return self
                .replace_inout_array_element(call, element, replacement, value_type, target, span)
                .map(Some);
        }
        let Some(place) = self.inputs.borrowed_replace(call, arguments) else {
            return Ok(None);
        };
        self.replace_borrowed(call, place, replacement, value_type, target, span)
            .map(Some)
    }

    fn placed_primitive(
        &mut self,
        call: UnitExpressionId,
        kind: OwnershipPrimitiveKind,
        arguments: &[CallArgument],
        (value_type, target): (UnitTypeId, SsaTypeId),
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let [first, second] = arguments else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let Some(first_address) = self.receiver_address(first.value, span)? else {
            return Ok(Lowered::Diverged);
        };
        let result = match kind {
            OwnershipPrimitiveKind::Replace => {
                let Some(value) = self.required_element(second.value)? else {
                    return Ok(Lowered::Diverged);
                };
                let value = self.adapt(value, second.value, value_type)?;
                self.deliver(second.value);
                // 交换后这个 `Slot` 装着旧值，不能与仍在使用的绑定共用。
                let op = if self.move_only(value_type) {
                    ROp::Alias { source: value }
                } else {
                    ROp::Copy { source: value }
                };
                let held = self.value(op, EntityType::Value(target), span)?;
                let (mut loans, reach) =
                    self.placed_operand(call, first.value, &first_address, &mut Vec::new(), span)?;
                self.exchange_reach(&mut loans, Reach::Owned(held), reach, target, span)?;
                self.end_owner_loans(loans, span)?;
                Lowered::Value(held)
            }
            OwnershipPrimitiveKind::Swap => {
                let Some(second_address) = self.receiver_address(second.value, span)? else {
                    return Ok(Lowered::Diverged);
                };
                let outer = self.held_containers.len();
                let mut containers = Vec::new();
                let (mut loans, left) =
                    self.placed_operand(call, first.value, &first_address, &mut containers, span)?;
                let (others, right) = self.placed_operand(
                    call,
                    second.value,
                    &second_address,
                    &mut containers,
                    span,
                )?;
                self.held_containers.truncate(outer);
                loans.extend(others);
                self.exchange_reach(&mut loans, left, right, target, span)?;
                self.end_owner_loans(loans, span)?;
                self.end_owner_loans(containers, span)?;
                Lowered::Unit
            }
        };
        self.drops(UnitDropPoint::CallReturn(call))?;
        Ok(result)
    }

    /// 独占一个操作数的位置。两个操作数在同一字段容器中时，容器只独占一次，记入 `containers`。
    fn placed_operand(
        &mut self,
        call: UnitExpressionId,
        operand: ExpressionId,
        address: &ReceiverAddress,
        containers: &mut Vec<OwnerLoan>,
        span: Span,
    ) -> Result<(Vec<OwnerLoan>, Reach), LoweringError> {
        if let Some(address) = &address.0 {
            if self.inputs.lends_beside(call, operand) {
                containers.extend(self.hold_call_container(address.0.container, span)?);
            }
            return self.element_place(address, span);
        }
        if self.field_projection(operand).is_some() {
            return self.reach_chain(operand, true, span);
        }
        let symbol = self.named_container_symbol(operand, span)?;
        self.end_views_of(symbol, span)?;
        self.forget_narrowing(symbol);
        let reach = match self.inout_loan(symbol) {
            Some(loan) => Reach::Lent {
                loan,
                source: Some(LoanSource::Parameter(loan)),
            },
            None => Reach::Owned(
                *self
                    .bindings
                    .get(&symbol)
                    .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?,
            ),
        };
        Ok((Vec::new(), reach))
    }

    /// 交换两个互不重叠的位置；`loans` 中直指位置的独占借用随交换结束。
    fn exchange_reach(
        &mut self,
        loans: &mut Vec<OwnerLoan>,
        left: Reach,
        right: Reach,
        target: SsaTypeId,
        span: Span,
    ) -> Result<(), LoweringError> {
        match (left, right) {
            (Reach::Owned(left), Reach::Owned(right)) => {
                let ty = EntityType::Value(target);
                let old_left = self.value(ROp::Alias { source: left }, ty, span)?;
                let old_right = self.value(ROp::Alias { source: right }, ty, span)?;
                self.push(ROp::Alias { source: old_right }, vec![left], span)?;
                self.push(ROp::Alias { source: old_left }, vec![right], span)
            }
            (Reach::Owned(slot), Reach::Lent { loan, source })
            | (Reach::Lent { loan, source }, Reach::Owned(slot)) => {
                let loan = self.take_place_loan(loans, loan, source, target, span)?;
                self.swap_stored(slot, loan, target, span)
            }
            (
                Reach::Lent { loan, source },
                Reach::Lent {
                    loan: other,
                    source: other_source,
                },
            ) => {
                let left = self.take_place_loan(loans, loan, source, target, span)?;
                let right = self.take_place_loan(loans, other, other_source, target, span)?;
                self.push(
                    ROp::ProjectedSwap {
                        root: None,
                        loans: [left, right],
                    },
                    Vec::new(),
                    span,
                )
            }
        }
    }

    /// 取得随交换结束的独占借用；形参自身的借用须保留，因此另行再借一次。
    pub(super) fn take_place_loan(
        &mut self,
        loans: &mut Vec<OwnerLoan>,
        loan: Slot,
        source: Option<LoanSource>,
        target: SsaTypeId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let source = source.ok_or_else(|| error(LoweringErrorKind::UnsupportedNode, span))?;
        if let LoanSource::Parameter(_) = source {
            return self.borrow_source(source, target, span);
        }
        // 借用已随交换结束；归还时仍要执行它名下的收尾。
        loans
            .iter_mut()
            .rfind(|held| held.loan == loan && held.scoped && held.undo.is_none())
            .ok_or_else(|| error(LoweringErrorKind::InvalidModel, span))?
            .scoped = false;
        Ok(loan)
    }
}
