//! Authenticated immutable environment entry fields for synchronous callable reads.
use std::collections::{BTreeMap, BTreeSet};

use crate::ssa::model::{ClosureCaptureMode, FunctionId, Module, Operation};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::ssa) enum FieldProof {
    SharedView,
    OwnedClosure,
}

pub(in crate::ssa) type EntryFields = BTreeSet<(usize, FieldProof)>;

/// Only an indirectly callable thunk whose every formation has the same field
/// proof may use its caller's checked capture contents. An owned concrete
/// closure field authorizes a local invocation, not passing a new callable out.
pub(in crate::ssa) fn trusted_entry_fields(module: &Module) -> BTreeMap<FunctionId, EntryFields> {
    let mut fields = BTreeMap::<_, EntryFields>::new();
    let mut other_entries = BTreeSet::new();
    for instruction in module.functions.iter().flat_map(|body| &body.instructions) {
        match instruction.operation {
            Operation::ClosureConstruct { thunk, closure, .. } => {
                let checked = module
                    .concrete_closure(closure)
                    .map(|(_, captures)| {
                        captures
                            .iter()
                            .enumerate()
                            .filter_map(|(index, capture)| match capture.mode {
                                ClosureCaptureMode::Shared
                                    if module.callable_view_signature(capture.ty).is_some() =>
                                {
                                    Some((index, FieldProof::SharedView))
                                }
                                ClosureCaptureMode::Owned
                                    if module.concrete_closure(capture.ty).is_some() =>
                                {
                                    Some((index, FieldProof::OwnedClosure))
                                }
                                _ => None,
                            })
                            .collect::<EntryFields>()
                    })
                    .unwrap_or_default();
                fields
                    .entry(thunk)
                    .and_modify(|previous| {
                        previous.retain(|field| checked.contains(field));
                    })
                    .or_insert(checked);
            }
            Operation::DirectCall { callee, .. }
            | Operation::BorrowCall { callee, .. }
            | Operation::RangeCall { callee, .. }
            | Operation::FunctionAddress { target: callee }
            | Operation::ContainerGenerate {
                initializer: callee,
                ..
            } => {
                other_entries.insert(callee);
            }
            _ => {}
        }
    }
    fields.retain(|thunk, fields| !fields.is_empty() && !other_entries.contains(thunk));
    fields
}
