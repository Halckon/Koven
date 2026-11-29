//! Literal Array mixed jumps and Unit returns close exact bindings and owners.

#[test]
fn literal_integer_array_mixed_jumps_publish_exact_cleanup_on_refine() {
    use crate::ssa::{
        refine::observe_routing,
        unit_lower::lower_scalar_unit_with_entry,
        unit_lower_test_support::{analyze, declaration, parsed},
        verify::verify_program,
    };
    use lang_frontend::{
        name_resolution::SourceUnitInput,
        ownership_checking::{
            UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
            UnitIterationExitKind as Exit, UnitIterationSourceAccess, UnitLoanTarget,
        },
        parser::{Expression, Statement},
        source::SourceMap,
        type_checking::{
            IterationProvider, SequentialContainerKind, UnitExpressionId,
            UnitSequentialIterationBinding, UnitStatementId, standard_environments,
        },
    };

    // Exact mixed-exit control from the adjacent single-Continue test.
    let text = r#"package p
fun f(): Unit {
    for (item in arrayOf(1, 2)) {
        if (item == 1) { continue }
        if (item == 2) { break }
    }
}
fun main(): Unit { f() }"#;
    let mut sources = SourceMap::new();
    let (source, file) = parsed(&mut sources, "p/main.ko", text);
    let inputs = [SourceUnitInput::new("root", "p/main.ko", source, &file)];
    let (environment, types) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &environment, &types);
    let ast = file.ast();
    let [source_unit] = names.names().index().source_units() else {
        panic!("one actual source unit");
    };
    assert_eq!(source_unit.source_id(), source);
    let source_unit = source_unit.id();
    let mut loops = ast
        .statements()
        .iter()
        .filter_map(|(id, node)| match node.payload() {
            Statement::For { body, .. } => Some((id, *body)),
            _ => None,
        });
    let (statement, body) = loops.next().expect("one actual for statement");
    assert!(loops.next().is_none());
    let loop_id = UnitStatementId::new(source_unit, statement);
    let body_end = UnitDropPoint::AfterStatement(UnitStatementId::new(source_unit, body));
    let [plan] = owned.ownership().iterations() else {
        panic!("one actual complete iteration plan");
    };
    let descriptor = plan.descriptor();
    assert_eq!(
        descriptor.provider(),
        IterationProvider::Sequential(SequentialContainerKind::Array)
    );
    let provider = descriptor.source();
    assert_eq!(provider.source_unit(), source_unit);
    assert_eq!(
        sources.slice(ast.expressions().get(provider.expression()).unwrap().span()),
        Ok("arrayOf(1, 2)")
    );
    assert_eq!(plan.source_access(), UnitIterationSourceAccess::Temporary);
    assert_eq!(plan.source(), Some(&UnitLoanTarget::Temporary(provider)));
    let UnitSequentialIterationBinding::Name(binding) = descriptor.binding() else {
        panic!("exact element binding");
    };
    assert_eq!(binding.source_unit(), source_unit);

    let mut seen = [false; 4];
    for exit in plan.exits() {
        let (row, actions, closes_provider) = match exit.kind() {
            Exit::Fallthrough => {
                assert_eq!(exit.point(), body_end);
                (
                    0,
                    enter_element_end(exit.actions(), loop_id, *binding),
                    false,
                )
            }
            Exit::Exhaustion => {
                assert_eq!(exit.point(), UnitDropPoint::LoopExit(loop_id));
                (1, exit.actions(), true)
            }
            Exit::Break(jump) | Exit::Continue(jump) => {
                let breaking = matches!(exit.kind(), Exit::Break(_));
                let label = if breaking { "break" } else { "continue" };
                let actual: Vec<_> = ast
                    .expressions()
                    .iter()
                    .filter_map(|(id, node)| {
                        (sources.slice(node.span()) == Ok(label)
                            && matches!(
                                (breaking, node.payload()),
                                (true, Expression::Break { .. })
                                    | (false, Expression::Continue { .. })
                            ))
                        .then_some(UnitExpressionId::new(source_unit, id))
                    })
                    .collect();
                assert_eq!(actual, [jump], "actual qualified {label} identity");
                assert_eq!(exit.point(), UnitDropPoint::ControlTransfer(jump));
                (
                    if breaking { 2 } else { 3 },
                    enter_element_end(exit.actions(), loop_id, *binding),
                    breaking,
                )
            }
            extra => panic!("unexpected exit receipt: {extra:?}"),
        };
        assert!(
            !std::mem::replace(&mut seen[row], true),
            "duplicate receipt: {:?}",
            exit.kind()
        );
        if closes_provider {
            let [
                Action::FinishProvider(finished),
                Action::EndSource(ended),
                Action::Drop(drop),
            ] = actions
            else {
                panic!("ordered provider/source/drop receipt: {actions:?}");
            };
            assert_eq!((*finished, *ended), (loop_id, loop_id));
            assert_eq!(drop.point(), exit.point());
            assert_eq!(drop.target(), UnitDropTarget::Temporary(provider));
            assert!(!drop.is_conditional_temporary());
        } else {
            assert!(
                actions.is_empty(),
                "no provider closure on an element-only exit: {actions:?}"
            );
        }
    }
    assert_eq!(seen, [true; 4], "each real exit needs one complete receipt");

    let (lowered, routed) = observe_routing(|| {
        lower_scalar_unit_with_entry(
            &sources,
            &inputs,
            &names,
            &types,
            &typed,
            &owned,
            declaration(&names, "p", "f"),
        )
    });
    assert!(
        routed.iter().any(|name| name.starts_with("koven.p.f.d")),
        "the verified mixed control must route through Refine: {routed:?}"
    );
    let (program, entry) = lowered.expect("ordinary Refine mixed literal Array body");
    verify_program(&program).unwrap();
    crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();

    #[cfg(target_os = "macos")]
    {
        // Include a reachable post-jump item and one normal fallthrough.
        // The second run keeps both syntax edges but bypasses Break at runtime.
        for (values, expected) in [
            ("1, 2, 3, 4", b"second\ndone\n".as_slice()),
            ("1, 2, 4", b"second\nother\ndone\n".as_slice()),
        ] {
            let source = format!(
                "fun f(): Unit {{ for (item in arrayOf({values})) {{\nif (item == 1) {{ continue }}\nif (item == 3) {{ break }}\nif (item == 2) {{ println(\"second\") }} else {{ println(\"other\") }}\n}} }}\nfun main(): Unit {{ f(); println(\"done\") }}"
            );
            let (result, refined) = super::route(&source);
            assert!(refined, "native control stays on ordinary Refine: {values}");
            verify_program(&result.expect("native control lowers")).unwrap();
            let output = crate::native_tests::emit_link_and_run(
                "literal-int-array-mixed-jumps.ko",
                &source,
                "main",
            );
            crate::native_tests::boxed_enum_tests::assert_success(&output, expected);
        }
    }
}

