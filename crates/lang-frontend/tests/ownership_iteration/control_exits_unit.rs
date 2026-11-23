//! Original control-exit oracles through both real Unit inputs.
use lang_frontend::{
    name_resolution::{
        SourceUnitId, SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names,
    },
    ownership_checking::{CompilationUnitOwnership, check_compilation_unit_ownership},
    parser::ParsedFile,
    source::SourceMap,
    type_checking::{
        UnitExpressionId, UnitStatementId, check_compilation_unit_types,
        complete_compilation_unit_types, standard_environments,
    },
};

fn with_units(
    text: &str,
    mut check: impl FnMut(&SourceMap, &ParsedFile, SourceUnitId, &CompilationUnitOwnership),
) {
    with_unit_outcomes(text, |sources, parsed, unit, owned| {
        assert!(
            owned.diagnostics().is_empty(),
            "{text}: {:?}",
            owned.diagnostics()
        );
        assert!(owned.clone().validate().is_ok());
        check(sources, parsed, unit, owned);
    });
}

fn with_unit_outcomes(
    text: &str,
    mut check: impl FnMut(&SourceMap, &ParsedFile, SourceUnitId, &CompilationUnitOwnership),
) {
    let mut sources = SourceMap::new();
    let source = sources.add_source("iteration.ko", text).unwrap();
    let parsed =
        super::parser_test_assertions::parse_file_twice(&sources, source, "Unit control exits");
    assert!(
        parsed.diagnostics().is_empty(),
        "{text}: {:?}",
        parsed.diagnostics()
    );
    let (environment, types) = standard_environments();
    for input in [
        SourceUnitInput::memory_document(source, &parsed),
        SourceUnitInput::new("root", "iteration.ko", source, &parsed),
    ] {
        let inputs = [input];
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        assert!(index.diagnostics().is_empty());
        let [indexed] = index.source_units() else {
            panic!("one source")
        };
        assert_eq!(indexed.source_id(), source);
        let unit = indexed.id();
        let names =
            resolve_compilation_unit_names(&sources, &inputs, &index, &environment).unwrap();
        assert!(
            names.diagnostics().is_empty(),
            "{text}: {:?}",
            names.diagnostics()
        );
        let names = names.validate().unwrap();
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
        assert!(
            typed.diagnostics().is_empty(),
            "{text}: {:?}",
            typed.diagnostics()
        );
        let complete =
            complete_compilation_unit_types(&sources, &inputs, &names, &types, &typed).unwrap();
        assert!(complete.is_same_analysis(&typed));
        let typed = typed.validate().unwrap();
        let owned =
            check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed).unwrap();
        assert!(
            owned.deferred().is_empty(),
            "{text}: {:?}",
            owned.deferred()
        );
        assert!(owned.is_compatible_with(&typed));
        assert_eq!(
            owned,
            check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed).unwrap()
        );
        check(&sources, &parsed, unit, &owned);
    }
}

#[test]
fn temporary_sources_follow_control_transfer_boundaries() {
    use lang_frontend::ownership_checking::{
        UnitDropPoint as DropPoint, UnitDropTarget as DropTarget,
    };
    use lang_frontend::parser::{Expression, Statement};
    for (jump, releases) in [("break", true), ("continue", false), ("return", true)] {
        with_units(
            &format!("fun run() {{ for (_ in listOf(1)) {{ {jump} }} }}"),
            |_sources, parsed, unit, owned| {
                assert!(
                    owned.drops().iter().all(|fact| !matches!(
                        fact.target(),
                        lang_frontend::ownership_checking::UnitDropTarget::Named(_)
                    )),
                    "this migrated source has no named-owner identity obligation"
                );
                assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
                let source = parsed
                    .ast()
                    .statements()
                    .iter()
                    .find_map(|(_, node)| {
                        if let Statement::For { source, .. } = node.payload() {
                            Some(*source)
                        } else {
                            None
                        }
                    })
                    .unwrap();
                let transfer = parsed
                    .ast()
                    .expressions()
                    .iter()
                    .find_map(|(id, node)| {
                        matches!(
                            node.payload(),
                            Expression::Break { .. }
                                | Expression::Continue { .. }
                                | Expression::Return { .. }
                        )
                        .then_some(id)
                    })
                    .unwrap();
                assert_eq!(
                    owned
                        .drops()
                        .iter()
                        .filter(|fact| {
                            fact.target()
                                == DropTarget::Temporary(UnitExpressionId::new(unit, source))
                                && fact.point()
                                    == DropPoint::ControlTransfer(UnitExpressionId::new(
                                        unit, transfer,
                                    ))
                        })
                        .count(),
                    usize::from(releases),
                    "{jump}"
                );
            },
        );
    }
}

