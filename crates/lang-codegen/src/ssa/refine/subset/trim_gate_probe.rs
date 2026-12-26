//! Focused test-only diagnostics of actual visited canonical trim admission gates.
use super::Checker;

pub(super) fn report(
    checker: &Checker<'_, '_>,
    signature: bool,
    body_ok: bool,
    [loop_ok, temporary_ok, drops_ok, family_ok]: [Option<bool>; 4],
    accepted: bool,
) {
    let inputs = checker.inputs;
    if inputs.scope_span().is_some_and(|scope| {
        matches!((scope.start(), scope.end()), (4777, 5033) | (5138, 5477))
            && inputs.sources.source_text(scope.source_id())
                == Ok(include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../lang-std/koven/text/text.ko"
                )))
    }) {
        let parameters: Vec<_> = inputs
            .parameters
            .iter()
            .map(|&symbol| {
                (
                    symbol,
                    checker.symbol_type(symbol).and_then(|ty| checker.kind(ty)),
                )
            })
            .collect();
        eprintln!(
            "canonical-trim-subset scope={:?} parameters={parameters:?} modes={:?} return={:?} signature={signature} body={body_ok} loop={loop_ok:?} temporary={temporary_ok:?} drops={drops_ok:?} family={family_ok:?} nullable={} migrated={} accepted={accepted} retry={}",
            inputs.scope_span(),
            inputs.modes,
            checker.kind(inputs.return_type),
            checker.nullable,
            checker.migrated,
            signature && checker.loop_route_retry,
        );
    }
}

type InnerRows =
    std::collections::HashMap<lang_frontend::source::Span, Vec<(&'static str, String)>>;
thread_local! {
    static INNER: std::cell::RefCell<Option<InnerRows>> = const { std::cell::RefCell::new(None) };
}

pub(super) fn inner_stage(
    inputs: &crate::ssa::refine::RefineInputs<'_>,
    name: &'static str,
    detail: std::fmt::Arguments<'_>,
) {
    INNER.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(rows) = slot.as_mut() else { return };
        let span = inputs.span;
        if matches!((span.start(), span.end()), (4777, 5033) | (5138, 5477))
            && inputs.sources.source_text(span.source_id())
                == Ok(include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../lang-std/koven/text/text.ko"
                )))
        {
            rows.entry(span)
                .or_default()
                .push((name, detail.to_string()));
        }
    });
}

pub(in crate::ssa) fn observe_inner<T>(lower: impl FnOnce() -> T) -> T {
    assert!(INNER.with(|slot| slot.replace(Some(InnerRows::new())).is_none()));
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            INNER.with(|slot| {
                let _ = slot.take();
            });
        }
    }
    let _reset = Reset;
    let result = lower();
    let rows = INNER.with(|slot| slot.take().unwrap());
    assert_eq!(
        rows.len(),
        2,
        "both actual canonical trim sources visited: {rows:?}"
    );
    for (start, end) in [(4777, 5033), (5138, 5477)] {
        let [(span, stages)] = rows
            .iter()
            .filter(|(span, _)| (span.start(), span.end()) == (start, end))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual trim source {start}..{end}: {rows:?}")
        };
        assert_eq!(
            stages
                .iter()
                .filter(|(stage, _)| *stage == "root-entry")
                .count(),
            1,
            "{span:?} {stages:?}"
        );
        for (stage, detail) in stages {
            println!("canonical-trim-inner {span:?} {stage} {detail}");
        }
    }
    result
}