pub(super) fn enter_element_end(
    actions: &[lang_frontend::ownership_checking::UnitIterationCleanupAction],
    loop_id: lang_frontend::type_checking::UnitStatementId,
    binding: lang_frontend::name_resolution::UnitSymbolId,
) -> &[lang_frontend::ownership_checking::UnitIterationCleanupAction] {
    use lang_frontend::ownership_checking::UnitIterationCleanupAction as Action;
    let [
        Action::EndBinding { statement, symbol },
        Action::EndElement(provider),
        rest @ ..,
    ] = actions
    else {
        panic!("exact element binding must end before its element: {actions:?}");
    };
    assert_eq!(
        (*statement, *symbol, *provider),
        (loop_id, binding, loop_id)
    );
    rest
}

#[test]
fn literal_integer_array_unit_return_retires_the_actual_provider() {
    const SOURCE: &str = r#"fun f(): Unit {
    for (item in arrayOf(1, 2)) {
        if (item == 1) { return }
        println("item")
    }
}
fun main(): Unit { f(); println("done") }"#;
    assert_literal_integer_array_unit_return(SOURCE, false);

    #[cfg(target_os = "macos")]
    for (code, expected) in [
        (SOURCE.to_string(), b"done\n".as_slice()),
        (
            SOURCE.replace("arrayOf(1, 2)", "arrayOf(2, 3)"),
            b"item\nitem\ndone\n".as_slice(),
        ),
    ] {
        let output =
            crate::native_tests::emit_link_and_run("literal-int-array-return.ko", &code, "main");
        crate::native_tests::boxed_enum_tests::assert_success(&output, expected);
    }
}

