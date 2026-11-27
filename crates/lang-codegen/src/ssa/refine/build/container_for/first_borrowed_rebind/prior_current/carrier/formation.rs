//! Physical closure formation is separate from payload ownership proof.
use super::*;

// Only the actual matching concrete constructor and operand; callers must
// still prove whether the operand is an owned value or an acquired loan.
pub(super) struct SingletonClosure {
    pub(super) at: usize,
    pub(super) holder: Slot,
    pub(super) capture: Slot,
}

fn singleton(ops: &[RStmt], expected: SsaTypeId) -> Option<SingletonClosure> {
    let (at, operation) = ops.iter().enumerate().find(|(_, statement)| {
        matches!(statement.op, ROp::ClosureConstruct { closure, .. } if closure == expected)
    })?;
    let ROp::ClosureConstruct { captures, .. } = &operation.op else {
        return None;
    };
    let [capture] = captures.as_slice() else {
        return None;
    };
    Some(SingletonClosure {
        at,
        holder: *operation.results.first()?,
        capture: *capture,
    })
}

/// Match the existing rotating-owned route's per-trip donor. A same-root
/// Shared carrier cannot substitute this freshly constructed owning List.
pub(super) struct OwnedList {
    pub(super) at: usize,
    pub(super) list: Slot,
    pub(super) closure: SingletonClosure,
}

pub(super) fn owned_list(ops: &[RStmt], expected: SsaTypeId) -> Option<OwnedList> {
    let (at, list) = ops
        .iter()
        .enumerate()
        .find(|(_, statement)| matches!(statement.op, ROp::ContainerConstruct { .. }))?;
    Some(OwnedList {
        at,
        list: *list.results.first()?,
        closure: singleton(ops, expected)?,
    })
}