#[test]
fn nested_jumps_release_only_the_sources_they_leave() {
    use lang_frontend::ownership_checking::{
        UnitDropPoint as DropPoint, UnitDropTarget as DropTarget,
    };
    use lang_frontend::parser::Expression;
    for (jump, expected) in [
        ("break", vec!["listOf(2)"]),
        ("continue", vec![]),
        ("return", vec!["listOf(2)", "listOf(1)"]),
    ] {
        with_units(
            &format!(
                "fun run() {{ for (_ in listOf(1)) {{ for (_ in listOf(2)) {{ {jump} }} }} }}"
            ),
            |sources, parsed, unit, owned| {
                assert!(
                    owned.drops().iter().all(|fact| !matches!(
                        fact.target(),
                        lang_frontend::ownership_checking::UnitDropTarget::Named(_)
                    )),
                    "this migrated source has no named-owner identity obligation"
                );
                assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
                let transfer = parsed
                    .ast()
                    .expressions()
                    .iter()
                    .find_map(|(id, node)| {
                        matches!(
                            node.payload(),
                            Expression::Break { .. }
                                | Expression::Continue { .. }
                                | Expression::Return { .. }
                        )
                        .then_some(id)
                    })
                    .unwrap();
                let actual = owned
                    .drops()
                    .iter()
                    .filter_map(|fact| {
                        if fact.point()
                            == DropPoint::ControlTransfer(UnitExpressionId::new(unit, transfer))
                            && let DropTarget::Temporary(source) = fact.target()
                        {
                            assert_eq!(source.source_unit(), unit);
                            Some(
                                sources
                                    .slice(
                                        parsed
                                            .ast()
                                            .expressions()
                                            .get(source.expression())
                                            .unwrap()
                                            .span(),
                                    )
                                    .unwrap(),
                            )
                        } else {
                            None
                        }
                    })
                    .collect::<Vec<_>>();
                assert_eq!(actual, expected, "{jump}");
            },
        );
    }
}

#[test]
fn inner_while_break_keeps_the_outer_temporary_source() {
    use lang_frontend::ownership_checking::UnitDropPoint as DropPoint;
    use lang_frontend::parser::Expression;
    with_units(
        "fun run(flag: Boolean) { for (_ in listOf(1)) { while (flag) { break } } }",
        |_sources, parsed, unit, owned| {
            assert!(
                owned.drops().iter().all(|fact| !matches!(
                    fact.target(),
                    lang_frontend::ownership_checking::UnitDropTarget::Named(_)
                )),
                "this migrated source has no named-owner identity obligation"
            );
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            let jump = parsed
                .ast()
                .expressions()
                .iter()
                .find_map(|(id, node)| {
                    matches!(node.payload(), Expression::Break { .. }).then_some(id)
                })
                .unwrap();
            assert!(!owned.drops().iter().any(|fact| fact.point()
                == DropPoint::ControlTransfer(UnitExpressionId::new(unit, jump))));
        },
    );
}

