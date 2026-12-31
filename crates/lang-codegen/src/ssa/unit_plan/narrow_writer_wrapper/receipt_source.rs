//! Freeze the checked lexical plan into the neutral physical source tape.
use super::{AssignmentOperator, SourcePlan};
use crate::ssa::model::narrow_writer::{Physical, PrintTape, Receipt, SourceTape, WriteShape};

impl SourcePlan {
    pub(super) fn source_tape(&self) -> Option<SourceTape> {
        let p = self;
        let shape = match (p.writer_assignment_operator, &p.writer_print) {
            (AssignmentOperator::Assign, None) => WriteShape::Assign,
            (AssignmentOperator::AddAssign, Some(print)) => WriteShape::AddPrint(PrintTape {
                argument_span: print.argument_span,
                interpolation_span: print.interpolation_span,
                span: print.span,
            }),
            _ => return None,
        };
        Some(SourceTape {
            host_span: p.host_span,
            root_initializer_span: p.root_initializer_span,
            root_initializer_literal: p.root_initializer_literal,
            root_statement_span: p.root_statement_span,
            writer_binding_span: p.writer_binding_span,
            writer_span: p.writer_span,
            writer_assignment_span: p.writer_assignment_span,
            writer_assignment_target_span: p.writer_assignment_target_span,
            writer_assignment_value_span: p.writer_assignment_value_span,
            writer_assignment_literal: p.writer_assignment_literal,
            shape,
            wrapper_binding_span: p.wrapper_binding_span,
            wrapper_span: p.wrapper_span,
            ingress_span: p.ingress_span,
            calls: p.calls.iter().map(|(_, span)| *span).collect(),
            call_refs: p.call_refs.clone(),
        })
    }
    pub(in crate::ssa) fn physical_receipt(&self, ids: Physical) -> Option<Receipt> {
        Some(Receipt::new(self.source_tape()?, ids))
    }
}
