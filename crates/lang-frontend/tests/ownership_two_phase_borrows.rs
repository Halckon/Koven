//! SPEC-0243: receiver reservation, activation, and call-scoped loan lifetime.
use lang_frontend::{
    diagnostic::{Diagnostic, DiagnosticDetail},
    lexer::lex,
    ownership_checking::{UnitDropPoint, UnitDropTarget, UnitReceiverOwnershipKind},
    parser::parse_file,
    source::SourceMap,
    type_checking::standard_environments,
};

#[path = "support/parser_test_assertions.rs"]
mod parser_test_assertions;

#[path = "support/borrow_rejection_unit.rs"]
mod borrow_rejection_unit;

fn source_text(body: &str) -> String {
    format!(
        "class Worker(var count: Int) {{\n\
             fun read(): Int = count\n\
             inout fun update(own count: Int): Unit {{}}\n\
             inout fun link(other: Worker): Unit {{}}\n\
             inout fun change(): Int = 2\n\
         }}\n\
         fun inspect(item: Worker): Int = 1\n\
         fun take(own item: Worker): Int = 1\n\
         fun immediate(inout item: Worker, own count: Int): Unit {{}}\n\
         {body}"
    )
}

fn checked_unit(
    body: &str,
    rooted: bool,
) -> (
    SourceMap,
    lang_frontend::ownership_checking::CompilationUnitOwnership,
) {
    let (sources, owned) = borrow_rejection_unit::checked(
        &source_text(body),
        "two_phase.ko",
        rooted,
        standard_environments(),
    );
    (sources, owned)
}

fn codes(diagnostics: &[Diagnostic]) -> Vec<String> {
    diagnostics.iter().map(|d| d.code().to_string()).collect()
}

#[test]
fn receiver_reservation_allows_completed_nested_reads() {
    for rooted in [false, true] {
        for value in [
            "worker.read()",
            "worker.count",
            "inspect(worker)",
            "inspect(worker) + worker.read()",
        ] {
            let (_, owned) = checked_unit(
                &format!("fun run(own worker: Worker): Unit {{ worker.update({value}) }}"),
                rooted,
            );
            assert!(
                owned.diagnostics().is_empty(),
                "{value}: {:?}",
                owned.diagnostics()
            );
        }
    }
}

#[test]
fn receiver_activation_keeps_callee_borrow_live_and_clears_invalid_facts() {
    let body = "fun run(own worker: Worker): Unit { worker.link(worker) }";
    for rooted in [false, true] {
        let (sources, owned) = checked_unit(body, rooted);
        let [diagnostic] = owned.diagnostics() else {
            panic!("one activation conflict: {:?}", owned.diagnostics());
        };
        assert_eq!(diagnostic.code().to_string(), "L0135");
        assert_eq!(sources.slice(diagnostic.primary_span()), Ok("worker"));
        let [DiagnosticDetail::Label(label)] = diagnostic.details() else {
            panic!("the conflicting loan must be attributed to source");
        };
        assert_eq!(sources.slice(label.span()), Ok("worker"));
        let text = source_text(body);
        assert_eq!(
            diagnostic.primary_span().start(),
            text.rfind("link(worker)").unwrap() + "link(".len()
        );
        assert_eq!(label.span().start(), text.rfind("worker.link").unwrap());
        assert_eq!(
            diagnostic.message(),
            "argument loan conflicts with receiver activation"
        );
        assert_eq!(label.message(), "conflicting loan starts here");
        assert!(owned.loans().is_empty());
        assert!(owned.receiver_facts().is_empty());
        assert!(owned.receiver_call_prefix_ends().is_empty());
        assert!(owned.receiver_call_return_ends().is_empty());
        assert!(owned.loan_action_observations().is_empty());
        assert!(owned.drops().is_empty());
        assert!(owned.deferred().is_empty());
        assert!(owned.validate().is_err());
    }
}

