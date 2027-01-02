//! Scoped test-only evidence from the *actual* route decision, not another precheck.
use super::CallableRoute;
pub(in crate::ssa) mod abandoned_prefix;
pub(in crate::ssa) mod map_boundary;
use lang_frontend::source::Span;
use std::{cell::RefCell, collections::HashMap};
type Key = (&'static str, usize, usize);
type GateRow = ((bool, bool, bool), [Option<bool>; 4]);

#[derive(Debug, Default)]
struct Row {
    entry: Vec<bool>,
    subset: Vec<GateRow>,
    boundary: Vec<&'static str>,
    chosen: Vec<&'static str>,
    factory: Vec<(Span, &'static str, bool)>,
    callbacks: Vec<&'static str>,
    expression_field_output: Vec<bool>,
    tm03b_string_driver: Vec<bool>,
    l01_float_loop: Vec<bool>,
    x03_stages: Vec<(Option<Span>, &'static str, bool)>,
    non_last_planner: Vec<(
        lang_frontend::type_checking::UnitExpressionId,
        &'static str,
        bool,
    )>,
}
struct Observation {
    expected: Vec<Key>,
    rows: HashMap<Span, Row>,
    verified: bool,
    require_refine: bool,
    x03_scope: Option<Span>,
}
thread_local! {
    static TRACE: RefCell<Option<Observation>> = const { RefCell::new(None) };
}
pub(in crate::ssa) fn observe<T>(expected: &[Key], lower: impl FnOnce() -> T) -> T {
    observe_mode(expected, false, lower)
}
pub(in crate::ssa) fn observe_refine<T>(expected: &[Key], lower: impl FnOnce() -> T) -> T {
    observe_mode(expected, true, lower)
}
fn observe_mode<T>(expected: &[Key], require_refine: bool, lower: impl FnOnce() -> T) -> T {
    assert!(!expected.is_empty());
    assert!(TRACE.with(|slot| {
        slot.replace(Some(Observation {
            expected: expected.to_vec(),
            rows: HashMap::new(),
            verified: false,
            require_refine,
            x03_scope: None,
        }))
        .is_none()
    }));
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            TRACE.with(|slot| {
                let _ = slot.take();
            });
        }
    }
    let _reset = Reset;
    let result = lower();
    assert!(
        TRACE.with(|slot| slot.borrow().as_ref().unwrap().verified),
        "expected canonical SSA/LLVM identity evidence missing"
    );
    result
}
// A failed Unit cannot provide canonical final identity evidence. This
// separate diagnostic prints only actual visited rows for its exact spans.
pub(in crate::ssa) fn observe_partial<T>(spans: &[Span], lower: impl FnOnce() -> T) -> (T, bool) {
    assert!(!spans.is_empty());
    assert!(TRACE.with(|slot| {
        slot.replace(Some(Observation {
            expected: Vec::new(),
            rows: HashMap::new(),
            verified: false,
            require_refine: false,
            x03_scope: None,
        }))
        .is_none()
    }));
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            TRACE.with(|slot| {
                let _ = slot.take();
            });
        }
    }
    let _reset = Reset;
    let result = lower();
    let observed = TRACE.with(|slot| {
        let slot = slot.borrow();
        let trace = slot.as_ref().unwrap();
        let mut relevant = false;
        for (ordinal, span) in spans.iter().enumerate() {
            let actual = trace.rows.get(span);
            println!("partial-actual-route span={span:?} visited={actual:?}");
            if let Some(row) = actual {
                let stages = if ordinal == 0 {
                    row.entry.len()
                } else {
                    row.callbacks.len()
                };
                assert!(stages <= 1, "ambiguous actual stage for {span:?}: {row:?}");
                relevant |= stages == 1;
            }
        }
        relevant
    });
    (result, observed)
}

/// Only the exact X03 selector opts in, during its original actual lowering.
pub(in crate::ssa) fn enable_x03(scope: Span) {
    TRACE.with(|slot| {
        let mut state = slot.borrow_mut();
        assert!(
            state
                .as_mut()
                .expect("active partial trace")
                .x03_scope
                .replace(scope)
                .is_none()
        );
    });
}

