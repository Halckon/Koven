//! SSA entity definitions and source-issued capture origins.
use super::{BlockId, EntityType, FunctionId, InstructionId, Origin, Span, ValueId};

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