#[test]
fn receiver_reservation_forbids_nested_exclusive_and_move() {
    for rooted in [false, true] {
        for value in ["worker.change()", "take(worker)"] {
            let (_, owned) = checked_unit(
                &format!("fun run(own worker: Worker): Unit {{ worker.update({value}) }}"),
                rooted,
            );
            assert_eq!(codes(owned.diagnostics()), ["L0135"], "{value}");
            assert!(owned.loans().is_empty());
        }
    }
}

#[test]
fn ordinary_inout_arguments_remain_immediately_exclusive() {
    for rooted in [false, true] {
        let (_, owned) = checked_unit(
            "fun run(inout worker: Worker): Unit { immediate(&worker, worker.read()) }",
            rooted,
        );
        assert_eq!(codes(owned.diagnostics()), ["L0135"]);
    }
}

#[test]
fn receiver_reservation_allows_disjoint_fields_and_tracks_prefix_overlap() {
    for rooted in [false, true] {
        let (_, owned) = checked_unit(
            "class Pair(val left: Worker, val right: Worker)\n\
             fun run(own pair: Pair): Unit { pair.left.update(pair.right.change()) }",
            rooted,
        );
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    }
}

#[test]
fn this_reservation_blocks_nested_mutation_and_field_alias_arguments() {
    for rooted in [false, true] {
        for argument in ["change()", "this.change()", "takeThis(this)"] {
            let (_, owned) = checked_unit(
                &format!(
                    "class SelfWorker {{\n\
                 inout fun update(own value: Int): Unit {{}}\n\
                 inout fun change(): Int = 1\n\
                 inout fun run(): Unit {{ update({argument}) }}\n\
             }}\n\
             fun takeThis(own value: SelfWorker): Int = 1"
                ),
                rooted,
            );
            assert_eq!(codes(owned.diagnostics()), ["L0135"], "{argument}");
        }
    }
}

#[test]
fn this_reservation_allows_nested_readonly_receiver() {
    for rooted in [false, true] {
        let (_, owned) = checked_unit(
            "class SelfWorker(var count: Int) {\n\
             fun read(): Int = count\n\
             inout fun update(own value: Int): Unit {}\n\
             inout fun run(): Unit { update(read()); this.update(this.read()) }\n\
         }",
            rooted,
        );
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    }
}

#[test]
fn original_receiver_reservation_records_normal_and_return_retirement_on_unit() {
    for operand in ["worker.read()", "return"] {
        assert_receiver_reservation_lifecycle(operand);
    }
}

#[test]
fn aborting_operand_does_not_activate_or_unwind_receiver_reservation() {
    assert_receiver_reservation_lifecycle("error(\"stop\")");
}