/// Avoid evaluating diagnostic-only queries for other traces and tests.
pub(in crate::ssa) fn x03_enabled(scope: Span) -> bool {
    TRACE.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|trace| trace.x03_scope == Some(scope))
    })
}

pub(in crate::ssa) fn x03_stage(
    scope: Span,
    point: Option<Span>,
    stage: &'static str,
    accepted: bool,
) {
    TRACE.with(|slot| {
        if let Some(trace) = slot.borrow_mut().as_mut()
            && trace.x03_scope == Some(scope)
        {
            trace
                .rows
                .entry(scope)
                .or_default()
                .x03_stages
                .push((point, stage, accepted));
        }
    });
}

pub(in crate::ssa) fn expression_field_output(scope: Span, accepted: bool) {
    record(scope, |row| row.expression_field_output.push(accepted));
}
pub(in crate::ssa) fn assert_expression_field_output(scope: Span, accepted: bool) {
    TRACE.with(|slot| {
        let slot = slot.borrow();
        let trace = slot.as_ref().expect("actual scoped route observation");
        let values = trace
            .rows
            .get(&scope)
            .map_or(&[][..], |row| row.expression_field_output.as_slice());
        if accepted {
            assert_eq!(
                values,
                [true],
                "one actual new expression field-output admission"
            );
        } else {
            assert!(
                !values.contains(&true),
                "adjacent source must not use new expression admission: {values:?}"
            );
        }
    });
}

pub(in crate::ssa) fn tm03b_string_driver(span: Span, accepted: bool) {
    record(span, |row| row.tm03b_string_driver.push(accepted));
}

pub(in crate::ssa) fn assert_tm03b_string_driver(span: Span, expected: bool) {
    TRACE.with(|slot| {
        let slot = slot.borrow();
        let trace = slot.as_ref().expect("actual scoped route observation");
        let row = trace.rows.get(&span).expect("actual caller entry");
        if expected {
            assert_eq!(
                row.tm03b_string_driver,
                [true],
                "one actual new family admission: {row:?}"
            );
        } else {
            assert!(
                !row.tm03b_string_driver.contains(&true),
                "adjacent source must not use the new family: {row:?}"
            );
        }
    });
}

/// Test-only recording of the original planner visit. The source-qualified
/// expression identity accompanies the actual span; this is not a precheck.
pub(in crate::ssa) fn non_last_planner_gate(
    span: Span,
    call: lang_frontend::type_checking::UnitExpressionId,
    stage: &'static str,
    accepted: bool,
) {
    record(span, |row| {
        row.non_last_planner.push((call, stage, accepted))
    });
}

pub(in crate::ssa) fn assert_non_last_planner_sites(
    sites: &[(Span, lang_frontend::type_checking::UnitExpressionId)],
) {
    TRACE.with(|slot| {
        let slot = slot.borrow();
        let trace = slot.as_ref().expect("actual scoped route observation");
        for &(span, call) in sites {
            let Some(row) = trace.rows.get(&span) else {
                continue; // A genuinely unvisited stage is left absent.
            };
            let mut stages = std::collections::BTreeSet::new();
            for &(actual, stage, _) in &row.non_last_planner {
                assert_eq!(actual, call, "actual source-qualified planner call");
                assert!(
                    stages.insert(stage),
                    "duplicate actual planner stage {stage} at {span:?}"
                );
            }
        }
    });
}

pub(in crate::ssa) fn l01_float_loop(span: Span, accepted: bool) {
    record(span, |row| row.l01_float_loop.push(accepted));
}

pub(in crate::ssa) fn assert_l01_float_loop(span: Span, expected: bool) {
    TRACE.with(|slot| {
        let slot = slot.borrow();
        let trace = slot.as_ref().expect("actual scoped route observation");
        let visits = trace
            .rows
            .get(&span)
            .map_or(&[][..], |row| row.l01_float_loop.as_slice());
        if expected {
            assert_eq!(visits, [true], "one actual narrow Float loop admission");
        } else {
            assert!(
                !visits.contains(&true),
                "adjacent source not admitted by Float loop family: {visits:?}"
            );
        }
    });
}

pub(in crate::ssa) fn callback_gate(span: Span, stage: &'static str) {
    record(span, |row| row.callbacks.push(stage));
}

