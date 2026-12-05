//! One ordered, source-qualified checked element-to-Copy-field read.
use lang_frontend::{ast::ExpressionId, source::Span};

use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind},
    refine::body::ROp,
};

use super::{Builder, IndexReceiver, Lowered};

impl Builder<'_, '_> {
    pub(super) fn lower_indexed_copy_field(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let (root, field, address, intermediate) = self
            .inputs
            .indexed_copy_field(self.unit(expression))
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        if self.named_container_symbol(address.receiver().expression(), span)? != root {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        let owner = *self
            .bindings
            .get(&root)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let owner_type = self.c(address.element_type());
        let field_parent = intermediate.map_or(owner_type, |field| self.c(field.ty()));
        let field_index = self
            .types
            .field_indices
            .get(&(field_parent, field.field()))
            .copied()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let Some(index) = self.lower_index_with_receiver(
            address.index().expression(),
            &[],
            IndexReceiver::Other,
        )?
        else {
            return Ok(Lowered::Diverged);
        };
        let element = self.ssa_type(owner_type, span)?;
        let place = self.value(
            ROp::ContainerElementPlace { owner, index },
            EntityType::Place(element),
            span,
        )?;
        let loan = self.value(
            ROp::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: element,
            },
            span,
        )?;
        let child = if let Some(field) = intermediate {
            let field_index = self
                .types
                .field_indices
                .get(&(owner_type, field.field()))
                .copied()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            let child_span = self.span(field.expression().expression());
            let target = self.ssa_type(field_parent, child_span)?;
            Some(self.value(
                ROp::SharedHeapFieldLoan {
                    base: loan,
                    field: field_index,
                },
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target,
                },
                child_span,
            )?)
        } else {
            None
        };
        let result_type = self.ssa_type(self.c(field.ty()), span)?;
        let result = self.value(
            ROp::HeapFieldRead {
                receiver: child.unwrap_or(loan),
                field: field_index,
            },
            EntityType::Value(result_type),
            span,
        )?;
        if let Some(child) = child {
            self.push(ROp::BorrowEnd { loan: child }, Vec::new(), span)?;
        }
        self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        Ok(Lowered::Value(result))
    }
}