fn assert_receiver_reservation_lifecycle(operand: &str) {
    use lang_frontend::ownership_checking::{
        UnitIterationCleanupAction, UnitLoanAction, UnitReceiverOwnershipTarget,
    };
    let call_text = format!("worker.update({operand})");
    let body = format!("fun run(own worker: Worker): Unit {{ {call_text} }}");
    for rooted in [false, true] {
        let (sources, unit) = checked_unit(&body, rooted);
        assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
        assert!(unit.deferred().is_empty(), "{:?}", unit.deferred());
        assert!(unit.clone().validate().is_ok());

        let [observation] = unit.loan_action_observations() else {
            panic!("actual action catalog for the one source");
        };
        let mut events = Vec::new();
        let mut reserved = None;
        for action in observation.actions() {
            match action {
                UnitLoanAction::ReceiverReserve(receiver) => {
                    assert!(reserved.replace(receiver).is_none());
                    assert_eq!(unit.receiver_fact(receiver.call()), Some(receiver));
                    assert_eq!(receiver.kind(), UnitReceiverOwnershipKind::ExclusiveLoan);
                    assert!(receiver.is_receiver_reservation());
                    assert_eq!(sources.slice(receiver.begin_span()), Ok("worker"));
                    assert_eq!(sources.slice(receiver.end_span()), Ok(call_text.as_str()));
                    assert_eq!(
                        receiver.activation_point(),
                        (operand == "worker.read()").then_some(receiver.call()),
                    );
                    let UnitReceiverOwnershipTarget::Place(place) = receiver.target() else {
                        panic!("actual named receiver place");
                    };
                    assert!(place.elements().is_empty());
                    let binding = unit
                        .bindings()
                        .iter()
                        .find(|b| b.symbol() == place.root())
                        .unwrap();
                    assert_eq!(
                        sources.slice(binding.declaration_span()),
                        Ok("own worker: Worker")
                    );
                    assert_eq!(place.root().source_unit(), receiver.call().source_unit());
                    events.push("reserve");
                }
                UnitLoanAction::ReceiverActivate(receiver) => {
                    assert_eq!(Some(receiver), reserved);
                    events.push("activate");
                }
                UnitLoanAction::ReceiverEnd(end)
                    if end.receiver().kind() == UnitReceiverOwnershipKind::ExclusiveLoan =>
                {
                    assert_eq!(Some(end.receiver()), reserved);
                    events.push("normal-end");
                }
                UnitLoanAction::Cleanup {
                    point,
                    action: UnitIterationCleanupAction::EndReceiverLoan(receiver),
                } if receiver.kind() == UnitReceiverOwnershipKind::ExclusiveLoan => {
                    assert_eq!(Some(receiver), reserved);
                    let UnitDropPoint::ControlTransfer(transfer) = *point else {
                        panic!("the exact receiver was retired on return");
                    };
                    assert_eq!(transfer.source_unit(), receiver.call().source_unit());
                    let source = receiver.begin_span().source_id();
                    let parsed = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
                    let node = parsed
                        .ast()
                        .expressions()
                        .get(transfer.expression())
                        .unwrap();
                    assert_eq!(sources.slice(node.span()), Ok("return"));
                    events.push("prefix-end");
                }
                _ => {}
            }
        }
        match operand {
            "return" => assert_eq!(events, ["reserve", "prefix-end"]),
            "worker.read()" => assert_eq!(events, ["reserve", "activate", "normal-end"]),
            _ => assert_eq!(events, ["reserve"], "abort does not unwind"),
        }
    }
}

#[test]
fn loop_exits_and_branch_returns_do_not_leak_reservations() {
    for rooted in [false, true] {
        for exit in ["break", "continue"] {
            let (sources, owned) = checked_unit(
                &format!(
                    "fun run(own worker: Worker, flag: Boolean): Unit {{\n\
                     while (flag) {{ worker.update({exit}) }}\n\
                     worker.update(worker.read())\n\
                 }}"
                ),
                rooted,
            );
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            let reservations: Vec<_> = owned
                .receiver_facts()
                .iter()
                .filter(|fact| fact.is_receiver_reservation())
                .collect();
            assert_eq!(reservations.len(), 2);
            // Bind each observed activation to its original call, not just a count.
            assert_ne!(reservations[0].call(), reservations[1].call());
            assert_eq!(
                sources.slice(reservations[0].end_span()).unwrap(),
                format!("worker.update({exit})")
            );
            assert_eq!(
                sources.slice(reservations[1].end_span()).unwrap(),
                "worker.update(worker.read())"
            );
            for reservation in &reservations {
                assert_eq!(sources.slice(reservation.begin_span()).unwrap(), "worker");
            }
            assert_eq!(reservations[0].activation_point(), None);
            assert_eq!(
                reservations[1].activation_point(),
                Some(reservations[1].call())
            );
        }
        let (sources, owned) = checked_unit(
            "fun run(own worker: Worker, flag: Boolean): Unit { worker.update(if (flag) { return } else { worker.read() }) }",
            rooted,
        );
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        let reservations: Vec<_> = owned
            .receiver_facts()
            .iter()
            .filter(|fact| fact.is_receiver_reservation())
            .collect();
        let [reservation] = reservations.as_slice() else {
            panic!("one actual outer receiver reservation");
        };
        assert_eq!(sources.slice(reservation.begin_span()).unwrap(), "worker");
        assert_eq!(
            sources.slice(reservation.end_span()).unwrap(),
            "worker.update(if (flag) { return } else { worker.read() })"
        );
        assert_eq!(reservation.activation_point(), Some(reservation.call()));
    }
}

