//! Source-provider ownership and loan semantics through the Unit pipeline.
use lang_frontend::type_checking::standard_environments;

#[path = "support/borrow_rejection_unit.rs"]
mod borrow_rejection_unit;
#[path = "support/parser_test_assertions.rs"]
mod parser_test_assertions;
#[path = "support/nullable_ownership_unit.rs"]
mod unit_ownership_evidence;

fn loan_units(
    text: &str,
    mut check: impl FnMut(
        &lang_frontend::source::SourceMap,
        &lang_frontend::ownership_checking::CompilationUnitOwnership,
    ),
) {
    for rooted in [false, true] {
        let (sources, owned) =
            borrow_rejection_unit::checked(text, "iteration.ko", rooted, standard_environments());
        check(&sources, &owned);
    }
}

#[test]
fn source_loan_prevents_move_replacement_and_exclusive_access() {
    for (parameter, body, expected) in [
        ("own xs: List<Int>", "consume(xs)\nbreak", "xs"),
        ("xs: List<Int>", "consume(xs)\nbreak", "xs"),
        ("inout xs: List<Int>", "replace(&xs)\nbreak", "&"),
        ("inout xs: List<Int>", "xs = listOf(2)\nbreak", "xs"),
    ] {
        loan_units(
            &format!(
                "fun consume(own xs: List<Int>) {{}}\nfun replace(inout xs: List<Int>) {{}}\nfun run({parameter}) {{ for (_ in xs) {{ {body} }} }}"
            ),
            |sources, owned| {
                assert_eq!(
                    owned.diagnostics().len(),
                    1,
                    "{body}: {:?}",
                    owned.diagnostics()
                );
                assert_eq!(owned.diagnostics()[0].code().to_string(), "L0135", "{body}");
                assert_eq!(
                    sources
                        .slice(owned.diagnostics()[0].primary_span())
                        .unwrap(),
                    expected
                );
                assert!(owned.drops().is_empty(), "invalid plans must not escape");
                assert!(owned.clone().validate().is_err());
            },
        );
    }
}

#[test]
fn element_and_component_bindings_cannot_transfer_move_only_owners() {
    for (element, binding, prefix) in [
        ("Node", "n", ""),
        (
            "Pair",
            "(n, _)",
            "value class Pair(val node: Node, val flag: Boolean)",
        ),
    ] {
        loan_units(
            &format!(
                "class Node {{}}\n{prefix}\nfun consume(own n: Node) {{}}\nfun run(xs: List<{element}>) {{ for ({binding} in xs) {{ consume(n)\nbreak }} }}"
            ),
            |_, owned| {
                assert_eq!(owned.diagnostics().len(), 1, "{:?}", owned.diagnostics());
                assert_eq!(owned.diagnostics()[0].code().to_string(), "L0133");
                assert!(owned.clone().validate().is_err());
            },
        );
    }
}

#[test]
fn source_owner_is_not_dropped_until_iteration_exits() {
    use lang_frontend::ownership_checking::{
        UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action, UnitIterationExitKind,
        UnitLoanTarget,
    };
    for (text, temporary) in [
        ("fun run(own xs: List<Int>) { for (_ in xs) {} }", false),
        ("fun run() { for (_ in listOf(1)) {} }", true),
    ] {
        loan_units(text, |sources, owned| {
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            let [plan] = owned.iterations() else {
                panic!("one Unit provider")
            };
            let descriptor = plan.descriptor();
            let [single] = owned.drops() else {
                panic!("one source drop: {:?}", owned.drops())
            };
            let expected = if temporary {
                assert_eq!(
                    plan.source(),
                    Some(&UnitLoanTarget::Temporary(descriptor.source()))
                );
                assert_eq!(sources.slice(single.value_origin()), Ok("listOf(1)"));
                UnitDropTarget::Temporary(descriptor.source())
            } else {
                let Some(UnitLoanTarget::Place(place)) = plan.source() else {
                    panic!("named root")
                };
                assert_eq!(
                    place.root().source_unit(),
                    descriptor.statement().source_unit()
                );
                assert_eq!(sources.slice(single.value_origin()), Ok("xs"));
                UnitDropTarget::Named(place.root())
            };
            assert_eq!(single.target(), expected);
            assert_eq!(
                single.point(),
                UnitDropPoint::LoopExit(descriptor.statement())
            );
            let exhausted = plan
                .exits()
                .iter()
                .find(|exit| exit.kind() == UnitIterationExitKind::Exhaustion)
                .unwrap();
            let actions = exhausted.actions();
            let end = actions
                .iter()
                .position(|a| matches!(a, Action::EndSource(s) if *s == descriptor.statement()))
                .unwrap();
            let drop = actions
                .iter()
                .position(|a| matches!(a, Action::Drop(fact) if fact == single))
                .unwrap();
            assert!(
                end < drop,
                "the exact provider borrow ends before the backing owner drop"
            );
            assert!(owned.clone().validate().is_ok());
        });
    }
}

