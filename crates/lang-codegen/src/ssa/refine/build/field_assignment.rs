//! Field assignment evaluates the replacement before acquiring exclusive access.
use super::{
    Builder, Lowered,
    value::field::{OwnerLoan, OwnerRef},
};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind},
    refine::body::{ROp, Slot},
};
use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::UnitDropPoint,
    parser::Expression,
    source::Span,
    type_checking::{
        UnitAggregateProjectionDescriptor, UnitAggregateProjectionKind,
        UnitAggregateProjectionReceiver,
    },
};

impl Builder<'_, '_> {
    pub(super) fn argument_owned_class(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Option<Slot>, LoweringError> {
        if self.pending_call_loans.is_empty() {
            return Ok(None);
        }
        let Ok(symbol) = self.named_container_symbol(expression, span) else {
            return Ok(None);
        };
        if self.borrowed.contains_key(&symbol)
            || self.narrowed_view(expression)?.is_some()
            || !self.is_class(self.expression_type(expression)?)
        {
            return Ok(None);
        }
        Ok(self.bindings.get(&symbol).copied().filter(|slot| {
            matches!(self.body.slots[slot.0], EntityType::Value(ty)
                if self.types.heap_payloads.contains_key(&ty))
        }))
    }

    /// `owner.f = v` on a plain class owner: a local, an Inout parameter or the Inout
    /// receiver (explicit or implicit `this`).
    pub(in crate::ssa::refine::build) fn field_assignment(
        &mut self,
        assignment: ExpressionId,
        target: ExpressionId,
        value: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let projection = self
            .inputs
            .typed
            .aggregate_projection(self.unit(target))
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let (owner, owner_type, _) = self.projection_owner(projection.receiver(), span)?;
        let field = self
            .types
            .field_indices
            .get(&(owner_type, projection.field()))
            .copied()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        // Guide: the RHS is evaluated before the old value is dropped and replaced.
        let Some(replacement) = self.required_element(value)? else {
            let replaced =
                self.collect_drops(UnitDropPoint::BeforeReplacement(self.unit(assignment)));
            self.finish_drops(&replaced);
            return Ok(Lowered::Diverged);
        };
        let replacement = self.adapt(replacement, value, self.c(projection.ty()))?;
        self.deliver(value);
        let nested = match projection.receiver() {
            UnitAggregateProjectionReceiver::Expression(receiver)
                if self.field_projection(receiver.expression()).is_some() =>
            {
                Some(receiver.expression())
            }
            _ => None,
        };
        let direct = match owner {
            OwnerRef::Expression(expression) if nested.is_none() => {
                self.argument_owned_class(expression, span)?
            }
            OwnerRef::Expression(_) | OwnerRef::This(_) => None,
        };
        if let Some(receiver) = nested {
            // SPEC-0952：复用单层 HeapFieldReplace，只把接收者借用换成逐层独占字段借用。
            let loans = self.nested_owner_loans(receiver, span)?;
            let leaf = loans
                .last()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
                .loan;
            self.push(
                ROp::HeapFieldReplace {
                    receiver: leaf,
                    field,
                    value: replacement,
                },
                Vec::new(),
                span,
            )?;
            for loan in loans.into_iter().rev() {
                self.end_owner_loan(loan, span)?;
            }
        } else if let Some(owner) = direct {
            let field_type = self.c(projection.ty());
            let target = self.ssa_type(field_type, span)?;
            let loan = self.borrow_owned_heap_field(owner, field, target, span)?;
            let op = if self.move_only(field_type) {
                ROp::LoanReplace {
                    loan,
                    value: replacement,
                }
            } else {
                ROp::LoanMutate {
                    loan,
                    value: replacement,
                }
            };
            self.push(op, Vec::new(), span)?;
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        } else {
            let loan = self.owner_loan(owner, LoanKind::Exclusive, span)?;
            let op = if self.is_value_class(owner_type) {
                ROp::InlineFieldReplace {
                    receiver: loan.loan,
                    field,
                    value: replacement,
                }
            } else {
                ROp::HeapFieldReplace {
                    receiver: loan.loan,
                    field,
                    value: replacement,
                }
            };
            self.push(op, Vec::new(), span)?;
            self.end_owner_loan(loan, span)?;
        }
        let replaced = self.collect_drops(UnitDropPoint::BeforeReplacement(self.unit(assignment)));
        self.finish_drops(&replaced);
        Ok(Lowered::Unit)
    }

    /// `expression`（去括号后）是普通字段投影时返回其描述。
    fn field_projection(
        &self,
        mut expression: ExpressionId,
    ) -> Option<UnitAggregateProjectionDescriptor> {
        while let Ok((Expression::Group { expression: inner }, _)) = self.node(expression) {
            expression = inner;
        }
        self.inputs
            .typed
            .aggregate_projection(self.unit(expression))
            .filter(|projection| projection.kind() == UnitAggregateProjectionKind::Field)
    }

    /// SPEC-0952：为成员路径 `root.f1...fn` 从根开始逐层取得独占借用。
    /// 根沿用单层规则（局部借出、Inout 参数或 receiver 的既有借用），其后每层是
    /// `ExclusiveHeapFieldLoan`；返回顺序即获取顺序，调用方须逆序结束。
    pub(in crate::ssa::refine::build) fn nested_owner_loans(
        &mut self,
        receiver: ExpressionId,
        span: Span,
    ) -> Result<Vec<OwnerLoan>, LoweringError> {
        let projection = self
            .field_projection(receiver)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let inner = match projection.receiver() {
            UnitAggregateProjectionReceiver::Expression(inner)
                if self.field_projection(inner.expression()).is_some() =>
            {
                Some(inner.expression())
            }
            _ => None,
        };
        let (mut loans, base_type) = match inner {
            Some(inner) => {
                let loans = self.nested_owner_loans(inner, span)?;
                (loans, self.expression_type(inner)?)
            }
            None => {
                let (owner, owner_type, _) = self.projection_owner(projection.receiver(), span)?;
                (
                    vec![self.owner_loan(owner, LoanKind::Exclusive, span)?],
                    owner_type,
                )
            }
        };
        let base = loans
            .last()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
            .loan;
        let target = self.ssa_type(self.c(projection.ty()), span)?;
        let loan =
            self.borrow_exclusive_heap_field(base, base_type, projection.field(), target, span)?;
        loans.push(OwnerLoan { loan, scoped: true });
        Ok(loans)
    }
}
