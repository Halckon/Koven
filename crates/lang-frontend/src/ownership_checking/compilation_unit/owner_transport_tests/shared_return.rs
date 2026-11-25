//! A real terminal edge must not contribute retired identities to its continuation.
use super::*;

pub(in crate::ownership_checking::compilation_unit) const SOURCES: &[&str] = &[
    r#"fun run(flag: Boolean): Unit { val text = "x"; val callback = { text == "x" }; if (flag) { return } else {}; val forwarded = callback }"#,
    r#"fun run(flag: Boolean): Unit { val text = "x"; val callback = { text == "x" }; if (flag) {} else { return }; val forwarded = callback }"#,
    r#"fun run(flag: Boolean): Unit { val text = "x"; val callback = { text == "x" }; val second = { text == "y" }; if (flag) { return } else {}; val forwarded = callback; val other = second }"#,
    r#"fun run(flag: Boolean): Unit { val text = "x"; val other = "y"; val callback = { text == other }; if (flag) { return } else {}; val forwarded = callback }"#,
    r#"fun run(flag: Boolean): Unit { val text = "x"; val callback = { text == "x" }; if (flag) { if (flag) { return } else {} } else {}; val forwarded = callback }"#,
];

pub(in crate::ownership_checking::compilation_unit) const BOUNDARIES: &[&str] = &[
    r#"fun run(flag: Boolean): String { val text = "x"; if (flag) { return text } else {}; return "y" }"#,
    r#"fun run(flag: Boolean): Unit { val text = "x"; val callback = { text == "x" }; if (flag) { return }; val forwarded = callback }"#,
    r#"fun run(flag: Boolean): Unit { val text = "x"; val callback = { text == "x" }; while (flag) { return }; val forwarded = callback }"#,
    r#"fun run(flag: Boolean): Unit { val text = "x"; val callback = { text == "x" }; if (flag) { return } else {}; callback() }"#,
];

// Unlike the ordinary paths helper, stop at a real UnitReturn, never append suffix events.
pub(super) fn paths(events: &[UnitOwnerTransportEvent]) -> Vec<Vec<&UnitOwnerTransportEvent>> {
    let mut result: Vec<Vec<&UnitOwnerTransportEvent>> = vec![Vec::new()];
    for event in events {
        let mut next = Vec::new();
        for prefix in result {
            if matches!(
                prefix.last(),
                Some(UnitOwnerTransportEvent::UnitReturn { .. })
            ) {
                next.push(prefix);
            } else if let UnitOwnerTransportEvent::If {
                then_events,
                else_events,
                ..
            } = event
            {
                for arm in paths(then_events).into_iter().chain(paths(else_events)) {
                    let mut path = prefix.clone();
                    path.extend(arm);
                    next.push(path);
                }
            } else {
                let mut path = prefix;
                path.push(event);
                next.push(path);
            }
        }
        result = next;
    }
    result
}

// Derive the nearest real if arm containing this return, rather than accepting
// any branch entry emitted on the flattened event path.
fn return_arm(fixture: &Fixture, jump: UnitExpressionId) -> UnitDropPoint {
    use crate::parser::Expression;

    let ast = fixture.parsed[0].ast();
    let return_span = ast.expressions().get(jump.expression()).unwrap().span();
    let (control, branch, _) = ast
        .expressions()
        .iter()
        .filter_map(|(id, node)| {
            let Expression::If {
                then_branch,
                else_branch,
                ..
            } = node.payload()
            else {
                return None;
            };
            [Some(*then_branch), *else_branch]
                .into_iter()
                .enumerate()
                .filter_map(|(arm, stmt)| Some((arm, ast.statements().get(stmt?).ok()?.span())))
                .find(|(_, span)| {
                    span.start() <= return_span.start() && return_span.end() <= span.end()
                })
                .map(|(arm, span)| (id, arm, span.end() - span.start()))
        })
        .min_by_key(|(_, _, width)| *width)
        .expect("return has a real nearest if arm");
    UnitDropPoint::BranchEntry {
        control: UnitExpressionId::new(jump.source_unit(), control),
        branch,
    }
}

