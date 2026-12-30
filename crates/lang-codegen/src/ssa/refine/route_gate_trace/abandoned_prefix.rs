//! Scoped test-only direct admission query of the real prepared callable input.
use lang_frontend::{source::Span, type_checking::UnitExpressionId};
use std::cell::RefCell;

type Key = (Span, UnitExpressionId, Span);
struct Watch {
    key: Key,
    nominations: Vec<bool>,
}

thread_local! {
    static WATCH: RefCell<Option<Watch>> = const { RefCell::new(None) };
}

pub(in crate::ssa) fn observe<T>(key: Key, lower: impl FnOnce() -> T) -> (T, Vec<bool>) {
    assert!(WATCH.with(|slot| {
        slot.replace(Some(Watch {
            key,
            nominations: Vec::new(),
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
    let nominations =
        WATCH.with(|slot| std::mem::take(&mut slot.borrow_mut().as_mut().unwrap().nominations));
    (result, nominations)
}

pub(in crate::ssa::refine) fn requested(scope: Span) -> Option<(UnitExpressionId, Span)> {
    WATCH.with(|slot| {
        let slot = slot.borrow();
        let key = slot.as_ref()?.key;
        (key.0 == scope).then_some((key.1, key.2))
    })
}

pub(in crate::ssa::refine) fn record(
    scope: Span,
    id: UnitExpressionId,
    span: Span,
    nominated: bool,
) {
    WATCH.with(|slot| {
        let mut slot = slot.borrow_mut();
        let watch = slot.as_mut().expect("one scoped direct predicate query");
        assert_eq!(watch.key, (scope, id, span));
        watch.nominations.push(nominated);
    });
}