#[test]
fn returns_and_nested_loops_keep_the_outer_provider_loan_active() {
    for body in [
        "return xs",
        "for (_ in xs) { break }\nreturn xs",
        "read(xs)\nreturn xs",
    ] {
        let text = format!(
            "fun read(xs: List<Int>) {{}}\nfun run(own xs: List<Int>): List<Int> {{ for (_ in xs) {{ {body} }}; return xs }}"
        );
        loan_units(&text, |sources, owned| {
            assert_eq!(
                owned.diagnostics().len(),
                1,
                "{body}: {:?}",
                owned.diagnostics()
            );
            assert_eq!(owned.diagnostics()[0].code().to_string(), "L0135");
            let operand_start = text.find("return xs").unwrap() + "return ".len();
            assert_eq!(
                owned.diagnostics()[0].primary_span().start(),
                operand_start,
                "the diagnostic must point to the return operand inside the loop"
            );
            assert_eq!(
                sources.slice(owned.diagnostics()[0].primary_span()),
                Ok("xs")
            );
            assert!(owned.clone().validate().is_err());
        });
    }
    loan_units(
        "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>): List<Int> { for (n in xs) { read(xs)\nfor (m in xs) { val x: Int = m } }; return xs }",
        |_, owned| {
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            assert!(owned.clone().validate().is_ok());
        },
    );
}

#[test]
fn borrowed_iteration_binding_preserves_copy_inout_and_capture_rules() {
    for (text, code) in [
        (
            "fun change(inout n: Int) {}\nfun run(xs: List<Int>) { for (n in xs) { change(&n) } }",
            "L0134",
        ),
        (
            // A Shared element never grants a mutable field place in Unit.
            "class Node(var field: Int) {}\nfun run(xs: List<Node>) { for (n in xs) { n.field = 2 } }",
            "L0134",
        ),
        (
            "class Node {}\nfun consume(n: Node) {}\nfun run(xs: List<Node>) { for (n in xs) { val capture = move { consume(n) } } }",
            "L0138",
        ),
        (
            "class Node {}\nfun run(xs: List<Node>): Node { for (n in xs) { return n }; return Node() }",
            "L0133",
        ),
    ] {
        loan_units(text, |_, owned| {
            assert_eq!(
                owned.diagnostics().len(),
                1,
                "{text}: {:?}",
                owned.diagnostics()
            );
            assert_eq!(owned.diagnostics()[0].code().to_string(), code);
            assert!(owned.iterations().is_empty());
            assert!(owned.clone().validate().is_err());
        });
    }
    loan_units(
        "fun run(xs: List<Int>): Int { for (n in xs) { return n }; return 0 }",
        |_, owned| {
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            assert!(owned.clone().validate().is_ok());
        },
    );
}

#[test]
fn copyable_fields_are_reads_through_the_borrowed_element() {
    for declaration in [
        "value class Point(val x: Int)",
        "class Point(val x: Int) {}",
    ] {
        loan_units(
            &format!(
                "{declaration}\nfun run(xs: List<Point>) {{ for (p in xs) {{ val n: Int = p.x }} }}"
            ),
            |_, owned| {
                assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
                assert!(owned.clone().validate().is_ok());
            },
        );
    }
}