#[test]
fn shared_capture_unit_return_edge_does_not_retire_the_continuation() {
    for text in SOURCES {
        let fixture = Fixture::new(&[("root.ko", text)]);
        let owned = fixture.shared();
        assert!(owned.clone().validate().is_ok());
        assert_eq!(owned, fixture.shared());
        let observation = &owned.owner_observations()[0];
        assert_eq!(
            observation.status(),
            UnitOwnerObservationStatus::Complete,
            "{text}"
        );
        assert!(observation.is_consistent());
        assert!(observation.value_observation_v1().is_none());
        let alternatives = paths(observation.events());
        assert_eq!(
            alternatives
                .iter()
                .filter(|path| matches!(
                    path.last(),
                    Some(UnitOwnerTransportEvent::UnitReturn { .. })
                ))
                .count(),
            1
        );
        assert!(alternatives.iter().any(|path| !matches!(
            path.last(),
            Some(UnitOwnerTransportEvent::UnitReturn { .. })
        )));
        for path in alternatives {
            let terminal = matches!(
                path.last(),
                Some(UnitOwnerTransportEvent::UnitReturn { .. })
            );
            for event in &path {
                let UnitOwnerTransportEvent::SharedCapture {
                    environment,
                    inputs,
                    ..
                } = event
                else {
                    continue;
                };
                let ends = path
                    .iter()
                    .enumerate()
                    .filter_map(|(at, event)| match event {
                        UnitOwnerTransportEvent::SharedCaptureEnd {
                            environment: actual,
                            source,
                            owner,
                            point,
                        } if actual == environment => Some((at, *source, owner, point)),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                assert_eq!(ends.len(), inputs.len());
                for (end, input) in ends.iter().zip(inputs.iter().rev()) {
                    assert_eq!((end.1, end.2), (input.0, &input.1));
                }
                assert!(ends.windows(2).all(|pair| pair[0].0 + 1 == pair[1].0));
                let end = ends.last().unwrap();
                if !terminal {
                    let moved = path.iter().position(|event| matches!(
                        event, UnitOwnerTransportEvent::Move { owner, .. } if owner == environment
                    )).expect("continuation must forward this very environment");
                    assert!(
                        moved < ends[0].0,
                        "capture must remain live until forwarded"
                    );
                }
                assert!(
                    matches!(path[end.0 + 1], UnitOwnerTransportEvent::Drop { owner, point, .. } if owner == environment && point == end.3)
                );
                for (_, source) in inputs {
                    let source_drop = path.iter().position(|event| matches!(event, UnitOwnerTransportEvent::Drop { owner, .. } if owner == source)).unwrap();
                    assert!(source_drop > end.0 + 1);
                }
            }
            if let Some(UnitOwnerTransportEvent::UnitReturn { expression }) = path.last() {
                let expected =
                    UnitExpressionId::new(fixture.source(0), fixture.expression(0, "return"));
                assert_eq!(*expression, expected);
                let terminal_arm = return_arm(&fixture, expected);
                for event in &path {
                    match event {
                        UnitOwnerTransportEvent::SharedCaptureEnd { point, .. }
                        | UnitOwnerTransportEvent::Drop { point, .. } => {
                            assert!(
                                *point == UnitDropPoint::ControlTransfer(expected)
                                    || *point == terminal_arm,
                                "cleanup must be on the actual terminal arm: {point:?}"
                            );
                        }
                        _ => {}
                    }
                }
                assert!(
                    !path
                        .iter()
                        .any(|event| matches!(event, UnitOwnerTransportEvent::Move { .. }))
                );
            } else {
                assert!(
                    path.iter()
                        .any(|event| matches!(event, UnitOwnerTransportEvent::Move { .. }))
                );
            }
        }
    }
}

#[test]
fn unit_return_keeps_unsupported_terminal_shapes_fail_closed() {
    for text in BOUNDARIES {
        let owned = checked(text);
        let observation = &owned.owner_observations()[0];
        assert!(
            matches!(
                observation.status(),
                UnitOwnerObservationStatus::Unsupported { .. }
            ),
            "{text}"
        );
        assert!(observation.events().is_empty());
        assert!(observation.definitions().is_empty());
    }
}

#[test]
fn original_plain_return_boundary_keeps_the_surviving_owner_state() {
    // Exact original branch-boundary input, now checked positively, not discarded.
    let source =
        super::branch_boundaries::source(r#"if (flag) { return } else { val local = "right" }"#);
    let owned = checked(&source);
    let observation = &owned.owner_observations()[0];
    assert_eq!(observation.status(), UnitOwnerObservationStatus::Complete);
    assert!(observation.is_consistent());
    let alternatives = paths(observation.events());
    assert_eq!(alternatives.len(), 2);
    assert_eq!(
        alternatives
            .iter()
            .filter(|path| matches!(
                path.last(),
                Some(UnitOwnerTransportEvent::UnitReturn { .. })
            ))
            .count(),
        1
    );
}

// CI-only malformed product tests; not executed by local acceptance.
#[test]
fn unit_return_rejects_incomplete_cleanup_missing_exit_and_suffix_events() {
    let owned = checked(SOURCES[0]);
    let original = &owned.owner_observations()[0];
    for damage in 0..7 {
        let mut damaged = original.clone();
        let UnitOwnerTransportEvent::If {
            then_events: edge, ..
        } = damaged
            .events
            .iter_mut()
            .find(|event| matches!(event, UnitOwnerTransportEvent::If { .. }))
            .unwrap()
        else {
            unreachable!()
        };
        let exit = edge.last().unwrap().clone();
        assert!(matches!(exit, UnitOwnerTransportEvent::UnitReturn { .. }));
        let end = edge
            .iter()
            .position(|event| matches!(event, UnitOwnerTransportEvent::SharedCaptureEnd { .. }))
            .unwrap();
        match damage {
            0 => {
                edge.remove(end);
            }
            1 => {
                edge.remove(end + 1);
            }
            2 => {
                edge.remove(end + 2);
            }
            3 => {
                edge.pop();
            }
            4 => {
                edge.push(exit);
            }
            5 => {
                edge.insert(end, exit);
            }
            _ => {
                // Pretending the continuing branch terminates cannot drop live slots.
                let UnitOwnerTransportEvent::If { else_events, .. } = damaged
                    .events
                    .iter_mut()
                    .find(|event| matches!(event, UnitOwnerTransportEvent::If { .. }))
                    .unwrap()
                else {
                    unreachable!()
                };
                else_events.push(exit);
            }
        }
        assert!(!damaged.is_consistent());
    }
}

#[test]
fn unit_return_identity_must_belong_to_the_same_source() {
    let fixture = Fixture::new(&[
        ("root.ko", SOURCES[0]),
        ("other.ko", "fun other(): Unit { return }"),
    ]);
    let owned = fixture.shared();
    let mut damaged = owned.owner_observations().iter().find(|observation| matches!(
        observation.callable(), UnitOwnerCallable::Function(item) if item.source_unit() == fixture.source(0)
    )).unwrap().clone();
    assert!(damaged.is_consistent());
    assert_ne!(fixture.source(0), fixture.source(1));
    let UnitOwnerTransportEvent::If { then_events, .. } = damaged
        .events
        .iter_mut()
        .find(|event| matches!(event, UnitOwnerTransportEvent::If { .. }))
        .unwrap()
    else {
        unreachable!()
    };
    let UnitOwnerTransportEvent::UnitReturn { expression } = then_events.last_mut().unwrap() else {
        unreachable!()
    };
    assert_eq!(expression.source_unit(), fixture.source(0));
    *expression = UnitExpressionId::new(fixture.source(1), fixture.expression(1, "return"));
    assert!(!damaged.is_consistent());
}

#[test]
fn unit_return_cleanup_does_not_authorize_continuing_source_consumption() {
    let owned = checked(SOURCES[0]);
    let mut damaged = owned.owner_observations()[0].clone();
    assert!(damaged.is_consistent());
    let UnitOwnerTransportEvent::If {
        then_events,
        else_events,
        ..
    } = damaged
        .events
        .iter_mut()
        .find(|event| matches!(event, UnitOwnerTransportEvent::If { .. }))
        .unwrap()
    else {
        unreachable!()
    };
    let (source, owner, point) = then_events
        .iter()
        .find_map(|event| match event {
            UnitOwnerTransportEvent::SharedCaptureEnd {
                source,
                owner,
                point,
                ..
            } => Some((*source, owner.clone(), *point)),
            _ => None,
        })
        .unwrap();
    else_events.push(UnitOwnerTransportEvent::Drop {
        symbol: source,
        owner,
        point,
    });
    assert!(!damaged.is_consistent());
}

pub(in crate::ownership_checking::compilation_unit) const LOCAL_SOURCES: &[&str] = &[
    r#"fun run(flag: Boolean): Unit { val text = "x"; val callback = { text == "x" }; if (flag) { val local = "local"; return } else {}; val forwarded = callback }"#,
    r#"fun run(flag: Boolean): Unit { val text = "x"; val callback = { text == "x" }; if (flag) {} else { val local = "local"; return }; val forwarded = callback }"#,
    r#"fun run(flag: Boolean): Unit { val text = "x"; val callback = { text == "x" }; if (flag) { val local = "local"; val inner = { local == "probe" }; val moved = inner; return } else {}; val forwarded = callback }"#,
    r#"fun run(flag: Boolean): Unit { val text = "x"; val callback = { text == "x" }; if (flag) { if (flag) { val local = "local"; return } else {} } else {}; val forwarded = callback }"#,
];

#[test]
fn retired_return_local_owners_are_unavailable_on_the_continuation() {
    for text in LOCAL_SOURCES {
        let fixture = Fixture::new(&[("root.ko", text)]);
        let owned = fixture.shared();
        assert!(owned.clone().validate().is_ok());
        assert_eq!(owned, fixture.shared());
        let observation = &owned.owner_observations()[0];
        assert_eq!(
            observation.status(),
            UnitOwnerObservationStatus::Complete,
            "{text}"
        );
        assert!(observation.is_consistent());
        let local = literal_owner(&fixture, 0, observation, "\"local\"");
        let outer = observation
            .events()
            .iter()
            .find_map(|event| match event {
                UnitOwnerTransportEvent::SharedCapture { inputs, .. } => inputs
                    .iter()
                    .find(|(symbol, _)| *symbol == fixture.symbol(0, "text"))
                    .map(|(_, owner)| owner.clone()),
                _ => None,
            })
            .unwrap();
        assert!(matches!(
            observation.definition(outer.clone()).unwrap().origin(),
            UnitOwnerOrigin::String(_)
        ));
        let mut terminal_paths = 0;
        let mut continuing_paths = 0;
        for path in paths(observation.events()) {
            let terminated = matches!(
                path.last(),
                Some(UnitOwnerTransportEvent::UnitReturn { .. })
            );
            let local_drops = path.iter().filter(|event| matches!(event, UnitOwnerTransportEvent::Drop { owner, .. } if owner == &local)).count();
            if terminated {
                terminal_paths += 1;
                assert_eq!(local_drops, 1);
                assert!(path.iter().any(|event| matches!(event, UnitOwnerTransportEvent::Binding { symbol, owner, .. } if *symbol == fixture.symbol(0, "local") && owner == &local)));
            } else {
                continuing_paths += 1;
                assert_eq!(local_drops, 0);
                assert!(!path.iter().any(|event| matches!(event,
                    UnitOwnerTransportEvent::Result { owner, .. }
                    | UnitOwnerTransportEvent::Binding { owner, .. }
                    | UnitOwnerTransportEvent::Move { owner, .. } if owner == &local)));
                assert!(path.iter().any(|event| matches!(event, UnitOwnerTransportEvent::Move { symbol, .. } if *symbol == fixture.symbol(0, "callback"))));
            }
            // Local closure lifetime (when present) and the retained outer lifetime
            // must each end before their own source; no runtime drop is fabricated.
            for event in &path {
                let UnitOwnerTransportEvent::SharedCapture {
                    environment,
                    inputs,
                    ..
                } = event
                else {
                    continue;
                };
                let end = path.iter().position(|event| matches!(event, UnitOwnerTransportEvent::SharedCaptureEnd { environment: actual, .. } if actual == environment)).unwrap();
                assert!(
                    matches!(path[end + 1], UnitOwnerTransportEvent::Drop { owner, .. } if owner == environment)
                );
                for (_, source) in inputs {
                    let dropped = path.iter().position(|event| matches!(event, UnitOwnerTransportEvent::Drop { owner, .. } if owner == source)).unwrap();
                    assert!(dropped > end + 1);
                }
            }
            assert_eq!(path.iter().filter(|event| matches!(event, UnitOwnerTransportEvent::Drop { owner, .. } if owner == &outer)).count(), 1);
        }
        assert_eq!(terminal_paths, 1);
        assert!(continuing_paths >= 1);
    }
}

// CI-only malformed-product cases; compiled but not run by local acceptance.
#[test]
fn retired_terminal_definitions_cannot_be_resurrected_after_join() {
    let fixture = Fixture::new(&[("root.ko", LOCAL_SOURCES[0])]);
    let owned = fixture.shared();
    let original = &owned.owner_observations()[0];
    let local = literal_owner(&fixture, 0, original, "\"local\"");
    let expression = UnitExpressionId::new(fixture.source(0), fixture.expression(0, "\"local\""));
    let symbol = fixture.symbol(0, "local");
    let at = original
        .events
        .iter()
        .position(|event| matches!(event, UnitOwnerTransportEvent::If { .. }))
        .unwrap()
        + 1;
    for event in [
        UnitOwnerTransportEvent::Result {
            expression,
            owner: local.clone(),
        },
        UnitOwnerTransportEvent::Binding {
            symbol,
            initializer: expression,
            owner: local.clone(),
        },
        UnitOwnerTransportEvent::Move {
            expression,
            symbol,
            owner: local.clone(),
        },
        UnitOwnerTransportEvent::Drop {
            point: UnitDropPoint::AfterExpression(expression),
            symbol,
            owner: local.clone(),
        },
    ] {
        let mut damaged = original.clone();
        damaged.events.insert(at, event);
        assert!(!damaged.is_consistent());
    }
    let mut missing = original.clone();
    let UnitOwnerTransportEvent::If { then_events, .. } = &mut missing.events[at - 1] else {
        unreachable!()
    };
    then_events.retain(
        |event| !matches!(event, UnitOwnerTransportEvent::Drop { owner, .. } if owner == &local),
    );
    assert!(!missing.is_consistent());
    let mut repeated = original.clone();
    let UnitOwnerTransportEvent::If {
        then_events,
        else_events,
        ..
    } = &mut repeated.events[at - 1]
    else {
        unreachable!()
    };
    // Reuse the complete local producer/binding/drop on its sibling, while the
    // original environment remains live there. Only created-definition isolation rejects it.
    *else_events = then_events
        .iter()
        .filter(|event| {
            matches!(event,
        UnitOwnerTransportEvent::Result { owner, .. }
        | UnitOwnerTransportEvent::Binding { owner, .. }
        | UnitOwnerTransportEvent::Drop { owner, .. } if owner == &local)
        })
        .cloned()
        .collect();
    assert_eq!(else_events.len(), 3);
    assert!(!repeated.is_consistent());
}

#[test]
fn retired_terminal_capture_still_requires_local_retirement_and_real_definitions() {
    let fixture = Fixture::new(&[("root.ko", LOCAL_SOURCES[2])]);
    let owned = fixture.shared();
    let original = &owned.owner_observations()[0];
    let local = literal_owner(&fixture, 0, original, "\"local\"");
    for remove_end in [false, true] {
        let mut damaged = original.clone();
        let UnitOwnerTransportEvent::If { then_events, .. } = damaged
            .events
            .iter_mut()
            .find(|event| matches!(event, UnitOwnerTransportEvent::If { .. }))
            .unwrap()
        else {
            unreachable!()
        };
        let environment = then_events
            .iter()
            .find_map(|event| match event {
                UnitOwnerTransportEvent::SharedCapture {
                    environment,
                    inputs,
                    ..
                } if inputs.iter().any(|(_, owner)| owner == &local) => Some(environment.clone()),
                _ => None,
            })
            .unwrap();
        then_events.retain(|event| match event {
            UnitOwnerTransportEvent::SharedCaptureEnd {
                environment: actual,
                ..
            } if remove_end => actual != &environment,
            UnitOwnerTransportEvent::Drop { owner, .. } if !remove_end => owner != &environment,
            _ => true,
        });
        assert!(!damaged.is_consistent());
    }
    let mut orphan = original.clone();
    let mut id = local.clone();
    id.index = orphan.definitions.len();
    orphan.definitions.push(UnitOwnerDefinition {
        id,
        origin: UnitOwnerOrigin::String(UnitExpressionId::new(
            fixture.source(0),
            fixture.expression(0, "\"probe\""),
        )),
    });
    assert!(!orphan.is_consistent());
}
