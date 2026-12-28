//! Authenticate the narrowly cross-source direct-borrowed generated signatures.
//! The caller lambda is the physical Origin, while the worker/initializer
//! actually lower a different source unit. Do not infer a route from roles.
use super::{PhysicalId, physical};
use lang_codegen::project_route_observation::{
    FunctionReceipt, IncomingRole, ProjectObjectReceipt, ProjectSourceRole, SourceEvidence,
    SourceReceipt,
};
use lang_frontend::source::{SourceId, Span};
use std::collections::{BTreeMap, HashMap};

pub(super) struct CrossOrigins<'a> {
    rows: BTreeMap<PhysicalId, &'a FunctionReceipt>,
    thunks: HashMap<Span, Option<&'a FunctionReceipt>>,
}

fn contains(outer: Span, inner: Span) -> bool {
    outer.source_id() == inner.source_id()
        && outer.start() <= inner.start()
        && inner.start() <= inner.end()
        && inner.end() <= outer.end()
}

fn same_instance(a: &SourceEvidence, b: &SourceEvidence) -> bool {
    a.source_unit == b.source_unit
        && a.source_item == b.source_item
        && a.owner_root == b.owner_root
        && a.owner_span == b.owner_span
        && a.source_token == b.source_token
        && a.callable == b.callable
        && a.type_arguments == b.type_arguments
        && a.static_self == b.static_self
        && a.callable_arguments == b.callable_arguments
}

impl<'a> CrossOrigins<'a> {
    pub(super) fn new(receipt: &'a ProjectObjectReceipt) -> Self {
        let mut thunks = HashMap::new();
        for row in &receipt.functions {
            if row
                .source
                .as_ref()
                .is_some_and(|s| s.role == ProjectSourceRole::DirectBorrowedThunk)
            {
                thunks
                    .entry(row.origin)
                    .and_modify(|slot| *slot = None)
                    .or_insert(Some(row));
            }
        }
        Self {
            rows: receipt
                .functions
                .iter()
                .map(|row| (physical(row), row))
                .collect(),
            thunks,
        }
    }

    fn caller(&self, row: &FunctionReceipt, role: IncomingRole) -> Option<&FunctionReceipt> {
        let [edge] = row.incoming.as_slice() else {
            return None;
        };
        if edge.role != role {
            return None;
        }
        self.rows
            .get(&(edge.caller.module, edge.caller.function))
            .copied()
    }

    fn worker_entry(
        &self,
        worker: &FunctionReceipt,
        source: &SourceEvidence,
        thunk: &SourceEvidence,
    ) -> bool {
        if worker.synthetic_origin
            || source.role != ProjectSourceRole::DirectBorrowedWorker
            || source.lambda.is_some()
        {
            return false;
        }
        let Some(caller) = self.caller(worker, IncomingRole::DirectCall) else {
            return false;
        };
        let Some(caller_source) = caller.source.as_ref() else {
            return false;
        };
        let edge = &worker.incoming[0];
        caller_source.role == ProjectSourceRole::Ordinary
            && !caller.synthetic_origin
            && same_instance(caller_source, thunk)
            && contains(caller_source.owner_span, edge.origin)
            && contains(edge.origin, worker.origin)
    }

    fn initializer_of(
        &self,
        init: &FunctionReceipt,
        source: &SourceEvidence,
        worker: &FunctionReceipt,
        worker_source: &SourceEvidence,
    ) -> bool {
        !init.synthetic_origin
            && source.role == ProjectSourceRole::DirectBorrowedInitializer
            && source.lambda.is_some_and(|(id, span)| {
                id.source_unit() == source.source_unit && span == source.lowering_span
            })
            && init.origin == worker.origin
            && same_instance(source, worker_source)
            && self
                .caller(init, IncomingRole::ContainerInitializer)
                .is_some_and(|caller| caller.id == worker.id)
            && contains(worker_source.owner_span, init.incoming[0].origin)
            && contains(init.incoming[0].origin, source.lowering_span)
    }

    pub(super) fn authenticates(
        &self,
        row: &FunctionReceipt,
        evidence: &SourceEvidence,
        source_ids: &HashMap<SourceId, &SourceReceipt>,
    ) -> bool {
        let Some(Some(thunk)) = self.thunks.get(&row.origin) else {
            return false;
        };
        let Some(thunk_source) = thunk.source.as_ref() else {
            return false;
        };
        let Some(origin_source) = source_ids.get(&row.origin.source_id()) else {
            return false;
        };
        if row.synthetic_origin
            || thunk.synthetic_origin
            || thunk.id == row.id
            || origin_source.source_unit != thunk_source.source_unit
            || origin_source.source_unit == evidence.source_unit
            || origin_source
                .text
                .get(row.origin.start()..row.origin.end())
                .is_none()
            || row.origin.is_empty()
            || thunk_source.lambda.is_none_or(|(id, span)| {
                id.source_unit() != origin_source.source_unit || span != row.origin
            })
            || thunk_source.lowering_span != row.origin
            || !contains(thunk_source.owner_span, row.origin)
            || thunk_source.source_item.source_unit() != origin_source.source_unit
            || thunk_source.owner_root.source_unit() != origin_source.source_unit
        {
            return false;
        }
        let Some(thunk_caller) = self.caller(thunk, IncomingRole::DirectCall) else {
            return false;
        };
        match evidence.role {
            ProjectSourceRole::DirectBorrowedWorker => {
                self.worker_entry(row, evidence, thunk_source)
                    && if thunk_caller.id == row.id {
                        contains(evidence.owner_span, thunk.incoming[0].origin)
                    } else {
                        thunk_caller.source.as_ref().is_some_and(|init_source| {
                            self.initializer_of(thunk_caller, init_source, row, evidence)
                                && contains(init_source.lowering_span, thunk.incoming[0].origin)
                        })
                    }
            }
            ProjectSourceRole::DirectBorrowedInitializer => {
                let Some(worker) = self.caller(row, IncomingRole::ContainerInitializer) else {
                    return false;
                };
                let Some(worker_source) = worker.source.as_ref() else {
                    return false;
                };
                self.initializer_of(row, evidence, worker, worker_source)
                    && self.worker_entry(worker, worker_source, thunk_source)
                    && thunk_caller.id == row.id
                    && contains(evidence.lowering_span, thunk.incoming[0].origin)
            }
            _ => false,
        }
    }
}