#[test]
fn source_category_plans_preserve_place_and_owner_capabilities() {
    use lang_frontend::ownership_checking::{
        UnitDropTarget as DropTarget, UnitIterationCleanupAction as Action,
        UnitIterationSourceAccess as Access, UnitLoanTarget as LoanTarget,
    };
    for (parameter, source, fields, access) in [
        ("own xs: List<Int>", "xs", 0, Access::Owned),
        ("xs: List<Int>", "xs", 0, Access::Shared),
        ("inout xs: List<Int>", "xs", 0, Access::Exclusive),
        ("own h: Holder", "h.xs", 1, Access::Owned),
        ("h: Holder", "h.xs", 1, Access::Shared),
    ] {
        loan_units(
            &format!(
                "class Holder(val xs: List<Int>) {{}}\nfun run({parameter}) {{ for (_ in {source}) {{}} }}"
            ),
            |_, owned| {
                assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
                let plan = &owned.iterations()[0];
                let Some(LoanTarget::Place(place)) = plan.source() else {
                    panic!("expected source place")
                };
                assert_eq!(place.fields().len(), fields);
                assert_eq!(plan.source_access(), access, "{parameter}");
                assert_eq!(
                    place.root().source_unit(),
                    plan.descriptor().statement().source_unit()
                );
                let drops = plan.exits().iter().flat_map(|exit| exit.actions()).filter(|action| matches!(action, Action::Drop(fact) if fact.target() == DropTarget::Named(place.root()))).count();
                assert_eq!(drops, usize::from(access == Access::Owned), "{parameter}");
                assert!(owned.clone().validate().is_ok());
            },
        );
    }
}

#[test]
fn provider_loan_ends_before_an_inout_source_is_replaced_after_the_loop() {
    use lang_frontend::ownership_checking::{
        UnitIterationCleanupAction as Action, UnitIterationExitKind as IterationExitKind,
        UnitLoanTarget as LoanTarget,
    };

    for (parameter, source, replacement) in [
        ("inout xs: List<Int>", "xs", "xs = listOf(2)"),
        ("inout h: Holder", "h.xs", "h.xs = listOf(2)"),
    ] {
        loan_units(
            &format!(
                "class Holder(var xs: List<Int>) {{}}\nfun run({parameter}) {{ for (_ in {source}) {{ break }}\n{replacement} }}"
            ),
            |_, owned| {
                assert!(
                    owned.diagnostics().is_empty(),
                    "{source}: {:?}",
                    owned.diagnostics()
                );
                let plan = &owned.iterations()[0];
                assert!(matches!(plan.source(), Some(LoanTarget::Place(_))));
                assert_eq!(
                    plan.exits()
                        .iter()
                        .filter(|exit| matches!(exit.kind(), IterationExitKind::Exhaustion))
                        .count(),
                    1
                );
                assert_eq!(
                    plan.exits()
                        .iter()
                        .filter(|exit| matches!(exit.kind(), IterationExitKind::Break(_)))
                        .count(),
                    1
                );
                let statement = plan.descriptor().statement();
                for exit in plan.exits().iter().filter(|exit| {
                    matches!(
                        exit.kind(),
                        IterationExitKind::Exhaustion | IterationExitKind::Break(_)
                    )
                }) {
                    let actions = exit.actions();
                    let finish = actions
                    .iter()
                    .position(|action| matches!(action, Action::FinishProvider(id) if *id == statement))
                    .unwrap();
                    let end = actions
                        .iter()
                        .position(
                            |action| matches!(action, Action::EndSource(id) if *id == statement),
                        )
                        .unwrap();
                    assert_eq!(end, finish + 1, "{source}: {:?}", exit.kind());
                    assert_eq!(
                        actions
                            .iter()
                            .filter(|action| matches!(action, Action::FinishProvider(_)))
                            .count(),
                        1
                    );
                    assert_eq!(
                        actions
                            .iter()
                            .filter(|action| matches!(action, Action::EndSource(_)))
                            .count(),
                        1
                    );
                }
                assert!(owned.clone().validate().is_ok());
            },
        );
    }
}