#[test]
fn this_and_field_borrow_arguments_stay_live_until_activation() {
    for rooted in [false, true] {
        for operand in ["count", "this.count", "this", "(this)"] {
            let param = if operand.contains("count") {
                "Int"
            } else {
                "Counter"
            };
            let (sources, owned) = checked_unit(
                &format!(
                    "class Counter(var count: Int) {{\n\
                 inout fun set(value: {param}): Unit {{}}\n\
                 inout fun test(): Unit {{ set({operand}) }}\n\
             }}"
                ),
                rooted,
            );
            assert_eq!(codes(owned.diagnostics()), ["L0135"], "{operand}");
            assert_eq!(
                sources
                    .slice(owned.diagnostics()[0].primary_span())
                    .unwrap(),
                operand
            );
            assert!(owned.loans().is_empty());
        }
    }
}

#[test]
fn reservations_keep_known_and_unknown_index_alias_rules() {
    for rooted in [false, true] {
        for (index, expected) in [
            ("0", vec!["L0135"]),
            ("1", vec![]),
            ("index", vec!["L0135"]),
        ] {
            let (_, owned) = checked_unit(
                &format!(
                    "fun run(own workers: MutableList<Worker>, index: Int): Unit {{ workers[0].update(workers[{index}].change()) }}"
                ),
                rooted,
            );
            assert_eq!(codes(owned.diagnostics()), expected, "{index}");
        }
        let (_, owned) = checked_unit(
            "fun run(own workers: MutableList<Worker>): Unit { workers[0].update(workers[0].read()) }",
            rooted,
        );
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    }
}

#[test]
fn receiver_reservation_holds_owner_and_borrow_temporary_through_call() {
    for rooted in [false, true] {
        let (sources, owned) = checked_unit(
            "class Holder { inout fun update(text: String, own count: Int): Unit {}\nfun read(): Int = 1 }\n\
         fun run(own holder: Holder): Unit { holder.update(\"a\" + \"b\", holder.read()) }",
            rooted,
        );
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
        let reservation = owned
            .receiver_facts()
            .iter()
            .find(|fact| fact.is_receiver_reservation())
            .unwrap();
        let holder_drop = owned
            .drops()
            .iter()
            .find(|fact| {
                matches!(fact.target(), UnitDropTarget::Named(_))
                    && sources
                        .slice(fact.value_origin())
                        .unwrap()
                        .contains("holder")
            })
            .unwrap();
        assert_eq!(
            holder_drop.point(),
            UnitDropPoint::CallReturn(reservation.call())
        );
        let text_drop = owned
            .drops()
            .iter()
            .find(|fact| {
                matches!(fact.target(), UnitDropTarget::Temporary(_))
                    && sources.slice(fact.value_origin()).unwrap() == "\"a\" + \"b\""
            })
            .unwrap();
        assert_eq!(
            text_drop.point(),
            UnitDropPoint::CallReturn(reservation.call())
        );
        assert!(owned.validate().is_ok());
    }
}

#[test]
fn move_during_reservation_precedes_non_owning_move_diagnostic() {
    for rooted in [false, true] {
        let (_, owned) = checked_unit(
            "fun run(inout worker: Worker): Unit { worker.update(take(worker)) }",
            rooted,
        );
        assert_eq!(codes(owned.diagnostics()), ["L0135"]);
        assert!(owned.loans().is_empty());
    }
}

