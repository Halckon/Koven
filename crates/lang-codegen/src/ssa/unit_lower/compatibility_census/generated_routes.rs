//! Opt-in census evidence from successful real generated Refine emitters.
use crate::ssa::{
    lowering_support::callable_instances::SourceToken,
    model::{Function, FunctionId, Origin},
    refine::RefineInputs,
};
use lang_frontend::{name_resolution::SourceUnitId, source::Span};
use std::cell::RefCell;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ssa::unit_lower) enum Kind {
    PlannedThunk,
    DirectBorrowedWorker,
    DirectBorrowedInitializer,
    DirectBorrowedThunk,
}
pub(super) use super::super::generated_source_identity::{SourceEvidence, authenticate};

#[derive(Debug)]
pub(super) struct Completed {
    pub(super) kind: Kind,
    pub(super) id: FunctionId,
    pub(super) name: String,
    pub(super) origin: Origin,
    pub(super) lowering_span: Span,
    pub(super) source_unit: SourceUnitId,
    pub(super) source_token: SourceToken,
    pub(super) source_evidence: SourceEvidence,
}
thread_local! {
    static EVENTS: RefCell<Option<Vec<Completed>>> = const { RefCell::new(None) };
}
pub(in crate::ssa::unit_lower) fn completed(
    kind: Kind,
    planned: FunctionId,
    function: &Function,
    inputs: &RefineInputs<'_>,
) {
    EVENTS.with(|slot| {
        if let Some(events) = slot.borrow_mut().as_mut() {
            assert_eq!(
                planned,
                function.id(),
                "actual generated planned/physical FunctionId"
            );
            assert_eq!(
                inputs.span.source_id(),
                inputs.parsed.source_id(),
                "actual generated lowering source"
            );
            let Some(source_evidence)=authenticate(inputs) else {
                println!("generated-completion-unresolved id={planned:?} kind={kind:?} lowering-span={:?} source-unit={:?} token={:?} source-target={:?}",inputs.span,inputs.source_unit,inputs.source_token,inputs.source_plan.source(inputs.source_token).map(|source| source.target()));
                return;
            };
            events.push(Completed {
                kind,
                id: function.id(),
                name: function.name.clone(),
                origin: function.origin.clone(),
                lowering_span: inputs.span,
                source_unit: inputs.source_unit,
                source_token: inputs.source_token,
                source_evidence,
            });
        }
    });
}
pub(super) fn observe<T>(lower: impl FnOnce() -> T) -> (T, Vec<Completed>) {
    assert!(EVENTS.with(|slot| slot.replace(Some(Vec::new())).is_none()));
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            EVENTS.with(|slot| {
                let _ = slot.take();
            });
        }
    }
    let _reset = Reset;
    let lowered = lower();
    let events = EVENTS.with(|slot| slot.take().unwrap());
    (lowered, events)
}