fn record(span: Span, update: impl FnOnce(&mut Row)) {
    TRACE.with(|slot| {
        if let Some(trace) = slot.borrow_mut().as_mut() {
            update(trace.rows.entry(span).or_default());
        }
    });
}
pub(in crate::ssa) fn entry(span: Span, eligible: bool) {
    record(span, |row| row.entry.push(eligible));
}
pub(in crate::ssa) fn subset(span: Span, gate: (bool, bool, bool), visited: [Option<bool>; 4]) {
    record(span, |row| row.subset.push((gate, visited)));
}
pub(in crate::ssa) fn boundary(span: Span, boundary: &'static str) {
    record(span, |row| row.boundary.push(boundary));
}
pub(in crate::ssa) fn factory_gate(
    scope: Span,
    provider: Span,
    stage: &'static str,
    accepted: bool,
) {
    record(scope, |row| row.factory.push((provider, stage, accepted)));
}
/// Read observations only while the scoped test observer owns this actual trace.
pub(in crate::ssa) fn observed_factory_stage(
    scope: Span,
    provider: Span,
    stage: &'static str,
) -> Vec<bool> {
    TRACE.with(|slot| {
        let slot = slot.borrow();
        let trace = slot.as_ref().expect("scoped actual trace");
        trace
            .rows
            .get(&scope)
            .into_iter()
            .flat_map(|row| row.factory.iter())
            .filter_map(|(at, name, accepted)| {
                (*at == provider && *name == stage).then_some(*accepted)
            })
            .collect()
    })
}
pub(in crate::ssa) fn verify_factory(scope: Span, provider: Span) {
    TRACE.with(|slot| {
        let slot = slot.borrow();
        let trace = slot.as_ref().expect("scoped actual admission observation");
        let row = trace.rows.get(&scope).expect("actual callable route");
        let gates = row
            .factory
            .iter()
            .filter(|(span, _, _)| *span == provider)
            .collect::<Vec<_>>();
        assert!(trace.verified);
        assert!(
            !gates.is_empty(),
            "no actual provider-specific stage visited: {row:?}"
        );
        assert_eq!(gates[0].1, "source-expression");
        println!("computed-factory provider={provider:?} actual-stages={gates:?}");
    });
}
pub(in crate::ssa) fn chosen(span: Span, route: &CallableRoute) {
    let route = match route {
        CallableRoute::Refine => "refine",
        CallableRoute::Compatibility => "compatibility",
        CallableRoute::OwnedNested(_) => "owned-nested",
        CallableRoute::ForcedPerFamily => "forced-per-family",
    };
    record(span, |row| row.chosen.push(route));
}
pub(in crate::ssa) fn verify(mut resolve: impl FnMut(&str, usize, usize) -> (Span, &'static str)) {
    TRACE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(trace) = slot.as_mut() else { return };
        assert!(!trace.verified);
        for &(path, start, end) in &trace.expected {
            let (span, route) = resolve(path, start, end);
            let row = trace
                .rows
                .get(&span)
                .unwrap_or_else(|| panic!("no actual dispatcher row for {path}:{span:?}"));
            println!("canonical-route-gates {path} {span:?} actual-route={route} gates=(signature,body,accepted)/[loop,temporary,drops,family] row={row:?}");
            if trace.require_refine { assert_eq!(route, "refine", "actual ordinary canonical route for {path}:{span:?}"); }
            match row.entry.as_slice() {
                [false] => {
                    assert_eq!(route, "legacy-no-refine-entry");
                    assert!(
                        row.chosen.is_empty() && row.subset.is_empty() && row.boundary.is_empty()
                    );
                }
                [true] => {
                    assert_eq!(row.chosen, [route]);
                    let [boundary] = row.boundary.as_slice() else {
                        panic!("one actual route decision for {path}:{span:?}");
                    };
                    if matches!(*boundary, "subset-and-fallback-rejected" | "accepted") {
                        assert!(
                            !row.subset.is_empty(),
                            "missing actual subset visit for {path}:{span:?}"
                        );
                    } else {
                        assert!(
                            row.subset.is_empty(),
                            "special preflight cannot invent subset visits"
                        );
                    }
                }
                _ => panic!("one actual refine-entry decision for {path}:{span:?}"),
            }
        }
        trace.verified = true;
    });
}