#[test]
fn overload_trials_publish_only_selected_receiver_and_argument_facts() {
    for rooted in [false, true] {
        let (sources, owned) = checked_unit(
            "class Counter {\n\
             fun read(): Int = 1\n\
             inout fun set(own next: Int): Unit {}\n\
             fun set(next: String): Unit {}\n\
         }\n\
         fun run(own counter: Counter): Unit { counter.set(counter.read()) }",
            rooted,
        );
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
        // Unit publishes receiver effects separately from argument loans. Preserve
        // both selected receivers and reject any leaked argument-overload facts.
        assert!(owned.loans().is_empty());
        assert_eq!(owned.receiver_facts().len(), 2);
        assert_eq!(
            owned
                .receiver_facts()
                .iter()
                .filter(|fact| fact.is_receiver_reservation())
                .count(),
            1
        );
        for (call, kind, reserved) in [
            (
                "counter.set(counter.read())",
                UnitReceiverOwnershipKind::ExclusiveLoan,
                true,
            ),
            (
                "counter.read()",
                UnitReceiverOwnershipKind::SharedLoan,
                false,
            ),
        ] {
            let matching: Vec<_> = owned
                .receiver_facts()
                .iter()
                .filter(|fact| sources.slice(fact.end_span()).unwrap() == call)
                .collect();
            let [fact] = matching.as_slice() else {
                panic!("one selected receiver for {call}: {matching:?}");
            };
            assert_eq!(fact.kind(), kind);
            assert_eq!(fact.is_receiver_reservation(), reserved);
        }
        assert!(owned.validate().is_ok());
    }
}

#[test]
fn owned_implicit_receiver_cannot_move_during_outer_reservation() {
    for rooted in [false, true] {
        for operand in ["finish()", "this.finish()"] {
            let (_, owned) = checked_unit(
                &format!(
                    "class Counter {{\n\
                 own fun finish(): Int = 1\n\
                 inout fun set(own value: Int): Unit {{}}\n\
                 inout fun run(): Unit {{ set({operand}) }}\n\
             }}"
                ),
                rooted,
            );
            assert_eq!(codes(owned.diagnostics()), ["L0135"], "{operand}");
        }
    }
}

#[test]
fn conditional_capture_loan_cannot_disappear_before_receiver_activation() {
    for rooted in [false, true] {
        let (_, owned) = checked_unit(
            "class Counter {\n\
             fun read(): Int = 1\n\
             inout fun set(action: () -> Unit): Unit {}\n\
         }\n\
         fun run(own counter: Counter, flag: Boolean): Unit {\n\
             counter.set(if (flag) ({ val n = counter.read() }) else ({}))\n\
         }",
            rooted,
        );
        assert_eq!(codes(owned.diagnostics()), ["L0135"]);
        assert!(owned.loans().is_empty());
    }
}

#[test]
fn completed_nested_call_releases_conditional_temporary_capture() {
    for rooted in [false, true] {
        let (sources, owned) = checked_unit(
            "class Counter {\n\
                 fun read(): Int = 1\n\
                 inout fun set(own value: Int): Unit {}\n\
             }\n\
             fun inspectAction(action: () -> Unit): Int = 0\n\
             fun run(own counter: Counter, flag: Boolean): Unit {\n\
                 counter.set(inspectAction(if (flag) ({ val n = counter.read() }) else ({})))\n\
             }",
            rooted,
        );
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        let reservations: Vec<_> = owned
            .receiver_facts()
            .iter()
            .filter(|fact| fact.is_receiver_reservation())
            .collect();
        let [reservation] = reservations.as_slice() else {
            panic!("one original outer reservation");
        };
        assert_eq!(sources.slice(reservation.begin_span()), Ok("counter"));
        assert_eq!(
            sources.slice(reservation.end_span()),
            Ok("counter.set(inspectAction(if (flag) ({ val n = counter.read() }) else ({})))")
        );
        assert_eq!(reservation.activation_point(), Some(reservation.call()));
    }
}

#[test]
fn explicit_this_inout_is_immediate_and_respects_readonly_capability() {
    for rooted in [false, true] {
        let (_, owned) = checked_unit(
            "class Counter {\n\
             fun read(): Int = 1\n\
             inout fun run(): Unit { exclusiveThis(&this, read()) }\n\
         }\n\
         fun exclusiveThis(inout target: Counter, own value: Int): Unit {}",
            rooted,
        );
        assert_eq!(codes(owned.diagnostics()), ["L0135"]);
        let (_, owned) = checked_unit(
            "class Counter { fun run(): Unit { exclusiveThis(&this) } }\n\
         fun exclusiveThis(inout target: Counter): Unit {}",
            rooted,
        );
        assert_eq!(codes(owned.diagnostics()), ["L0134"]);
    }
}
