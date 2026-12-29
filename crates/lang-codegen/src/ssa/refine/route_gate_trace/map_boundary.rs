//! Actual test-only Map.requireValue provider/subset/builder boundary.
use lang_frontend::{source::SourceId, type_checking::UnitExpressionId};
use std::cell::RefCell;

#[derive(Debug)]
pub(in crate::ssa) struct Event {
    pub expression: UnitExpressionId,
    pub stage: &'static str,
    pub accepted: Option<bool>,
}
struct Watch {
    source: SourceId,
    call: UnitExpressionId,
    key: UnitExpressionId,
    events: Vec<Event>,
}
thread_local! {
    static WATCH: RefCell<Option<Watch>> = const { RefCell::new(None) };
}

pub(in crate::ssa) fn observe<T>(
    source: SourceId,
    call: UnitExpressionId,
    key: UnitExpressionId,
    lower: impl FnOnce() -> T,
) -> (T, Vec<Event>) {
    WATCH.with(|slot| {
        assert!(
            slot.replace(Some(Watch {
                source,
                call,
                key,
                events: Vec::new(),
            }))
            .is_none()
        )
    });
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
    (
        result,
        WATCH.with(|slot| slot.borrow_mut().take().unwrap().events),
    )
}

pub(in crate::ssa) fn record(
    source: SourceId,
    expression: UnitExpressionId,
    stage: &'static str,
    accepted: Option<bool>,
) {
    WATCH.with(|slot| {
        if let Some(watch) = slot.borrow_mut().as_mut().filter(|watch| {
            watch.source == source && (watch.call == expression || watch.key == expression)
        }) {
            watch.events.push(Event {
                expression,
                stage,
                accepted,
            });
        }
    });
}
