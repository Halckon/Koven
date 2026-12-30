//! Shared field-projection loan construction for cloned/borrowed range operands.
use super::*;

impl Builder<'_, '_> {
    pub(in crate::ssa::refine::build) fn clone_field_loan(
        &mut self,
        expression: ExpressionId,
        created: &mut Vec<Slot>,
        span: Span,
    ) -> Result<Option<Slot>, LoweringError> {
        let root = self.ungrouped_expr(expression)?;
        let id = self.unit(root);
        let target = self.ssa_type(self.expression_type(root)?, span)?;
        if let Some(projection) = self.inputs.typed.aggregate_projection(id) {
            if self.inputs.borrowed_case_field(id).is_some()
                || self.inputs.owned_case_payload(projection)
            {
                let (loan, loans, _) = self.field_projection_loan(root, span)?;
                created.extend(loans);
                return Ok(Some(loan));
            }
            let (base, owner_ty) = match projection.receiver() {
                UnitAggregateProjectionReceiver::Expression(receiver) => {
                    let Some(base) = self.clone_field_loan(receiver.expression(), created, span)?
                    else {
                        return Ok(None);
                    };
                    let owner_ty = match self.inputs.typed.non_null_use(receiver) {
                        Some(fact) => self.c(fact.narrowed_type()),
                        None => self.expression_type(receiver.expression())?,
                    };
                    (base, owner_ty)
                }
                UnitAggregateProjectionReceiver::This(_) => {
                    let base = self
                        .receiver
                        .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                    let owner_ty = self
                        .inputs
                        .receiver
                        .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
                        .ty;
                    (base, owner_ty)
                }
            };
            let field = *self
                .types
                .field_indices
                .get(&(owner_ty, projection.field()))
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            let op = if self.is_value_class(owner_ty) {
                ROp::SharedFieldLoan { base, field }
            } else {
                ROp::SharedHeapFieldLoan { base, field }
            };
            let loan = self.value(
                op,
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target,
                },
                span,
            )?;
            created.push(loan);
            return Ok(Some(loan));
        }
        let (payload, root_span) = self.node(root)?;
        if matches!(payload, Expression::Name) {
            if let Some(view) = self.narrowed_view(root)? {
                return Ok(Some(view));
            }
            if let Ok(symbol) = self.reference(root_span)
                && let Some(&loan) = self.borrowed.get(&symbol)
            {
                return Ok(Some(loan));
            }
        }
        if matches!(payload, Expression::This) && self.reference(root_span).is_err() {
            let loan = self
                .receiver
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            return Ok(Some(loan));
        }
        let Some(owner) = self.required(expression)? else {
            return Ok(None);
        };
        let place = self.value(ROp::RootPlace { owner }, EntityType::Place(target), span)?;
        let loan = self.value(
            ROp::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            },
            span,
        )?;
        created.push(loan);
        Ok(Some(loan))
    }
}
