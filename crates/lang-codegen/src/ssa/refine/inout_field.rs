//! Admission and construction share the validated identity of a direct owned heap field.
use super::RefineInputs;
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    ownership_checking::{
        LoanKind, UnitLoanTarget, UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget,
    },
    parser::Expression,
    source::Span,
    type_checking::{
        Copyability, NominalKind, UnitAggregateProjectionKind, UnitAggregateProjectionReceiver,
        UnitCallReceiverOrigin, UnitExpressionId, UnitTypeId, UnitTypeKind,
    },
};

pub(super) struct InoutField {
    pub(super) owner: UnitSymbolId,
    /// 拥有者是判空后的 `T?`：借用期间须先从可空包装取出载荷（SPEC-1387）。
    pub(super) narrowed: Option<ExpressionId>,
    pub(super) owner_ty: UnitTypeId,
    pub(super) field: UnitSymbolId,
    pub(super) target: UnitTypeId,
    pub(super) begin: Span,
}

impl RefineInputs<'_> {
    pub(super) fn inout_field(
        &self,
        call: UnitExpressionId,
        argument: ExpressionId,
        parameter: UnitTypeId,
    ) -> Option<InoutField> {
        let nodes = self.parsed.ast().expressions();
        let ungrouped = |mut id| {
            while let Expression::Group { expression } = nodes.get(id).ok()?.payload() {
                id = *expression;
            }
            Some(id)
        };
        let argument = UnitExpressionId::new(self.source_unit, argument);
        let projection_id =
            UnitExpressionId::new(self.source_unit, ungrouped(argument.expression())?);
        let projection = self.typed.aggregate_projection(projection_id)?;
        let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
            return None;
        };
        if call.source_unit() != self.source_unit
            || receiver.source_unit() != self.source_unit
            || projection.kind() != UnitAggregateProjectionKind::Field
            || self.typed.non_null_use(argument).is_some()
        {
            return None;
        }
        let target = self.concrete(projection.ty())?;
        if target != self.concrete(parameter)?
            || self.concrete(self.typed.expression_type(argument)?)? != target
            || !matches!(
                self.typed.copyability(target),
                Copyability::Copyable | Copyability::MoveOnly
            )
        {
            return None;
        }
        let receiver_id = ungrouped(receiver.expression())?;
        let receiver = nodes.get(receiver_id).ok()?;
        if !matches!(receiver.payload(), Expression::Name) {
            return None;
        }
        let span = receiver.span();
        let owner = *self.references.get(&(span.start(), span.end()))?;
        let proof = self
            .typed
            .non_null_use(UnitExpressionId::new(self.source_unit, receiver_id));
        let owner_ty = self.concrete(match proof {
            Some(fact) if fact.symbol() == owner => fact.narrowed_type(),
            Some(_) => return None,
            None => self.typed.symbol_type(owner)?,
        })?;
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = self.typed.types().get(owner_ty)?
        else {
            return None;
        };
        let nominal = self
            .typed
            .signatures()
            .declaration(*declaration)?
            .nominal()?;
        if nominal.kind() != NominalKind::Class || !arguments.is_empty() {
            return None;
        }
        let field = projection.field();
        let call_span = nodes.get(call.expression()).ok()?.span();
        let mut loans = self
            .owned
            .loans()
            .iter()
            .filter(|loan| loan.call() == call && loan.argument() == argument);
        let begin = if let Some(loan) = loans.next() {
            if loans.next().is_some()
                || loan.kind() != LoanKind::Exclusive
                || loan.end_span() != call_span
                || !matches!(loan.target(), UnitLoanTarget::Place(place)
                    if place.root() == owner && place.fields() == [field] && place.element().is_none())
            {
                return None;
            }
            loan.begin_span()
        } else if let Some(fact) = self.owned.receiver_fact(call)
            && fact.source() == UnitCallReceiverOrigin::Expression(argument)
            && fact.kind() == UnitReceiverOwnershipKind::ExclusiveLoan
            && matches!(fact.target(), UnitReceiverOwnershipTarget::Place(place)
                if place.root() == owner && place.fields() == [field] && place.element().is_none())
        {
            nodes.get(argument.expression()).ok()?.span()
        } else {
            return None;
        };
        Some(InoutField {
            owner,
            narrowed: proof.map(|_| receiver_id),
            owner_ty,
            field,
            target,
            begin,
        })
    }

    /// `inout_field` 中由当前函数独占的根；`inout` 形参的字段沿既有借用逐层借出，不走这里。
    pub(super) fn owned_inout_field(
        &self,
        call: UnitExpressionId,
        argument: ExpressionId,
        parameter: UnitTypeId,
    ) -> Option<InoutField> {
        self.inout_field(call, argument, parameter)
            .filter(|field| !self.is_inout_parameter(field.owner))
    }

    /// 前端为 `argument` 登记了覆盖整个 `call` 的独占借用，或把它作为独占扩展接收者。
    pub(super) fn lent_exclusively(
        &self,
        call: UnitExpressionId,
        argument: UnitExpressionId,
    ) -> bool {
        self.owned.loans().iter().any(|loan| {
            loan.call() == call
                && loan.argument() == argument
                && loan.kind() == LoanKind::Exclusive
                && matches!(loan.target(), UnitLoanTarget::Place(place) if place.element().is_none())
        }) || self.owned.receiver_fact(call).is_some_and(|fact| {
            fact.source() == UnitCallReceiverOrigin::Expression(argument)
                && fact.kind() == UnitReceiverOwnershipKind::ExclusiveLoan
                && matches!(fact.target(), UnitReceiverOwnershipTarget::Place(place)
                    if place.element().is_none())
        })
    }
}
