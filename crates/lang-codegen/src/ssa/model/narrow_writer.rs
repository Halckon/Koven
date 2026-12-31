//! Narrow writer-wrapper receipt: source spans/literals and physical SSA IDs only.
use super::{FunctionId, LoanId, ValueId};
use lang_frontend::source::Span;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ssa) struct Physical {
    pub(in crate::ssa) host: FunctionId,
    pub(in crate::ssa) writer_thunk: FunctionId,
    pub(in crate::ssa) wrapper_thunk: FunctionId,
    pub(in crate::ssa) root: LoanId,
    pub(in crate::ssa) initial: ValueId,
    pub(in crate::ssa) held: LoanId,
    pub(in crate::ssa) writer: ValueId,
    pub(in crate::ssa) wrapper: ValueId,
    pub(in crate::ssa) view: LoanId,
    pub(in crate::ssa) parent: LoanId,
}

/// Source-only projection into physical verification. The SSA model carries
/// physical IDs and immutable source spans/literals, never Unit symbol/expression
/// IDs or a raw frontend fact provider.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ssa) struct SourceTape {
    pub(in crate::ssa) host_span: Span,
    pub(in crate::ssa) root_initializer_span: Span,
    pub(in crate::ssa) root_initializer_literal: i128,
    pub(in crate::ssa) root_statement_span: Span,
    pub(in crate::ssa) writer_binding_span: Span,
    pub(in crate::ssa) writer_span: Span,
    pub(in crate::ssa) writer_assignment_span: Span,
    pub(in crate::ssa) writer_assignment_target_span: Span,
    pub(in crate::ssa) writer_assignment_value_span: Span,
    pub(in crate::ssa) writer_assignment_literal: i128,
    pub(in crate::ssa) shape: WriteShape,
    pub(in crate::ssa) wrapper_binding_span: Span,
    pub(in crate::ssa) wrapper_span: Span,
    pub(in crate::ssa) ingress_span: Span,
    pub(in crate::ssa) calls: Vec<Span>,
    pub(in crate::ssa) call_refs: Vec<Span>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ssa) enum WriteShape {
    Assign,
    AddPrint(PrintTape),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ssa) struct PrintTape {
    pub(in crate::ssa) argument_span: Span,
    pub(in crate::ssa) interpolation_span: Span,
    pub(in crate::ssa) span: Span,
}

/// Source-authenticated receipt, paired with actual model identities by the emitter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ssa) struct Receipt {
    source: SourceTape,
    ids: Physical,
}
impl Receipt {
    pub(in crate::ssa) fn new(source: SourceTape, ids: Physical) -> Self {
        Self { source, ids }
    }

    pub(in crate::ssa) fn parts(&self) -> (&SourceTape, Physical) {
        (&self.source, self.ids)
    }
}