#[test]
fn iteration_plans_publish_ordered_and_distinct_exit_paths() {
    use lang_frontend::ownership_checking::{
        UnitIterationCleanupAction as Action, UnitIterationExitKind as IterationExitKind,
        UnitLoanTarget as LoanTarget,
    };
    with_units(
        "fun run(flag: Boolean) { for (n in listOf(1)) { if (flag) { continue } else { break } } }",
        |_sources, _parsed, _unit, owned| {
            assert!(
                owned.drops().iter().all(|fact| !matches!(
                    fact.target(),
                    lang_frontend::ownership_checking::UnitDropTarget::Named(_)
                )),
                "this migrated source has no named-owner identity obligation"
            );
            let plan = &owned.iterations()[0];
            assert!(matches!(plan.source(), Some(LoanTarget::Temporary(_))));
            assert_eq!(plan.bindings().len(), 1);
            assert_eq!(owned.iteration(plan.descriptor().statement()), Some(plan));
            for exit in plan.exits() {
                let actions = exit.actions();
                match exit.kind() {
                    IterationExitKind::Continue(_) => assert!(matches!(
                        actions,
                        [Action::EndBinding { .. }, Action::EndElement(_)]
                    )),
                    IterationExitKind::Break(_) => assert!(matches!(
                        actions,
                        [
                            Action::EndBinding { .. },
                            Action::EndElement(_),
                            Action::FinishProvider(_),
                            Action::EndSource(_),
                            Action::Drop(_)
                        ]
                    )),
                    IterationExitKind::Exhaustion => assert!(matches!(
                        actions,
                        [
                            Action::FinishProvider(_),
                            Action::EndSource(_),
                            Action::Drop(_)
                        ]
                    )),
                    kind => panic!("unexpected exit {kind:?}"),
                }
            }
            assert_eq!(plan.exits().len(), 3);
        },
    );
}

