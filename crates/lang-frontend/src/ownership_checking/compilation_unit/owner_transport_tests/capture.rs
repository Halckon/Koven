//! Formation witnesses use current tokens after replacement, not declaration spans.
use super::*;

fn function(owned: &CompilationUnitOwnership) -> &UnitOwnerObservation {
    owned
        .owner_observations()
        .iter()
        .find(|observation| matches!(observation.callable(), UnitOwnerCallable::Function(_)))
        .unwrap()
}

#[test]
fn capture_formation_preserves_replaced_and_forwarded_owner_lineage() {
    let fixture = Fixture::new(&[(
        "root.ko",
        r#"fun run(): Unit {
var a = "old"
val incoming = "new"
val old = replace(&a, incoming)
val callback = move { a + old }
val forwarded = (callback)
}"#,
    )]);
    let owned = fixture.shared();
    assert!(owned.clone().validate().is_ok());
    let observation = function(&owned);
    assert_eq!(observation.status(), UnitOwnerObservationStatus::Complete);
    assert!(observation.is_consistent());
    let old = literal_owner(&fixture, 0, observation, "\"old\"");
    let incoming = literal_owner(&fixture, 0, observation, "\"new\"");
    let captures = observation
        .events()
        .iter()
        .filter_map(|event| match event {
            UnitOwnerTransportEvent::Capture {
                expression,
                environment,
                inputs,
            } => Some((*expression, environment.clone(), inputs.clone())),
            _ => None,
        })
        .collect::<Vec<_>>();
    let [(expression, environment, inputs)] = captures.as_slice() else {
        panic!("one actual formation")
    };
    assert_eq!(
        *expression,
        UnitExpressionId::new(fixture.source(0), fixture.expression(0, "move { a + old }"))
    );
    assert_eq!(
        observation
            .definition(environment.clone())
            .unwrap()
            .origin(),
        UnitOwnerOrigin::Closure(*expression)
    );
    assert_eq!(
        inputs,
        &vec![
            (fixture.symbol(0, "a"), incoming.clone()),
            (fixture.symbol(0, "old"), old.clone())
        ]
    );
    assert_ne!(*environment, incoming);
    assert_ne!(*environment, old);
    let drops = observation
        .events()
        .iter()
        .filter_map(|event| match event {
            UnitOwnerTransportEvent::CaptureDrop {
                environment: actual,
                source,
                owner,
                ..
            } => {
                assert_eq!(actual, environment);
                Some((*source, owner.clone()))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(drops, inputs.iter().rev().cloned().collect::<Vec<_>>());
    assert!(observation.events().iter().any(|event| matches!(event,
        UnitOwnerTransportEvent::Binding { symbol, owner, .. }
            if *symbol == fixture.symbol(0, "forwarded") && owner == environment)));
    let lambdas = owned
        .owner_observations()
        .iter()
        .filter(|observation| matches!(observation.callable(), UnitOwnerCallable::Lambda(_)))
        .collect::<Vec<_>>();
    assert_eq!(
        lambdas.len(),
        1,
        "the real lambda body must publish an observation"
    );
    assert!(lambdas.iter().all(|observation| matches!(
        observation.status(),
        UnitOwnerObservationStatus::Unsupported { .. }
    )));
}

#[test]
fn capture_replay_rejects_swapped_inputs_missing_release_and_foreign_tokens() {
    let fixture = Fixture::new(&[(
        "root.ko",
        r#"fun run(): Unit {
val a = "same"
val b = "same"
val callback = move { a + b }
}"#,
    )]);
    let owned = fixture.shared();
    assert!(owned.clone().validate().is_ok());
    let observation = function(&owned);
    assert_eq!(observation.status(), UnitOwnerObservationStatus::Complete);
    assert!(observation.is_consistent());
    let mut damaged = observation.clone();
    let UnitOwnerTransportEvent::Capture { inputs, .. } = damaged
        .events
        .iter_mut()
        .find(|event| matches!(event, UnitOwnerTransportEvent::Capture { .. }))
        .unwrap()
    else {
        unreachable!()
    };
    let left = inputs[0].1.clone();
    inputs[0].1 = inputs[1].1.clone();
    inputs[1].1 = left;
    assert!(!damaged.is_consistent());
    let mut damaged = observation.clone();
    damaged
        .events
        .retain(|event| !matches!(event, UnitOwnerTransportEvent::CaptureDrop { .. }));
    assert!(!damaged.is_consistent());
    let other = fixture.shared();
    assert_eq!(owned, other);
    let foreign = function(&other).definitions()[0].id();
    assert!(observation.definition(foreign.clone()).is_none());
    let mut damaged = observation.clone();
    let UnitOwnerTransportEvent::Capture { inputs, .. } = damaged
        .events
        .iter_mut()
        .find(|event| matches!(event, UnitOwnerTransportEvent::Capture { .. }))
        .unwrap()
    else {
        unreachable!()
    };
    inputs[0].1 = foreign;
    assert!(!damaged.is_consistent());
    assert_ne!(observation, &damaged);
}

#[test]
fn shared_capture_cannot_implicitly_return_a_replaced_borrowed_string() {
    for tail in ["a", "n; a"] {
        let prefix = if tail == "a" { "" } else { "val n = 1; " };
        let text = format!(
            r#"fun run(): Unit {{ var a = "old"; val old = replace(&a, "new"); {prefix}val callback = {{ {tail} }} }}"#
        );
        let fixture = Fixture::new(&[("root.ko", &text)]);
        let owned = fixture.shared();
        let [diagnostic] = owned.diagnostics() else {
            panic!("one borrowed move for {tail}: {:?}", owned.diagnostics());
        };
        assert_eq!(diagnostic.code().to_string(), "L0133");
        let span = diagnostic.primary_span();
        assert_eq!(span.start(), text.rfind('a').unwrap());
        assert_eq!(fixture.sources.slice(span), Ok("a"));
        assert!(owned.validate().is_err());
    }
}

#[test]
fn capture_boundaries_discard_the_entire_observation_without_language_errors() {
    const MIXED_SUFFIX: &str = r#"val n = 1; val callback = { n == 1 && a == "new" }"#;
    const NESTED_SUFFIX: &str = "val inner = move { a }; val outer = move { inner }";
    for suffix in [
        MIXED_SUFFIX,
        "val n = 1; val callback = move { n; a }",
        NESTED_SUFFIX,
        "move { a }",
        "val callback = move { a }; callback()",
    ] {
        let text = format!(
            "fun run(): Unit {{ var a = \"old\"; val old = replace(&a, \"new\"); {suffix} }}"
        );
        let text = if suffix == NESTED_SUFFIX {
            // The Fn has no Clone operation. Keep its real capture, but call
            // it rather than taking it out of the enclosing environment.
            let string = text.find("move { a }").expect("inner closure") + "move { ".len();
            let function = text.find("move { inner }").expect("outer closure") + "move { ".len();
            super::read_only_capture::assert_capture_move_out(
                &text,
                &[(string, "a"), (function, "inner")],
            );
            text.replace("move { a }", "move { a.clone() }")
                .replace("move { inner }", "move { inner() }")
        } else {
            super::read_only_capture::clone_capture_return(&text)
        };
        let fixture = Fixture::new(&[("root.ko", &text)]);
        let owned = fixture.shared();
        assert!(owned.clone().validate().is_ok(), "{suffix}");
        if suffix == MIXED_SUFFIX {
            use crate::ownership_checking::UnitClosureCaptureSource;
            let lambda = UnitExpressionId::new(
                fixture.source(0),
                fixture.expression(0, r#"{ n == 1 && a == "new" }"#),
            );
            let captured = owned
                .captures_of(lambda)
                .map(|fact| fact.source())
                .collect::<Vec<_>>();
            assert_eq!(captured.len(), 2);
            for name in ["n", "a"] {
                assert!(
                    captured.contains(&UnitClosureCaptureSource::Symbol(fixture.symbol(0, name)))
                );
            }
        }
        if suffix == NESTED_SUFFIX {
            use crate::ownership_checking::{
                ClosureCaptureEffect, ClosureCaptureMode, UnitClosureCaptureSource,
            };
            let lambda =
                UnitExpressionId::new(fixture.source(0), fixture.expression(0, "move { inner() }"));
            let captures: Vec<_> = owned.captures_of(lambda).collect();
            let [capture] = captures.as_slice() else {
                panic!("one actual nested closure capture");
            };
            assert_eq!(
                capture.source(),
                UnitClosureCaptureSource::Symbol(fixture.symbol(0, "inner"))
            );
            assert_eq!(capture.mode(), ClosureCaptureMode::Owned);
            assert_eq!(capture.effect(), ClosureCaptureEffect::Move);
        }
        let observation = function(&owned);
        assert!(
            matches!(
                observation.status(),
                UnitOwnerObservationStatus::Unsupported { .. }
            ),
            "{suffix}"
        );
        assert!(observation.definitions().is_empty());
        assert!(observation.events().is_empty());
        assert!(observation.is_consistent());
    }
}

#[test]
fn capture_formation_consumes_the_actual_owned_parameter() {
    let source = super::read_only_capture::clone_capture_return(
        "fun run(own seed: String): Unit { val callback = move { seed } }",
    );
    let fixture = Fixture::new(&[("root.ko", &source)]);
    let owned = fixture.shared();
    assert!(owned.clone().validate().is_ok());
    let observation = function(&owned);
    assert_eq!(observation.status(), UnitOwnerObservationStatus::Complete);
    assert!(observation.is_consistent());
    let symbol = fixture.symbol(0, "seed");
    let parameter = observation
        .definitions()
        .iter()
        .find(|definition| definition.origin() == UnitOwnerOrigin::Parameter(symbol))
        .unwrap()
        .id();
    let inputs = observation
        .events()
        .iter()
        .find_map(|event| match event {
            UnitOwnerTransportEvent::Capture { inputs, .. } => Some(inputs),
            _ => None,
        })
        .unwrap();
    assert_eq!(inputs, &vec![(symbol, parameter)]);
}

#[test]
fn capture_environment_and_release_tokens_reject_matching_foreign_definitions() {
    let source = super::read_only_capture::clone_capture_return(
        "fun run(own seed: String): Unit { val callback = move { seed } }",
    );
    let fixture = Fixture::new(&[("root.ko", &source)]);
    let owned = fixture.shared();
    let other = fixture.shared();
    assert!(owned.clone().validate().is_ok());
    assert!(other.clone().validate().is_ok());
    assert_eq!(owned, other);
    let observation = function(&owned);
    assert_eq!(observation.status(), UnitOwnerObservationStatus::Complete);
    assert!(observation.is_consistent());
    let foreign_environment = function(&other)
        .events()
        .iter()
        .find_map(|event| match event {
            UnitOwnerTransportEvent::Capture { environment, .. } => Some(environment.clone()),
            _ => None,
        })
        .unwrap();
    let foreign_owner = function(&other)
        .events()
        .iter()
        .find_map(|event| match event {
            UnitOwnerTransportEvent::CaptureDrop { owner, .. } => Some(owner.clone()),
            _ => None,
        })
        .unwrap();
    assert!(
        observation
            .definition(foreign_environment.clone())
            .is_none()
    );
    assert!(observation.definition(foreign_owner.clone()).is_none());
    for field in [
        "Capture.environment",
        "CaptureDrop.environment",
        "CaptureDrop.owner",
    ] {
        let mut damaged = observation.clone();
        let changed = damaged
            .events
            .iter_mut()
            .find_map(|event| match (field, event) {
                ("Capture.environment", UnitOwnerTransportEvent::Capture { environment, .. }) => {
                    *environment = foreign_environment.clone();
                    Some(())
                }
                (
                    "CaptureDrop.environment",
                    UnitOwnerTransportEvent::CaptureDrop { environment, .. },
                ) => {
                    *environment = foreign_environment.clone();
                    Some(())
                }
                ("CaptureDrop.owner", UnitOwnerTransportEvent::CaptureDrop { owner, .. }) => {
                    *owner = foreign_owner.clone();
                    Some(())
                }
                _ => None,
            });
        assert_eq!(changed, Some(()), "fixture must exercise {field}");
        assert!(!damaged.is_consistent(), "foreign token in {field}");
        assert_ne!(observation, &damaged);
    }
}

#[test]
fn independent_live_environments_cannot_exchange_capture_slots() {
    let source = super::read_only_capture::clone_capture_return(
        r#"fun run(): Unit {
val a = "same"
val b = "same"
val first = move { a }
val second = move { b }
val forwarded_first = first
val forwarded_second = second
}"#,
    );
    let fixture = Fixture::new(&[("root.ko", &source)]);
    let owned = fixture.shared();
    assert!(owned.clone().validate().is_ok());
    let observation = function(&owned);
    assert_eq!(observation.status(), UnitOwnerObservationStatus::Complete);
    assert!(observation.is_consistent());
    let captures = observation
        .events()
        .iter()
        .filter_map(|event| match event {
            UnitOwnerTransportEvent::Capture {
                environment,
                inputs,
                ..
            } => Some((environment.clone(), inputs.clone())),
            _ => None,
        })
        .collect::<Vec<_>>();
    let [(first, first_inputs), (second, second_inputs)] = captures.as_slice() else {
        panic!("two independent formations")
    };
    assert_ne!(first, second);
    assert_eq!(first_inputs.len(), 1);
    assert_eq!(second_inputs.len(), 1);
    let (first_source, first_owner) = &first_inputs[0];
    let (second_source, second_owner) = &second_inputs[0];
    assert_ne!(first_source, second_source);
    assert_ne!(first_owner, second_owner);
    let second_binding = observation
        .events()
        .iter()
        .position(|event| {
            matches!(event,
                UnitOwnerTransportEvent::Binding { symbol, owner, .. }
                    if *symbol == fixture.symbol(0, "second") && owner == second
            )
        })
        .unwrap();
    let first_release = observation
        .events()
        .iter()
        .position(|event| {
            matches!(event,
                UnitOwnerTransportEvent::CaptureDrop { environment, .. } if environment == first
            )
        })
        .unwrap();
    let second_release = observation
        .events()
        .iter()
        .position(|event| {
            matches!(event,
                UnitOwnerTransportEvent::CaptureDrop { environment, .. } if environment == second
            )
        })
        .unwrap();
    assert!(
        second_binding < first_release && first_release < second_release,
        "the second environment must be live when the first captured value is released"
    );
    for field in ["environment", "source", "owner"] {
        let mut damaged = observation.clone();
        let event = damaged
            .events
            .iter_mut()
            .find(|event| {
                matches!(event,
                    UnitOwnerTransportEvent::CaptureDrop { environment, .. } if environment == first
                )
            })
            .unwrap();
        let UnitOwnerTransportEvent::CaptureDrop {
            environment,
            source,
            owner,
            ..
        } = event
        else {
            unreachable!()
        };
        assert_eq!(*source, *first_source);
        assert_eq!(&*owner, first_owner);
        match field {
            "environment" => *environment = second.clone(),
            "source" => *source = *second_source,
            "owner" => *owner = second_owner.clone(),
            _ => unreachable!(),
        }
        assert!(
            !damaged.is_consistent(),
            "wrong live environment slot {field}"
        );
        assert_ne!(observation, &damaged);
    }
}

#[test]
fn linear_capture_release_rejects_a_forged_same_source_branch_exit() {
    let source = super::read_only_capture::clone_capture_return(
        "fun run(own seed: String): Unit { val callback = move { seed } }",
    );
    let fixture = Fixture::new(&[("root.ko", &source)]);
    let owned = fixture.shared();
    assert!(owned.clone().validate().is_ok());
    let observation = function(&owned);
    assert_eq!(observation.status(), UnitOwnerObservationStatus::Complete);
    assert!(observation.is_consistent());
    let control = UnitExpressionId::new(
        fixture.source(0),
        fixture.expression(0, "move { seed.clone() }"),
    );
    for branch in [0, 1] {
        let mut damaged = observation.clone();
        let point = damaged
            .events
            .iter_mut()
            .find_map(|event| match event {
                UnitOwnerTransportEvent::CaptureDrop { point, .. } => Some(point),
                _ => None,
            })
            .expect("the actual capture must release its input");
        // Keep every owner, slot, source and event position intact. There is no If
        // in this observation, so neither branch can own this release point.
        *point = UnitDropPoint::BranchExit { control, branch };
        assert!(!damaged.is_consistent(), "forged same-source edge {branch}");
    }
}