#[test]
fn explicit_this_field_source_has_the_same_provider_loan_as_a_bare_field() {
    use lang_frontend::ownership_checking::UnitLoanTarget;

    for (source, target) in [
        ("xs", "xs"),
        ("this.xs", "xs"),
        ("(this).xs", "xs"),
        ("xs", "this.xs"),
        ("this.xs", "this.xs"),
    ] {
        let text = format!(
            "class Holder(var xs: List<Int>) {{ inout fun scan(): Unit {{ for (_ in {source}) {{ {target} = listOf(2) }} }} }}"
        );
        loan_units(&text, |_, owned| {
            let [diagnostic] = owned.diagnostics() else {
                panic!("{source} / {target}: {:?}", owned.diagnostics());
            };
            assert_eq!(diagnostic.code().to_string(), "L0135");
            assert!(owned.iterations().is_empty());
            assert!(owned.clone().validate().is_err());
        });
    }

    loan_units(
        "class Holder(var xs: List<Int>) { inout fun scan(): Unit { for (_ in this.xs) {} } }",
        |_, owned| {
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            assert!(matches!(
                owned.iterations()[0].source(),
                Some(UnitLoanTarget::Place(_))
            ));
            assert!(owned.clone().validate().is_ok());
        },
    );
}

#[test]
fn explicit_this_field_does_not_upgrade_a_borrowed_receiver_for_inout_calls() {
    for mode in ["borrow", "own"] {
        let text = format!(
            "class Cell(var n: Int) {{ inout fun set(): Unit {{ n = 1 }} }}\nclass Holder(val cell: Cell) {{ {mode} fun bad(): Unit {{ this.cell.set() }} }}"
        );
        loan_units(&text, |_, owned| {
            let [diagnostic] = owned.diagnostics() else {
                panic!("{mode}: {:?}", owned.diagnostics());
            };
            assert_eq!(diagnostic.code().to_string(), "L0134");
            assert!(owned.clone().validate().is_err());
        });
    }

    loan_units(
        "class Cell(var n: Int) { inout fun set(): Unit { n = 1 } }\nclass Holder(val cell: Cell) { inout fun good(): Unit { this.cell.set() } }",
        |_, owned| {
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            assert!(owned.clone().validate().is_ok());
        },
    );
}

#[test]
fn explicit_this_field_respects_receiver_capability_for_writes_and_captures() {
    for (mode, target) in [("borrow", "xs"), ("borrow", "this.xs"), ("own", "this.xs")] {
        let text = format!(
            "class Holder(var xs: List<Int>) {{ {mode} fun bad(): Unit {{ {target} = listOf(2) }} }}"
        );
        loan_units(&text, |_, owned| {
            let [diagnostic] = owned.diagnostics() else {
                panic!("{mode} / {target}: {:?}", owned.diagnostics());
            };
            // Receiver mode itself does not grant a mutable field place.
            assert_eq!(diagnostic.code().to_string(), "L0134", "{mode} / {target}");
            assert!(owned.clone().validate().is_err());
        });
    }

    loan_units(
        "class Holder(var xs: List<Int>) { inout fun good(): Unit { this.xs = listOf(2) } }",
        |_, owned| {
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            assert!(owned.clone().validate().is_ok());
        },
    );

    for text in [
        "class Cell(var n: Int) { inout fun set(): Unit { n = 1 } }\nclass Holder(val cell: Cell) { inout fun bad(): Unit { val f: () -> Unit = { this.cell.set() } } }",
        "class Cell(var n: Int) { inout fun set(): Unit { n = 1 }\ninout fun bad(): Unit { val f: () -> Unit = { set() } } }",
    ] {
        loan_units(text, |_, owned| {
            let [diagnostic] = owned.diagnostics() else {
                panic!("{text}: {:?}", owned.diagnostics());
            };
            assert_eq!(
                diagnostic.code().to_string(),
                "L0135",
                "{text}: {diagnostic:?}"
            );
            assert!(owned.clone().validate().is_err());
        });
    }
}