#[test]
fn literal_integer_array_continue_and_unit_return_keep_distinct_provider_edges() {
    const SOURCE: &str = r#"fun f(): Unit {
    for (item in arrayOf(1, 2, 3)) {
        if (item == 1) { continue }
        if (item == 3) { return }
        println("item")
    }
}
fun main(): Unit { f(); println("done") }"#;
    assert_literal_integer_array_unit_return(SOURCE, true);
    #[cfg(target_os = "macos")]
    for (text, expected) in [
        (SOURCE.to_owned(), b"item\ndone\n".as_slice()),
        (
            SOURCE.replace("arrayOf(1, 2, 3)", "arrayOf(1, 2, 4)"),
            b"item\nitem\ndone\n".as_slice(),
        ),
    ] {
        assert!(
            super::route(&text).1,
            "native driver must retain ordinary Refine"
        );
        let output = crate::native_tests::emit_link_and_run(
            "literal-int-array-mixed-return.ko",
            &text,
            "main",
        );
        crate::native_tests::boxed_enum_tests::assert_success(&output, expected);
    }
}

fn assert_literal_integer_array_unit_return(source_text: &str, mixed: bool) {
    use super::super::routing::from_same_producer;
    use crate::ssa::{
        borrow_memory_test_support::borrowed_cleanup_carrier::instructions,
        model::{EntityId, LoanKind, Operation, TerminatorKind},
        refine::observe_routing,
        unit_lower::lower_scalar_unit_with_entry,
        unit_lower_test_support::{analyze, declaration, parsed},
        verify::verify_program,
    };
    use lang_frontend::{
        name_resolution::SourceUnitInput,
        ownership_checking::{
            UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
            UnitIterationExitKind as Exit, UnitIterationSourceAccess, UnitLoanTarget,
        },
        parser::Expression,
        source::SourceMap,
        type_checking::{UnitExpressionId, UnitSequentialIterationBinding, standard_environments},
    };

    let mut sources = SourceMap::new();
    let text = format!("package p\n{source_text}");
    let (source, file) = parsed(&mut sources, "p/main.ko", &text);
    let inputs = [SourceUnitInput::new("root", "p/main.ko", source, &file)];
    let (environment, types) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &environment, &types);
    let [plan] = owned.ownership().iterations() else {
        panic!("one actual temporary Array iteration");
    };
    let descriptor = plan.descriptor();
    let loop_id = descriptor.statement();
    let provider = descriptor.source();
    assert_eq!(plan.source_access(), UnitIterationSourceAccess::Temporary);
    assert_eq!(plan.source(), Some(&UnitLoanTarget::Temporary(provider)));
    let UnitSequentialIterationBinding::Name(binding) = descriptor.binding() else {
        panic!("actual scalar element binding");
    };
    let (jump, jump_span) = file
        .ast()
        .expressions()
        .iter()
        .find_map(|(id, node)| {
            matches!(node.payload(), Expression::Return { value: None, .. }).then_some((
                UnitExpressionId::new(provider.source_unit(), id),
                node.span(),
            ))
        })
        .expect("the actual bare return");
    let point = UnitDropPoint::ControlTransfer(jump);
    let [early] = plan
        .exits()
        .iter()
        .filter(|row| row.kind() == Exit::Return(jump))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one exact early return receipt");
    };
    assert_eq!(early.point(), point);
    let [
        Action::FinishProvider(finished),
        Action::EndSource(ended),
        Action::Drop(drop),
    ] = enter_element_end(early.actions(), loop_id, *binding)
    else {
        panic!("ordered early provider retirement");
    };
    assert_eq!((*finished, *ended), (loop_id, loop_id));
    assert_eq!(
        (drop.point(), drop.target()),
        (point, UnitDropTarget::Temporary(provider))
    );
    assert!(!drop.is_conditional_temporary());

    assert_eq!(
        owned.ownership().iteration_cleanup_at(point),
        Some(early.actions())
    );
    let continues: Vec<_> = plan
        .exits()
        .iter()
        .filter_map(|exit| match exit.kind() {
            Exit::Continue(jump) => Some((exit, jump)),
            _ => None,
        })
        .collect();
    assert_eq!(continues.len(), usize::from(mixed));
    let continue_span = continues.first().map(|(exit, jump)| {
        let node = file.ast().expressions().get(jump.expression()).unwrap();
        assert_eq!(jump.source_unit(), provider.source_unit());
        assert!(matches!(node.payload(), Expression::Continue { .. }));
        assert_eq!(exit.point(), UnitDropPoint::ControlTransfer(*jump));
        assert_eq!(
            owned.ownership().iteration_cleanup_at(exit.point()),
            Some(exit.actions())
        );
        assert!(matches!(
            enter_element_end(exit.actions(), loop_id, *binding),
            []
        ));
        node.span()
    });

    let (lowered, routed) = observe_routing(|| {
        lower_scalar_unit_with_entry(
            &sources,
            &inputs,
            &names,
            &types,
            &typed,
            &owned,
            declaration(&names, "p", "f"),
        )
    });
    assert!(
        routed.iter().any(|name| name.starts_with("koven.p.f.d")),
        "{routed:?}"
    );
    let (program, entry) = lowered.expect("ordinary Refine handles the exact Unit return");
    verify_program(&program).unwrap();
    crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let function = program
        .module(entry.module())
        .unwrap()
        .function(entry)
        .unwrap();
    let owner = function
        .instructions
        .iter()
        .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (Operation::ContainerConstruct { .. }, [owner @ EntityId::Value(_)]) => Some(*owner),
            _ => None,
        })
        .expect("real Array temporary");
    let root = function
        .instructions
        .iter()
        .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (Operation::RootPlace { owner: at }, [EntityId::Place(root)])
                if EntityId::Value(*at) == owner =>
            {
                Some(*root)
            }
            _ => None,
        })
        .expect("real provider place");
    let shared_of = |place| {
        function
            .instructions
            .iter()
            .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (
                    Operation::BorrowBegin {
                        place: at,
                        kind: LoanKind::Shared,
                    },
                    [loan @ EntityId::Loan(_)],
                ) if *at == place => Some(*loan),
                _ => None,
            })
            .expect("real enclosing shared loan")
    };
    let source_loan = shared_of(root);
    let element = function
        .instructions
        .iter()
        .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (Operation::ContainerElementPlace { owner, .. }, [EntityId::Place(place)])
                if from_same_producer(function, *owner, source_loan) =>
            {
                Some(*place)
            }
            _ => None,
        })
        .expect("element child of that same provider");
    let element_loan = shared_of(element);
    let early = function
        .blocks
        .iter()
        .find(|block| {
            block.terminator.as_ref().is_some_and(|term| {
                term.origin.span() == jump_span
                    && matches!(&term.kind, TerminatorKind::Return { values } if values.is_empty())
            })
        })
        .expect("actual source return, not a break or exhaustion");
    let sequence = instructions(function, early.id)
        .unwrap()
        .into_iter()
        .filter_map(|i| match i.operation {
            Operation::BorrowEnd { loan }
                if from_same_producer(function, EntityId::Loan(loan), element_loan) =>
            {
                Some("element")
            }
            Operation::BorrowEnd { loan }
                if from_same_producer(function, EntityId::Loan(loan), source_loan) =>
            {
                Some("source")
            }
            Operation::Drop { owner: dropped }
                if from_same_producer(function, EntityId::Value(dropped), owner) =>
            {
                Some("array")
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(sequence, ["element", "source", "array"]);

    if let Some(span) = continue_span {
        let back = function
            .blocks
            .iter()
            .find(|block| {
                block.terminator.as_ref().is_some_and(|term| {
                    term.origin.span() == span && matches!(term.kind, TerminatorKind::Branch(_))
                })
            })
            .expect("actual source continue branches back");
        let TerminatorKind::Branch(edge) = &back.terminator.as_ref().unwrap().kind else {
            unreachable!()
        };
        let header = function.blocks.iter().find(|block| block.terminator.as_ref().is_some_and(
            |term| matches!(&term.kind, TerminatorKind::Conditional { when_true, .. }
                if function.block(when_true.target).is_some_and(|body| {
                    body.instructions.iter().any(|id| {
                        function.instruction(*id).is_some_and(|inst|
                            matches!(inst.results.as_slice(), [EntityId::Place(place)] if *place == element)
                        )
                    })
                }))
        )).expect("same provider header");
        assert_eq!(edge.target, header.id);
        let cleanup = instructions(function, back.id)
            .unwrap()
            .into_iter()
            .filter_map(|inst| match inst.operation {
                Operation::BorrowEnd { loan }
                    if from_same_producer(function, EntityId::Loan(loan), element_loan) =>
                {
                    Some("element")
                }
                Operation::BorrowEnd { loan }
                    if from_same_producer(function, EntityId::Loan(loan), source_loan) =>
                {
                    Some("source")
                }
                Operation::Drop { owner: actual }
                    if from_same_producer(function, EntityId::Value(actual), owner) =>
                {
                    Some("array")
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(cleanup, ["element"]);
        for value in [owner, source_loan] {
            assert!(
                edge.arguments
                    .iter()
                    .any(|&arg| from_same_producer(function, arg, value))
            );
        }
    }
    assert_eq!(function.instructions.iter().filter(|i| matches!(i.operation,
        Operation::Drop { owner: dropped } if from_same_producer(function, EntityId::Value(dropped), owner)
    )).count(), 2, "exactly one drop per early return or exhaustion");
}
