//! SSA entity definitions and source-issued capture origins.
use super::{BlockId, EntityType, FunctionId, InstructionId, Origin, Span, ValueId};
pub(super) use crate::ssa::unit_plan::narrow_writer_wrapper::physical_certificate::Receipt as NarrowWriterReceipt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Definition {
    BlockParameter {
        block: BlockId,
        index: usize,
    },
    InstructionResult {
        instruction: InstructionId,
        index: usize,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EntityData {
    pub(crate) ty: EntityType,
    pub(crate) definition: Definition,
    pub(crate) origin: Origin,
}

/// Source-authenticated Int initializer and intended ingress for a ClosureConstruct.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ScopedSnapshotOrigin {
    pub(crate) initializer: ValueId,
    pub(crate) callee: FunctionId,
    pub(crate) span: Span,
    pub(crate) call_span: Span,
    pub(crate) ingress: InstructionId,
    pub(crate) relay: FunctionId,
    pub(crate) terminal: FunctionId,
    pub(crate) thunk: FunctionId,
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PrivateInlineProjection {
    pub(crate) base: super::LoanId,
    pub(crate) field: usize,
}
#[cfg(test)]
impl PrivateInlineProjection {
    pub(super) fn entities(self) -> Vec<super::EntityId> {
        vec![super::EntityId::Loan(self.base)]
    }
}

// Private physical VPL-01 fixture only. A later source emitter must freeze these
// identities independently from the projection instruction and its consumer.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PrivateInlineParent {
    Parameter {
        entry_index: usize,
    },
    Element {
        owner: super::EntityId,
        place: super::PlaceId,
        index: ValueId,
    },
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PrivateInlineConsumer {
    Append {
        element: ValueId,
    },
    Direct {
        callee: FunctionId,
        parameter: usize,
    },
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PrivateInlineReceipt {
    pub(crate) parent: super::LoanId,
    pub(crate) parent_origin: PrivateInlineParent,
    pub(crate) owner_type: super::SsaTypeId,
    pub(crate) field_type: super::SsaTypeId,
    pub(crate) field_index: usize,
    pub(crate) declaration: lang_frontend::name_resolution::DeclarationId,
    pub(crate) field_symbol: lang_frontend::name_resolution::UnitSymbolId,
    pub(crate) nominal_span: Span,
    pub(crate) field_span: Span,
    pub(crate) projection_span: Span,
    pub(crate) source_call: lang_frontend::type_checking::UnitExpressionId,
    pub(crate) call_span: Span,
    pub(crate) formation: InstructionId,
    pub(crate) consumer: InstructionId,
    pub(crate) use_: PrivateInlineConsumer,
    pub(crate) end: InstructionId,
}

/// Per-loan table row: the frozen source view is independent from the mutable
/// synthetic physical receipt and is never authored by reading instructions.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PrivateInlineAuthorization {
    source_identity: crate::ssa::refine::inline_projection_authority::PrivateSourceIdentity,
    pub(crate) receipt: PrivateInlineReceipt,
}

#[cfg(test)]
impl PrivateInlineAuthorization {
    pub(in crate::ssa) fn new(
        source_identity: crate::ssa::refine::inline_projection_authority::PrivateSourceIdentity,
        receipt: PrivateInlineReceipt,
    ) -> Self {
        Self {
            source_identity,
            receipt,
        }
    }

    pub(in crate::ssa) fn matches_source(
        self,
        module: &super::Module,
        function: &super::Function,
    ) -> bool {
        self.source_identity
            .matches(&self.receipt, module, function)
    }
}