#[test]
fn source_reuse_and_moved_entry_follow_the_original_owner() {
    use lang_frontend::ownership_checking::{
        UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action, UnitLoanTarget,
    };
    loan_units(
        "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>) { for (_ in xs) { break }; read(xs) }",
        |sources, owned| {
            let [plan] = owned.iterations() else {
                panic!("one loop plan");
            };
            let Some(UnitLoanTarget::Place(place)) = plan.source() else {
                panic!("original source place")
            };
            let target = UnitDropTarget::Named(place.root());
            assert!(
                !plan
                    .exits()
                    .iter()
                    .flat_map(|exit| exit.actions())
                    .any(|action| matches!(action, Action::Drop(fact) if fact.target() == target))
            );
            let named = owned
                .drops()
                .iter()
                .filter(|fact| fact.target() == target)
                .collect::<Vec<_>>();
            let [drop] = named.as_slice() else {
                panic!("exactly one source owner drop: {named:?}");
            };
            assert!(matches!(drop.point(), UnitDropPoint::CallReturn(_)));
            let origin = drop.value_origin();
            let text = sources.source_text(origin.source_id()).unwrap();
            assert_eq!(sources.slice(origin), Ok("xs"));
            assert_eq!(origin.start(), text.find("own xs").unwrap() + "own ".len());
            assert!(owned.clone().validate().is_ok());
        },
    );
    loan_units(
        "fun consume(own xs: List<Int>) {}\nfun run(own xs: List<Int>) { consume(xs)\nfor (_ in xs) {} }",
        |sources, owned| {
            let [diagnostic] = owned.diagnostics() else {
                panic!("{:?}", owned.diagnostics());
            };
            assert_eq!(diagnostic.code().to_string(), "L0131");
            let primary = diagnostic.primary_span();
            let label = diagnostic
                .details()
                .iter()
                .find_map(|detail| match detail {
                    lang_frontend::diagnostic::DiagnosticDetail::Label(label) => Some(label.span()),
                    _ => None,
                })
                .expect("original move site");
            let text = sources.source_text(primary.source_id()).unwrap();
            assert_eq!(sources.slice(primary), Ok("xs"));
            assert_eq!(primary.start(), text.rfind("xs").unwrap());
            assert_eq!(sources.slice(label), Ok("xs"));
            assert_eq!(
                label.start(),
                text.find("consume(xs)").unwrap() + "consume(".len()
            );
            assert!(owned.iterations().is_empty());
            assert!(owned.clone().validate().is_err());
        },
    );
}

