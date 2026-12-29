//! Test-only capture of actual indexed member/owner admission checkpoints.
use super::RefineInputs;
use lang_frontend::{source::Span, type_checking::UnitExpressionId};
use std::cell::RefCell;

type Key = (UnitExpressionId, Span);
type Event = (Key, Span, &'static str);
struct Watch {
    key: Key,
    events: Vec<Event>,
}
thread_local! {
    static WATCH: RefCell<Option<Watch>> = const { RefCell::new(None) };
}

pub(in crate::ssa) fn observe<T>(key: Key, lower: impl FnOnce() -> T) -> (T, Vec<Event>) {
    assert!(WATCH.with(|slot| {
        slot.replace(Some(Watch {
            key,
            events: Vec::new(),
        }))
        .is_none()
    }));
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            WATCH.with(|slot| {
                let _ = slot.take();
            });
        }
    }
    let _reset = Reset;
    let result = lower();
    let events = WATCH.with(|slot| std::mem::take(&mut slot.borrow_mut().as_mut().unwrap().events));
    (result, events)
}

pub(super) fn record(inputs: &RefineInputs<'_>, id: UnitExpressionId, stage: &'static str) {
    WATCH.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(watch) = slot.as_mut() else {
            return;
        };
        if id.source_unit() != inputs.source_unit || watch.key.0 != id {
            return;
        }
        let Ok(node) = inputs.parsed.ast().expressions().get(id.expression()) else {
            return;
        };
        let key = (id, node.span());
        if watch.key == key && inputs.span.source_id() == key.1.source_id() {
            watch.events.push((key, inputs.span, stage));
        }
    });
}