#[test]
fn nested_return_plan_orders_each_scope_before_its_provider() {
    use lang_frontend::ownership_checking::{
        UnitIterationCleanupAction as Action, UnitIterationExitKind as IterationExitKind,
    };
    with_units(
        "class Node {}\nfun touch(n: Node) {}\nfun run(own outer: Node, flag: Boolean) { for (_ in listOf(1)) { val local = Node()\nfor (_ in listOf(2)) { if (flag) { return }\ntouch(local) } }; touch(outer) }",
        |sources, parsed, unit, owned| {
            let transfer = parsed
                .ast()
                .expressions()
                .iter()
                .find_map(|(id, node)| {
                    matches!(
                        node.payload(),
                        lang_frontend::parser::Expression::Return { .. }
                    )
                    .then_some(id)
                })
                .unwrap();
            let transfer = UnitExpressionId::new(unit, transfer);
            assert_eq!(owned.iterations().len(), 2);
            let returns = owned
                .iterations()
                .iter()
                .map(|plan| {
                    plan.exits()
                        .iter()
                        .find(|exit| matches!(exit.kind(), IterationExitKind::Return(_)))
                        .unwrap()
                })
                .collect::<Vec<_>>();
            assert_eq!(returns[0].actions(), returns[1].actions());
            for exit in &returns {
                assert_eq!(exit.kind(), IterationExitKind::Return(transfer));
                assert_eq!(
                    exit.point(),
                    lang_frontend::ownership_checking::UnitDropPoint::ControlTransfer(transfer)
                );
            }
            assert_eq!(
                owned.iteration_cleanup_at(returns[0].point()),
                Some(returns[0].actions())
            );
            let drops = returns[0]
                .actions()
                .iter()
                .filter_map(|action| match action {
                    Action::Drop(fact) => Some(sources.slice(fact.value_origin()).unwrap()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(drops, ["listOf(2)", "local", "listOf(1)", "outer"]);
        },
    );
}

#[test]
fn named_source_break_has_its_own_dead_owner_cleanup() {
    use lang_frontend::ownership_checking::{
        UnitDropTarget as DropTarget, UnitIterationCleanupAction as Action,
        UnitIterationExitKind as IterationExitKind,
    };
    with_units(
        "fun run(own xs: List<Int>) { for (_ in xs) { break } }",
        |_sources, _parsed, _unit, owned| {
            let exit = owned.iterations()[0]
                .exits()
                .iter()
                .find(|exit| matches!(exit.kind(), IterationExitKind::Break(_)))
                .unwrap();
            assert!(
                matches!(exit.actions().last(), Some(Action::Drop(fact)) if matches!(fact.target(), DropTarget::Named(_)))
            );
        },
    );
}

#[test]
fn conditional_temporary_source_survives_until_each_provider_exit() {
    use lang_frontend::ownership_checking::{
        UnitDropPoint as DropPoint, UnitDropTarget as DropTarget, UnitLoanTarget as LoanTarget,
    };
    use lang_frontend::parser::{Expression, Statement};
    for text in [
        "fun run(flag: Boolean) { for (_ in if (flag) listOf(1) else listOf(2)) { break } }",
        "fun run(flag: Boolean) { for (_ in when (flag) { true -> listOf(1)\nelse -> listOf(2) }) { break } }",
    ] {
        with_units(text, |sources, parsed, unit, owned| {
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            let (statement, source) = parsed
                .ast()
                .statements()
                .iter()
                .find_map(|(id, node)| match node.payload() {
                    Statement::For { source, .. } => Some((id, *source)),
                    _ => None,
                })
                .unwrap();
            let statement = UnitStatementId::new(unit, statement);
            let source = UnitExpressionId::new(unit, source);
            assert_eq!(
                owned.iteration(statement).unwrap().source(),
                Some(&LoanTarget::Temporary(source))
            );
            let transfer = parsed
                .ast()
                .expressions()
                .iter()
                .find_map(|(id, node)| {
                    matches!(node.payload(), Expression::Break { .. }).then_some(id)
                })
                .unwrap();
            let transfer = UnitExpressionId::new(unit, transfer);
            let drops = owned
                .drops()
                .iter()
                .filter(|fact| fact.target() == DropTarget::Temporary(source))
                .collect::<Vec<_>>();
            assert_eq!(
                drops.len(),
                2,
                "zero-round exhaustion and break each release the source"
            );
            let source_span = parsed
                .ast()
                .expressions()
                .get(source.expression())
                .unwrap()
                .span();
            assert!(drops.iter().all(|fact| {
                fact.value_origin() == source_span && !fact.is_conditional_temporary()
            }));
            assert!(
                drops
                    .iter()
                    .any(|fact| fact.point() == DropPoint::LoopExit(statement))
            );
            assert!(
                drops
                    .iter()
                    .any(|fact| fact.point() == DropPoint::ControlTransfer(transfer))
            );
            assert!(
                owned.drops().iter().all(|fact| match fact.target() {
                    DropTarget::Temporary(value) => {
                        assert_eq!(value.source_unit(), unit);
                        let text = sources
                            .slice(
                                parsed
                                    .ast()
                                    .expressions()
                                    .get(value.expression())
                                    .unwrap()
                                    .span(),
                            )
                            .unwrap();
                        !matches!(text, "listOf(1)" | "listOf(2)")
                    }
                    _ => true,
                }),
                "selected branch temporary transfers into the provider source"
            );
        });
    }
}

#[test]
fn conditional_temporary_source_replays_each_executed_exit_once() {
    use lang_frontend::ownership_checking::{
        UnitDropTarget as DropTarget, UnitIterationCleanupAction as Action,
        UnitIterationExitKind as IterationExitKind, UnitIterationExitPlan as IterationExitPlan,
        UnitLoanTarget as LoanTarget,
    };
    use lang_frontend::parser::Statement;

    fn replay(
        exit: &IterationExitPlan,
        source: UnitExpressionId,
        element_live: &mut bool,
        provider_live: &mut bool,
        source_loan_live: &mut bool,
        source_owned: &mut bool,
        drops: &mut usize,
    ) {
        for action in exit.actions() {
            match action {
                Action::EndElement(_) => {
                    assert!(*element_live, "element ends only after NextPlace");
                    *element_live = false;
                }
                Action::FinishProvider(_) => {
                    assert!(!*element_live && *provider_live);
                    *provider_live = false;
                }
                Action::EndSource(_) => {
                    assert!(!*provider_live && *source_loan_live);
                    *source_loan_live = false;
                }
                Action::Drop(fact) if fact.target() == DropTarget::Temporary(source) => {
                    assert!(!*source_loan_live && *source_owned);
                    assert!(!fact.is_conditional_temporary());
                    *source_owned = false;
                    *drops += 1;
                }
                _ => {}
            }
        }
    }

    for source_text in [
        "if (flag) listOf<Int>() else listOf(1, 2)",
        "when (flag) { true -> listOf<Int>()\nelse -> listOf(1, 2) }",
    ] {
        for (body, rounds, end) in [
            ("", 0, "exhaustion"),
            ("", 2, "exhaustion"),
            ("continue", 2, "exhaustion"),
            ("break", 1, "break"),
            ("return", 1, "return"),
        ] {
            with_units(
                &format!("fun run(flag: Boolean) {{ for (_ in {source_text}) {{ {body} }} }}"),
                |_, parsed, unit, owned| {
                    assert!(
                        owned.diagnostics().is_empty(),
                        "{source_text}, {body}: {:?}",
                        owned.diagnostics()
                    );
                    let (statement, source) = parsed
                        .ast()
                        .statements()
                        .iter()
                        .find_map(|(id, node)| match node.payload() {
                            Statement::For { source, .. } => Some((id, *source)),
                            _ => None,
                        })
                        .unwrap();
                    let statement = UnitStatementId::new(unit, statement);
                    let source = UnitExpressionId::new(unit, source);
                    let plan = owned.iteration(statement).unwrap();
                    assert_eq!(plan.source(), Some(&LoanTarget::Temporary(source)));
                    let mut element_live = false;
                    let mut provider_live = true;
                    let mut source_loan_live = true;
                    let mut source_owned = true;
                    let mut drops = 0;
                    for _ in 0..rounds {
                        element_live = true;
                        let kind = match body {
                            "continue" => "continue",
                            "break" => "break",
                            "return" => "return",
                            _ => "fallthrough",
                        };
                        let exit = plan
                            .exits()
                            .iter()
                            .find(|exit| {
                                matches!(
                                    (kind, exit.kind()),
                                    ("fallthrough", IterationExitKind::Fallthrough)
                                        | ("continue", IterationExitKind::Continue(_))
                                        | ("break", IterationExitKind::Break(_))
                                        | ("return", IterationExitKind::Return(_))
                                )
                            })
                            .unwrap();
                        replay(
                            exit,
                            source,
                            &mut element_live,
                            &mut provider_live,
                            &mut source_loan_live,
                            &mut source_owned,
                            &mut drops,
                        );
                        if matches!(
                            exit.kind(),
                            IterationExitKind::Fallthrough | IterationExitKind::Continue(_)
                        ) {
                            assert!(provider_live && source_loan_live && source_owned);
                            assert_eq!(drops, 0);
                        } else {
                            break;
                        }
                    }
                    if end == "exhaustion" {
                        let exit = plan
                            .exits()
                            .iter()
                            .find(|exit| exit.kind() == IterationExitKind::Exhaustion)
                            .unwrap();
                        replay(
                            exit,
                            source,
                            &mut element_live,
                            &mut provider_live,
                            &mut source_loan_live,
                            &mut source_owned,
                            &mut drops,
                        );
                    }
                    assert!(!element_live && !provider_live && !source_loan_live && !source_owned);
                    assert_eq!(drops, 1, "{source_text}, {body}, {end}");
                },
            );
        }
    }
}

#[test]
fn source_evaluation_exit_never_creates_a_provider_owner() {
    for condition in ["return", "error(\"stop\")"] {
        with_units(
            &format!("fun run() {{ for (_ in if ({condition}) listOf(1) else listOf(2)) {{}} }}"),
            |_, _, _, owned| {
                assert!(owned.iterations().is_empty());
                assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
                assert!(owned.drops().is_empty(), "{condition}: {:?}", owned.drops());
            },
        );
    }
}

#[test]
fn when_source_return_does_not_clean_up_an_uncreated_provider() {
    use lang_frontend::ownership_checking::{
        UnitDropPoint as DropPoint, UnitDropTarget as DropTarget,
    };
    use lang_frontend::parser::{Expression, Statement};
    with_units(
        "fun run(flag: Boolean) { for (_ in when (flag) { true -> return\nelse -> listOf(2) }) {} }",
        |_, parsed, unit, owned| {
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            let (statement, source) = parsed
                .ast()
                .statements()
                .iter()
                .find_map(|(id, node)| match node.payload() {
                    Statement::For { source, .. } => Some((id, *source)),
                    _ => None,
                })
                .unwrap();
            let statement = UnitStatementId::new(unit, statement);
            let source = UnitExpressionId::new(unit, source);
            let transfer = parsed
                .ast()
                .expressions()
                .iter()
                .find_map(|(id, node)| {
                    matches!(node.payload(), Expression::Return { .. }).then_some(id)
                })
                .unwrap();
            let transfer = UnitExpressionId::new(unit, transfer);
            assert!(
                owned.iteration(statement).is_some(),
                "else builds a provider"
            );
            assert!(owned.drops().iter().any(|fact| {
                fact.target() == DropTarget::Temporary(source)
                    && fact.point() == DropPoint::LoopExit(statement)
            }));
            assert!(
                owned
                    .drops()
                    .iter()
                    .all(|fact| fact.point() != DropPoint::ControlTransfer(transfer)),
                "the return edge owns neither the provider nor its selected source"
            );
        },
    );
}

#[test]
fn closure_derived_loan_ends_before_iteration_binding() {
    use lang_frontend::ownership_checking::{
        UnitIterationCleanupAction as Action, UnitIterationExitKind as IterationExitKind,
    };
    with_units(
        "class Node {}\nfun touch(n: Node) {}\nfun run(xs: List<Node>, flag: Boolean) { for (n in xs) { val f = { touch(n) }\nif (flag) { return }\nf() } }",
        |_, _, _, owned| {
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            let plan = &owned.iterations()[0];
            let actions = plan
                .exits()
                .iter()
                .find(|exit| matches!(exit.kind(), IterationExitKind::Return(_)))
                .unwrap()
                .actions();
            let capture = actions
                .iter()
                .position(|action| matches!(action, Action::EndCaptureLoan { .. }))
                .unwrap();
            let binding = actions
                .iter()
                .position(|action| matches!(action, Action::EndBinding { .. }))
                .unwrap();
            assert!(capture < binding);
        },
    );
}

#[test]
fn aborting_while_condition_has_no_iteration_backedge_cleanup() {
    use lang_frontend::ownership_checking::UnitIterationExitKind as IterationExitKind;
    with_units(
        "fun run() { for (_ in listOf(1)) { while (error(\"stop\")) {} } }",
        |_, _, _, owned| {
            let exits = owned.iterations()[0].exits();
            assert_eq!(exits.len(), 1, "{exits:?}");
            assert_eq!(exits[0].kind(), IterationExitKind::Exhaustion);
        },
    );
}

#[test]
fn lambda_iteration_plans_use_their_own_callable_boundary() {
    use lang_frontend::ownership_checking::{
        UnitIterationCleanupAction as Action, UnitIterationExitKind as IterationExitKind,
    };
    with_units(
        "fun run() { for (_ in listOf(1)) { val f = { for (_ in listOf(2)) { return } }\nf() } }",
        |_, _, _, owned| {
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            assert_eq!(owned.iterations().len(), 2);
            let returning = owned
                .iterations()
                .iter()
                .find(|plan| {
                    plan.exits()
                        .iter()
                        .any(|exit| matches!(exit.kind(), IterationExitKind::Return(_)))
                })
                .unwrap();
            let exit = returning
                .exits()
                .iter()
                .find(|exit| matches!(exit.kind(), IterationExitKind::Return(_)))
                .unwrap();
            assert_eq!(
                exit.actions()
                    .iter()
                    .filter(|action| matches!(action, Action::FinishProvider(_)))
                    .count(),
                1
            );
            let other = owned
                .iterations()
                .iter()
                .find(|plan| plan.descriptor().statement() != returning.descriptor().statement())
                .unwrap();
            assert!(
                other
                    .exits()
                    .iter()
                    .all(|exit| !matches!(exit.kind(), IterationExitKind::Return(_)))
            );
        },
    );
}

#[test]
fn lambda_owned_source_survives_provider_and_returned_owner_is_not_dropped() {
    use lang_frontend::ownership_checking::{
        UnitDropTarget as DropTarget, UnitIterationCleanupAction as Action,
        UnitIterationExitKind as IterationExitKind,
    };
    with_units(
        "fun run() { val f: (own List<Int>) -> List<Int> = { xs -> for (_ in xs) {}\nxs } }",
        |_, _, _, owned| {
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            assert_eq!(owned.iterations().len(), 1);
            let plan = &owned.iterations()[0];
            let exit = plan
                .exits()
                .iter()
                .find(|exit| exit.kind() == IterationExitKind::Exhaustion)
                .unwrap();
            assert!(!exit.actions().iter().any(|action| matches!(action, Action::Drop(fact) if matches!(fact.target(), DropTarget::Named(_)))));
        },
    );
}

#[test]
fn iteration_plan_publication_is_atomic_on_ownership_error() {
    with_unit_outcomes(
        "fun consume(own xs: List<Int>) {}\nfun run(own xs: List<Int>) { for (_ in listOf(1)) {}; for (_ in xs) { consume(xs)\nbreak } }",
        |sources, _, _, owned| {
            let [diagnostic] = owned.diagnostics() else {
                panic!(
                    "expected exactly one ownership diagnostic: {:?}",
                    owned.diagnostics()
                )
            };
            assert_eq!(sources.slice(diagnostic.primary_span()), Ok("xs"));
            assert!(owned.clone().validate().is_err());
            assert!(owned.iterations().is_empty());
            assert!(owned.drops().is_empty());
        },
    );
}

#[test]
fn iteration_local_shared_captures_cannot_escape_through_break_or_continue() {
    let text = "fun read(xs: List<Int>) {}\nfun run(flags: List<Boolean>, gate: Boolean) {
        var f: () -> Unit = {}
        for (_ in flags) {
            val xs = listOf(1)
            if (gate) {
                f = ({ read(xs) })
                continue
            }
            f = ({ read(xs) })
            break
        }
        val used = f()
    }";
    // Both assignments formerly produced a Single phi despite borrowing a dying local.
    // Check the two distinct capture uses and their common declaration in source order.
    with_unit_outcomes(text, |sources, _, _, owned| {
        use lang_frontend::diagnostic::DiagnosticDetail;
        let sites = text
            .match_indices("read(xs)")
            .map(|(start, _)| start + "read(".len());
        assert_eq!(owned.diagnostics().len(), 2);
        for (diagnostic, start) in owned.diagnostics().iter().zip(sites) {
            assert_eq!(diagnostic.code().to_string(), "L0135");
            let span = diagnostic.primary_span();
            assert_eq!(span.start() as usize, start);
            assert_eq!(sources.slice(span), Ok("xs"));
            let [DiagnosticDetail::Label(label)] = diagnostic.details() else {
                panic!(
                    "expected only the declaration label: {:?}",
                    diagnostic.details()
                )
            };
            assert_eq!(
                label.span().start() as usize,
                text.find("val xs").unwrap() + "val ".len()
            );
            assert_eq!(sources.slice(label.span()), Ok("xs"));
        }
        assert!(owned.clone().validate().is_err());
        assert!(owned.iterations().is_empty());
        assert!(owned.drops().is_empty());
        assert!(owned.captures().is_empty());
        assert!(owned.loans().is_empty());
    });
}

#[test]
fn distinct_live_capture_identities_end_on_their_own_loop_edges() {
    use lang_frontend::ownership_checking::{
        UnitIterationCleanupAction as Action, UnitIterationExitKind as ExitKind,
    };
    with_units(
        "class Node {}\nfun touch(n: Node) {}\nfun run(xs: List<Node>, gate: Boolean, jump: Boolean) { for (n in xs) { if (gate) { val f = { touch(n) }\nif (jump) { continue }\nf() } else { val g = { touch(n) }\nif (jump) { break }\ng() } } }",
        |sources, _, unit, owned| {
            let [plan] = owned.iterations() else {
                panic!("one provider")
            };
            let [first, second] = owned.captures() else {
                panic!("two formed captures")
            };
            assert_ne!(first.lambda(), second.lambda());
            assert_eq!(first.source(), second.source());
            for capture in [first, second] {
                assert_eq!(capture.lambda().source_unit(), unit);
                assert_eq!(sources.slice(capture.reference_span()), Ok("n"));
            }
            for (edge, capture) in [("continue", first), ("break", second)] {
                let exit = plan
                    .exits()
                    .iter()
                    .find(|exit| {
                        matches!(
                            (edge, exit.kind()),
                            ("continue", ExitKind::Continue(_)) | ("break", ExitKind::Break(_))
                        )
                    })
                    .unwrap();
                let actions = exit.actions();
                let witness = actions
                    .iter()
                    .enumerate()
                    .filter_map(|(index, action)| match action {
                        Action::EndCaptureLoan { closure, source } => {
                            Some((index, *closure, *source))
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                let [(capture_end, lambda, source)] = witness.as_slice() else {
                    panic!("exactly one executed capture ends on {edge}: {actions:?}")
                };
                assert_eq!((*lambda, *source), (capture.lambda(), capture.source()));
                let binding_end = actions
                    .iter()
                    .position(|action| matches!(action, Action::EndBinding { .. }))
                    .unwrap();
                assert!(*capture_end < binding_end);
            }
        },
    );
}