#[test]
fn component_bindings_end_in_reverse_order_without_owning_element_drops() {
    use lang_frontend::ownership_checking::{
        OwnershipBindingKind, UnitIterationCleanupAction as Action,
        UnitIterationExitKind as IterationExitKind,
    };
    loan_units(
        "class Node {}\nvalue class Parts(val first: Node, val flag: Int, val second: Node)\nfun run(xs: List<Parts>) { for ((a, _, b) in xs) { continue } }",
        |sources, owned| {
            let plan = &owned.iterations()[0];
            assert_eq!(
                plan.bindings()
                    .iter()
                    .map(|binding| sources.slice(binding.declaration_span()).unwrap())
                    .collect::<Vec<_>>(),
                ["a", "b"]
            );
            assert!(
                plan.bindings()
                    .iter()
                    .all(|binding| binding.kind() == OwnershipBindingKind::Shared)
            );
            let exit = plan
                .exits()
                .iter()
                .find(|exit| matches!(exit.kind(), IterationExitKind::Continue(_)))
                .unwrap();
            let ended = exit
                .actions()
                .iter()
                .filter_map(|action| match action {
                    Action::EndBinding { statement, symbol } => {
                        assert_eq!(*statement, plan.descriptor().statement());
                        Some(*symbol)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(
                ended,
                plan.bindings()
                    .iter()
                    .rev()
                    .map(|binding| binding.symbol())
                    .collect::<Vec<_>>()
            );
            assert!(
                !exit
                    .actions()
                    .iter()
                    .any(|action| matches!(action, Action::Drop(_)))
            );
            assert!(owned.clone().validate().is_ok());
        },
    );
}

#[test]
fn indexed_temporary_source_keeps_the_backing_container_owner() {
    use lang_frontend::{
        ownership_checking::{UnitDropPoint, UnitDropTarget, UnitLoanTarget},
        parser::Expression,
        type_checking::UnitExpressionId,
    };
    for jump in ["", "break", "continue", "return"] {
        let text = format!("fun run() {{ for (_ in listOf(listOf(1))[0]) {{ {jump} }} }}");
        for rooted in [false, true] {
            let (sources, parsed, owned, names, _) = unit_ownership_evidence::checked_with_evidence(
                &text,
                "iteration.ko",
                rooted,
                standard_environments(),
            );
            assert!(
                owned.diagnostics().is_empty(),
                "{jump}: {:?}",
                owned.diagnostics()
            );
            let [plan] = owned.iterations() else {
                panic!("one provider");
            };
            let unit = names.names().index().source_units()[0].id();
            let descriptor = plan.descriptor();
            assert_eq!(descriptor.source().source_unit(), unit);
            let Expression::Index { receiver, .. } = parsed
                .ast()
                .expressions()
                .get(descriptor.source().expression())
                .unwrap()
                .payload()
            else {
                panic!("indexed iteration source");
            };
            let owner = UnitExpressionId::new(unit, *receiver);
            assert_eq!(plan.source(), Some(&UnitLoanTarget::Temporary(owner)));
            let drops = owned
                .drops()
                .iter()
                .filter(|fact| matches!(fact.target(), UnitDropTarget::Temporary(_)))
                .collect::<Vec<_>>();
            assert_eq!(
                drops.len(),
                if matches!(jump, "break" | "return") {
                    2
                } else {
                    1
                },
                "{jump}"
            );
            for drop in &drops {
                assert_eq!(drop.target(), UnitDropTarget::Temporary(owner));
                assert_eq!(sources.slice(drop.value_origin()), Ok("listOf(listOf(1))"));
            }
            assert_eq!(
                drops
                    .iter()
                    .filter(|drop| drop.point() == UnitDropPoint::LoopExit(descriptor.statement()))
                    .count(),
                1
            );
            if matches!(jump, "break" | "return") {
                let jumped = drops
                    .iter()
                    .find_map(|drop| match drop.point() {
                        UnitDropPoint::ControlTransfer(id) => Some(id),
                        _ => None,
                    })
                    .expect("backing owner is released once on the transfer edge");
                assert_eq!(jumped.source_unit(), unit);
                assert_eq!(
                    sources.slice(
                        parsed
                            .ast()
                            .expressions()
                            .get(jumped.expression())
                            .unwrap()
                            .span()
                    ),
                    Ok(jump)
                );
            }
            assert!(owned.validate().is_ok());
        }
    }
}

#[test]
fn source_index_exit_cleans_only_the_evaluated_backing_owner() {
    use lang_frontend::{
        ownership_checking::{UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action},
        parser::Expression,
        type_checking::UnitExpressionId,
    };
    let text =
        "fun run(flag: Boolean) { for (_ in listOf(listOf(1))[if (flag) return else 0]) {} }";
    for rooted in [false, true] {
        let (sources, parsed, owned, names, _) = unit_ownership_evidence::checked_with_evidence(
            text,
            "iteration.ko",
            rooted,
            standard_environments(),
        );
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        let [plan] = owned.iterations() else {
            panic!("one normal provider");
        };
        let unit = names.names().index().source_units()[0].id();
        let jump = parsed
            .ast()
            .expressions()
            .iter()
            .find_map(|(id, node)| {
                matches!(node.payload(), Expression::Return { .. })
                    .then_some(UnitExpressionId::new(unit, id))
            })
            .unwrap();
        let origin = parsed
            .ast()
            .expressions()
            .get(plan.descriptor().source().expression())
            .unwrap();
        let Expression::Index { receiver, .. } = origin.payload() else {
            panic!("actual indexed source");
        };
        let owner = UnitDropTarget::Temporary(UnitExpressionId::new(unit, *receiver));
        let transfer = UnitDropPoint::ControlTransfer(jump);
        let abrupt = owned
            .drops()
            .iter()
            .filter(|fact| fact.point() == transfer)
            .collect::<Vec<_>>();
        let [abrupt] = abrupt.as_slice() else {
            panic!("one acquired backing owner: {abrupt:?}");
        };
        let normal = owned
            .drops()
            .iter()
            .find(|fact| {
                fact.point() == UnitDropPoint::LoopExit(plan.descriptor().statement())
                    && fact.target() == owner
            })
            .expect("the same backing owner survives until normal exhaustion");
        assert_eq!(abrupt.target(), owner);
        assert_eq!(abrupt.value_origin(), normal.value_origin());
        assert_eq!(
            sources.slice(normal.value_origin()),
            Ok("listOf(listOf(1))")
        );
        assert!(
            owned
                .iteration_cleanup_at(transfer)
                .into_iter()
                .flatten()
                .all(|action| {
                    !matches!(action, Action::FinishProvider(_) | Action::EndSource(_))
                }),
            "the return happens before creating the provider"
        );
        assert!(owned.validate().is_ok());
    }
    // Static frontend analysis only: the non-returning source has no executable cleanup fact.
    loan_units(
        "fun run() { for (_ in listOf(listOf(1))[error(\"stop\")]) {} }",
        |_, abort| {
            assert!(abort.diagnostics().is_empty());
            assert!(abort.drops().is_empty());
            assert!(abort.iterations().is_empty());
        },
    );
}

#[test]
fn source_borrow_conflicts_with_an_earlier_exclusive_argument() {
    loan_units(
        "fun use(inout xs: List<Int>, n: Int) {}\nfun run(inout xs: List<Int>, flag: Boolean) { use(&xs, if (flag) { for (_ in xs) {}\n0 } else 0) }",
        |_, owned| {
            assert_eq!(owned.diagnostics().len(), 1, "{:?}", owned.diagnostics());
            assert_eq!(owned.diagnostics()[0].code().to_string(), "L0135");
            assert!(owned.iterations().is_empty());
            assert!(owned.clone().validate().is_err());
        },
    );
}

#[test]
fn multi_index_source_keeps_the_original_temporary_owner() {
    use lang_frontend::{
        ownership_checking::{UnitDropPoint, UnitDropTarget, UnitLoanTarget},
        parser::Expression,
        type_checking::UnitExpressionId,
    };
    for index in ["0", "if (flag) return else 0"] {
        let text = format!(
            "fun run(flag: Boolean) {{ for (_ in listOf(listOf(listOf(1)))[0][{index}]) {{}} }}"
        );
        for rooted in [false, true] {
            let (sources, parsed, owned, names, _) = unit_ownership_evidence::checked_with_evidence(
                &text,
                "iteration.ko",
                rooted,
                standard_environments(),
            );
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            let [plan] = owned.iterations() else {
                panic!("one Unit provider");
            };
            let unit = names.names().index().source_units()[0].id();
            let owner = parsed
                .ast()
                .expressions()
                .iter()
                .find_map(|(id, node)| {
                    (sources.slice(node.span()) == Ok("listOf(listOf(listOf(1)))")
                        && matches!(node.payload(), Expression::Call { .. }))
                    .then_some((UnitExpressionId::new(unit, id), node.span()))
                })
                .expect("authored backing definition");
            assert_eq!(plan.source(), Some(&UnitLoanTarget::Temporary(owner.0)));
            let drops = owned
                .drops()
                .iter()
                .filter(|fact| matches!(fact.target(), UnitDropTarget::Temporary(_)))
                .collect::<Vec<_>>();
            assert_eq!(drops.len(), if index == "0" { 1 } else { 2 });
            for fact in &drops {
                assert_eq!(fact.target(), UnitDropTarget::Temporary(owner.0));
                assert_eq!(fact.value_origin(), owner.1);
            }
            assert_eq!(
                drops
                    .iter()
                    .filter(|fact| fact.point()
                        == UnitDropPoint::LoopExit(plan.descriptor().statement()))
                    .count(),
                1
            );
            if index != "0" {
                let explicit = drops
                    .iter()
                    .find_map(|fact| match fact.point() {
                        UnitDropPoint::ControlTransfer(id) => Some(id),
                        _ => None,
                    })
                    .expect("the source return cleanup");
                assert_eq!(explicit.source_unit(), unit);
                assert_eq!(
                    sources.slice(
                        parsed
                            .ast()
                            .expressions()
                            .get(explicit.expression())
                            .unwrap()
                            .span()
                    ),
                    Ok("return")
                );
            }
            assert!(owned.validate().is_ok());
        }
    }
}

#[test]
fn multi_index_named_source_blocks_owner_move_and_keeps_it_alive() {
    loan_units(
        "fun consume(own xs: List<List<List<Int>>>) {}\nfun run(own xs: List<List<List<Int>>>) { for (_ in xs[0][0]) { consume(xs)\nbreak } }",
        |_, owned| {
            assert_eq!(owned.diagnostics().len(), 1, "{:?}", owned.diagnostics());
            assert_eq!(owned.diagnostics()[0].code().to_string(), "L0135");
            assert!(owned.iterations().is_empty());
            assert!(owned.clone().validate().is_err());
        },
    );
}

#[test]
fn multi_index_places_preserve_prefix_aliases_and_named_owner_cleanup() {
    use lang_frontend::ownership_checking::{
        ElementIndexIdentity, UnitDropPoint, UnitDropTarget, UnitLoanTarget,
    };
    // This test needs both actual ownership and its diagnostics to remain on the
    // same Unit; it does not equate an expression identity with a runtime slot.
    let text = "fun run(own xs: List<List<List<Int>>>, i: Int) { for (_ in xs[0]) {}\nfor (_ in xs[0][0]) {}\nfor (_ in xs[0][1]) {}\nfor (_ in xs[i][0]) {} }";
    for rooted in [false, true] {
        let (_, _, owned) =
            unit_ownership_evidence::checked(text, "iteration.ko", rooted, standard_environments());
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        let plans = owned.iterations();
        assert_eq!(plans.len(), 4);
        let places = plans
            .iter()
            .map(|plan| match plan.source() {
                Some(UnitLoanTarget::Place(place)) => place,
                _ => panic!("named source lost its place"),
            })
            .collect::<Vec<_>>();
        assert_eq!(
            places[1].elements(),
            &[
                ElementIndexIdentity::Known(0),
                ElementIndexIdentity::Known(0)
            ]
        );
        assert!(places.iter().all(|place| place.root() == places[0].root()));
        assert_eq!(places[0].elements(), &[ElementIndexIdentity::Known(0)]);
        assert_eq!(
            places[2].elements(),
            &[
                ElementIndexIdentity::Known(0),
                ElementIndexIdentity::Known(1)
            ]
        );
        assert!(matches!(
            places[3].elements(),
            [
                ElementIndexIdentity::Unknown,
                ElementIndexIdentity::Known(0)
            ]
        ));
        let drops = owned
            .drops()
            .iter()
            .filter(|fact| fact.target() == UnitDropTarget::Named(places[0].root()))
            .collect::<Vec<_>>();
        let [drop] = drops.as_slice() else {
            panic!("one final source drop");
        };
        assert_eq!(
            drop.point(),
            UnitDropPoint::LoopExit(plans[3].descriptor().statement())
        );
        assert!(owned.validate().is_ok());
    }
}
