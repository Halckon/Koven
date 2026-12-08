//! Shared projection of a checked indexed element and its optional inner field.
use lang_frontend::{
    ast::ExpressionId,
    source::Span,
    type_checking::{UnitAggregateProjectionDescriptor, UnitElementPlaceDescriptor},
};

use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind},
    refine::body::{ROp, Slot},
};

use super::{Builder, IndexReceiver, Lowered};

/// The ordered loan chain remains live until the caller reads or transports
/// its leaf. An index that diverges never creates any part of the chain.
pub(super) struct IndexedFieldParent {
    pub(super) element: Slot,
    pub(super) intermediate: Option<Slot>,
    pub(super) field: usize,
}

impl IndexedFieldParent {
    pub(super) fn receiver(&self) -> Slot {
        self.intermediate.unwrap_or(self.element)
    }
}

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
        let Some(parent) =
            self.checked_indexed_field_parent(owner, address, intermediate, field, span)?
        else {
            return Ok(Lowered::Diverged);
        };
        let result_type = self.ssa_type(self.c(field.ty()), span)?;
        let result = self.value(
            ROp::HeapFieldRead {
                receiver: parent.receiver(),
                field: parent.field,
            },
            EntityType::Value(result_type),
            span,
        )?;
        if let Some(child) = parent.intermediate {
            self.push(ROp::BorrowEnd { loan: child }, Vec::new(), span)?;
        }
        self.push(
            ROp::BorrowEnd {
                loan: parent.element,
            },
            Vec::new(),
            span,
        )?;
        Ok(Lowered::Value(result))
    }

    /// Both a Copy read and a borrow return start from the same checked
    /// address. The caller supplies the authenticated owner or entry loan.
    pub(super) fn checked_indexed_field_parent(
        &mut self,
        owner: Slot,
        address: UnitElementPlaceDescriptor,
        intermediate: Option<UnitAggregateProjectionDescriptor>,
        field: UnitAggregateProjectionDescriptor,
        span: Span,
    ) -> Result<Option<IndexedFieldParent>, LoweringError> {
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
            return Ok(None);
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
        Ok(Some(IndexedFieldParent {
            element: loan,
            intermediate: child,
            field: field_index,
        }))
    }
}
