//! Scoped private observation for the two actual canonical Net guard bodies.
use lang_frontend::source::{SourceMap, Span};
use std::{cell::RefCell, collections::HashMap, fmt::Debug};

const EXPECTED: [(usize, usize); 2] = [(16257, 16414), (16416, 16640)];
const NET: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../lang-std/koven/net/net.ko"
));

thread_local! {
    static OBSERVATION: RefCell<Option<HashMap<Span, usize>>> = const { RefCell::new(None) };
}

pub(in crate::ssa) fn observe<T>(action: impl FnOnce() -> T) -> T {
    assert!(OBSERVATION.with(|slot| slot.replace(Some(HashMap::new())).is_none()));
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            OBSERVATION.with(|slot| {
                let _ = slot.take();
            });
        }
    }
    let _reset = Reset;
    let result = action();
    OBSERVATION.with(|slot| {
        let slot = slot.borrow();
        let rows = slot.as_ref().unwrap();
        assert_eq!(rows.len(), EXPECTED.len());
        for (start, end) in EXPECTED {
            let [(span, count)] = rows
                .iter()
                .filter(|(span, _)| (span.start(), span.end()) == (start, end))
                .collect::<Vec<_>>()[..]
            else {
                panic!("exact canonical inner stage at {start}..{end}");
            };
            assert!(*count > 0);
            println!("net-guard-inner-reached {span:?} visited={count}");
        }
        let source = rows.keys().next().unwrap().source_id();
        assert!(rows.keys().all(|span| span.source_id() == source));
    });
    result
}

/// Called only after the original Boolean/Option gate has been evaluated.
pub(in crate::ssa) fn record(
    sources: &SourceMap,
    span: Span,
    stage: &'static str,
    line: u32,
    value: &impl Debug,
) {
    OBSERVATION.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(rows) = slot.as_mut() else { return };
        if !EXPECTED.contains(&(span.start(), span.end()))
            || sources.source_name(span.source_id()) != Ok("koven-std/koven/net/net.ko")
            || sources.source_text(span.source_id()) != Ok(NET)
        {
            return;
        }
        let count = rows.entry(span).or_default();
        *count += 1;
        eprintln!("net-guard-inner {span:?} line={line} {stage}={value:?}");
    });
}
