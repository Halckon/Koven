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
    assert_literal_array_unit_return(SOURCE, false, true, None);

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
    assert_literal_array_unit_return(SOURCE, true, true, None);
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

#[test]
fn literal_string_array_bare_return_retires_its_actual_borrowed_element_and_provider() {
    const SOURCE: &str = r#"fun f(own stop: Boolean): Unit {
    for (label in arrayOf("one", "two")) {
        println(label)
        if (stop) { return }
        println("tail")
    }
}
fun main(): Unit { f(true); println("between"); f(false); println("done") }"#;
    for rooted in [false, true] {
        assert_literal_array_unit_return(
            SOURCE,
            false,
            rooted,
            Some(b"one\nbetween\none\ntail\ntwo\ntail\ndone\n"),
        );
    }
}

#[test]
fn literal_string_array_continue_then_bare_return_keep_distinct_provider_custody() {
    const SOURCE: &str = r#"fun f(own skip: Boolean, own stop: Boolean): Unit {
    for (label in arrayOf("one", "two", "three")) {
        println(label)
        if (skip && label == "one") { continue }
        if (stop) { return }
        println("tail")
    }
}
fun main(): Unit {
    f(true, true)
    println("between")
    f(false, false)
    println("done")
}"#;
    for rooted in [false, true] {
        assert_literal_array_unit_return(
            SOURCE,
            true,
            rooted,
            Some(b"one\ntwo\nbetween\none\ntail\ntwo\ntail\nthree\ntail\ndone\n"),
        );
    }
}

#[test]
fn factory_string_array_continue_then_return_uses_the_actual_factory_owner() {
    const SOURCE: &str = r#"fun make(own include: Boolean): Array<String> {
    println("make")
    if (include) { return arrayOf("one".clone(), "two".clone(), "three".clone()) }
    return arrayOf("wrong")
}
fun f(own skip: Boolean, own stop: Boolean): Unit {
    for (label in make(true)) {
        println(label)
        if (skip && label == "one") { continue }
        if (stop) { return }
        println("tail")
    }
}
fun main(): Unit {
    f(true, true)
    println("between")
    f(false, false)
    println("done")
}"#;
    for rooted in [false, true] {
        assert_array_unit_return(
            SOURCE,
            true,
            rooted,
            Some(b"make\none\ntwo\nbetween\nmake\none\ntail\ntwo\ntail\nthree\ntail\ndone\n"),
            true,
        );
    }
    let computed = format!(
        "fun pick(): Boolean = true\n{}",
        SOURCE.replace("make(true)", "make(pick())")
    );
    let (result, refined) = super::route(&computed);
    assert!(
        !refined,
        "the actual computed Value operand has no literal proof"
    );
    let program = result.expect("legal Compatibility control");
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
}

fn assert_literal_array_unit_return(
    source_text: &str,
    mixed: bool,
    rooted: bool,
    stdout: Option<&[u8]>,
) {
    assert_array_unit_return(source_text, mixed, rooted, stdout, false);
}

fn assert_array_unit_return(
    source_text: &str,
    mixed: bool,
    rooted: bool,
    stdout: Option<&[u8]>,
    factory: bool,
) {
    use super::super::routing::from_same_producer;
    use crate::ssa::{
        borrow_memory_test_support::borrowed_cleanup_carrier::instructions,
        model::{EntityId, LoanKind, Operation, ScalarConstant, TerminatorKind},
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
    let inputs = [if rooted {
        SourceUnitInput::new("root", "p/main.ko", source, &file)
    } else {
        SourceUnitInput::memory_document(source, &file)
    }];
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
            declaration(&names, "p", if stdout.is_some() { "main" } else { "f" }),
        )
    });
    assert!(
        routed.iter().any(|name| name.starts_with("koven.p.f.d")),
        "{routed:?}"
    );
    let (program, entry) = lowered.expect("ordinary Refine handles the exact Unit return");
    verify_program(&program).unwrap();
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let function = program
        .module(entry.module())
        .unwrap()
        .functions
        .iter()
        .find(|function| function.name.starts_with("koven.p.f.d"))
        .expect("actual caller f");
    let owner = if factory {
        assert!(
            function
                .instructions
                .iter()
                .all(|inst| !matches!(inst.operation, Operation::ContainerConstruct { .. }))
        );
        let declaration = program
            .module(entry.module())
            .unwrap()
            .functions
            .iter()
            .find(|function| function.name.starts_with("koven.p.make.d"))
            .expect("source-qualified factory declaration");
        let clone_spans = [r#""one".clone()"#, r#""two".clone()"#, r#""three".clone()"#];
        let clones = clone_spans.map(|expected| {
            let [clone] = declaration
                .instructions
                .iter()
                .filter(|inst| {
                    matches!(inst.operation, Operation::StringClone { .. })
                        && sources.slice(inst.origin.span()).ok() == Some(expected)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one physically allocated String per visited source operand");
            };
            let [EntityId::Value(owner)] = clone.results.as_slice() else {
                panic!("owned cloned String");
            };
            *owner
        });
        assert!(
            declaration
                .instructions
                .iter()
                .any(|inst| matches!(&inst.operation,
                    Operation::ContainerConstruct { elements, .. } if elements.as_slice() == clones
                )),
            "the factory's real Array carries all three allocated Strings"
        );
        let [call] = function
            .instructions
            .iter()
            .filter(|inst| matches!(inst.operation, Operation::DirectCall { callee, .. } if callee == declaration.id))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual factory dispatch");
        };
        let node = file.ast().expressions().get(provider.expression()).unwrap();
        assert_eq!(call.origin.span(), node.span());
        let Operation::DirectCall {
            receiver: None,
            arguments,
            ..
        } = &call.operation
        else {
            panic!("direct factory ABI");
        };
        let [argument @ EntityId::Value(_)] = arguments.as_slice() else {
            panic!("one actual Value Boolean argument, no synthetic loan");
        };
        let before = instructions(function, call.block).unwrap();
        let dispatch_at = before.iter().position(|row| row.id == call.id).unwrap();
        assert!(before[..dispatch_at].iter().any(|row| {
            row.results.as_slice() == [*argument]
                && row.operation == Operation::Constant(ScalarConstant::Boolean(true))
        }));
        let [owner @ EntityId::Value(_)] = call.results.as_slice() else {
            panic!("actual owned factory result");
        };
        *owner
    } else {
        function
            .instructions
            .iter()
            .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (Operation::ContainerConstruct { .. }, [owner @ EntityId::Value(_)]) => {
                    Some(*owner)
                }
                _ => None,
            })
            .expect("real Array temporary")
    };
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
    if let Some(expected) = stdout {
        let exhausted = function
            .instructions
            .iter()
            .find(|row| {
                row.block != early.id
                    && matches!(
                        row.operation, Operation::Drop { owner: dropped }
                            if from_same_producer(function, EntityId::Value(dropped), owner)
                    )
            })
            .expect("the original Array's other release is at exhaustion");
        let rows = instructions(function, exhausted.block).unwrap();
        let drop_at = rows.iter().position(|row| row.id == exhausted.id).unwrap();
        assert!(rows[..drop_at].iter().any(|row| matches!(row.operation,
            Operation::BorrowEnd { loan }
                if from_same_producer(function, EntityId::Loan(loan), source_loan))));
        use crate::native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order,
        };
        let order: &[usize] = if factory {
            // Lexical clones precede the container buffer; drop walks them
            // in reverse before releasing that buffer, on each actual exit.
            &[2, 1, 0, 3, 6, 5, 4, 7]
        } else {
            &[0, 1]
        };
        assert_success(&run_counted_allocations_in_order(&llvm, order), expected);
    }
}

#[test]
fn temporary_string_array_terminal_break_keeps_separate_zero_iteration_cleanup() {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
        },
        ssa::{
            model::{EntityId, Operation},
            refine_subset_tests::routing::from_same_producer,
        },
    };
    use lang_frontend::{
        name_resolution::SymbolKind,
        ownership_checking::{
            UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
            UnitIterationExitKind as Exit, UnitLoanTarget,
        },
    };
    let source = r#"fun make(own include: Boolean): Array<String> {
    println("make")
    if (include) { return arrayOf("one".clone(), "two".clone()) }
    return arrayOf<String>()
}
fun f(): Unit {
    for (label in make(true)) { println(label); break }
}
fun empty(): Unit {
    for (label in make(false)) { println(label); break }
}
fun main(): Unit { f(); println("between"); empty(); println("done") }"#;
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("terminal-array-break.ko", source)
        } else {
            UnitSource::analyze("terminal-array-break.ko", source)
        }
        .unwrap();
        assert_eq!(unit.ownership().iterations().len(), 2);
        for plan in unit.ownership().iterations() {
            let descriptor = plan.descriptor();
            let provider = descriptor.statement();
            let source = descriptor.source();
            let lang_frontend::type_checking::UnitSequentialIterationBinding::Name(binding) =
                descriptor.binding()
            else {
                panic!("actual element binding");
            };
            assert_eq!(plan.source(), Some(&UnitLoanTarget::Temporary(source)));
            let mut kind_seen = [false; 2];
            for exit in plan.exits() {
                let point = exit.point();
                let mut actions = exit.actions();
                let at = match exit.kind() {
                    Exit::Break(jump) => {
                        assert_eq!(point, UnitDropPoint::ControlTransfer(jump));
                        assert_eq!(jump.source_unit(), provider.source_unit());
                        let span = unit
                            .parsed()
                            .ast()
                            .expressions()
                            .get(jump.expression())
                            .unwrap()
                            .span();
                        assert_eq!(unit.sources().slice(span).unwrap(), "break");
                        assert_eq!(unit.ownership().iteration_cleanup_at(point), Some(actions));
                        actions = enter_element_end(actions, provider, *binding);
                        0
                    }
                    Exit::Exhaustion => {
                        assert_eq!(point, UnitDropPoint::LoopExit(provider));
                        1
                    }
                    kind => panic!("no Fallthrough from a body ending in a direct Break: {kind:?}"),
                };
                assert!(!std::mem::replace(&mut kind_seen[at], true));
                assert!(
                    matches!(actions, [Action::FinishProvider(close), Action::EndSource(end), Action::Drop(drop)]
                    if *close == provider && *end == provider && drop.point() == point
                        && drop.target() == UnitDropTarget::Temporary(source) && !drop.is_conditional_temporary())
                );
            }
            assert_eq!(kind_seen, [true, true]);
        }

        let main = unit.declaration("main", SymbolKind::Function);
        let (lowered, routes) = crate::ssa::refine::observe_routing(|| unit.lower_entry(main));
        let (program, entry) = lowered.unwrap();
        let module = program.module(entry.module()).unwrap();
        let make = module
            .functions
            .iter()
            .find(|row| row.name.contains(".make.d"))
            .unwrap();
        for fragment in [".f.d", ".empty.d"] {
            let function = module
                .functions
                .iter()
                .find(|row| row.name.contains(fragment))
                .unwrap();
            assert!(routes.contains(&function.name), "{routes:?}");
            let producers = function
                .instructions
                .iter()
                .filter(|row| {
                    matches!(&row.operation,
                Operation::DirectCall { callee, .. } if *callee == make.id)
                })
                .collect::<Vec<_>>();
            let [produced] = producers.as_slice() else {
                panic!("one physical source call");
            };
            let [owner @ EntityId::Value(_)] = produced.results.as_slice() else {
                panic!("actual factory Array owner");
            };
            let drops = function.instructions.iter().filter(|row| matches!(row.operation,
                Operation::Drop { owner: value } if from_same_producer(function, EntityId::Value(value), *owner))).collect::<Vec<_>>();
            let [left, right] = drops.as_slice() else {
                panic!("independent physical Break and exhaustion release sites");
            };
            assert_ne!(left.block, right.block);
            let place_of = |operand| {
                function
                    .instructions
                    .iter()
                    .find_map(|row| match (&row.operation, row.results.as_slice()) {
                        (Operation::RootPlace { owner }, [EntityId::Place(place)])
                            if from_same_producer(function, EntityId::Value(*owner), operand) =>
                        {
                            Some(*place)
                        }
                        _ => None,
                    })
                    .unwrap()
            };
            let loan_of = |place| {
                function
                    .instructions
                    .iter()
                    .find_map(|row| match (&row.operation, row.results.as_slice()) {
                        (
                            Operation::BorrowBegin {
                                place: borrowed,
                                kind: crate::ssa::model::LoanKind::Shared,
                            },
                            [loan @ EntityId::Loan(_)],
                        ) if *borrowed == place => Some(*loan),
                        _ => None,
                    })
                    .unwrap()
            };
            let source_loan = loan_of(place_of(*owner));
            let element_place = function
                .instructions
                .iter()
                .find_map(|row| match (&row.operation, row.results.as_slice()) {
                    (Operation::ContainerElementPlace { owner, .. }, [EntityId::Place(place)])
                        if from_same_producer(function, *owner, source_loan) =>
                    {
                        Some(*place)
                    }
                    _ => None,
                })
                .unwrap();
            let element_loan = loan_of(element_place);
            let cleanup = [left, right].map(|release| {
                function
                    .block(release.block)
                    .unwrap()
                    .instructions
                    .iter()
                    .filter_map(|id| {
                        let row = function.instruction(*id).unwrap();
                        match row.operation {
                            Operation::BorrowEnd { loan }
                                if from_same_producer(
                                    function,
                                    EntityId::Loan(loan),
                                    element_loan,
                                ) =>
                            {
                                Some("element")
                            }
                            Operation::BorrowEnd { loan }
                                if from_same_producer(
                                    function,
                                    EntityId::Loan(loan),
                                    source_loan,
                                ) =>
                            {
                                Some("source")
                            }
                            Operation::Drop { owner: actual }
                                if from_same_producer(
                                    function,
                                    EntityId::Value(actual),
                                    *owner,
                                ) =>
                            {
                                Some("array")
                            }
                            _ => None,
                        }
                    })
                    .collect::<Vec<_>>()
            });
            assert!(cleanup.contains(&vec!["element", "source", "array"]));
            assert!(cleanup.contains(&vec!["source", "array"]));
        }
        crate::ssa::verify::verify_program(&program).unwrap();
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        // Both real clones are freed before their buffer on Break. The
        // empty Array takes exhaustion and has no physical buffer to free.
        assert_success(
            &run_counted_allocations_in_order(&llvm, &[1, 0, 2]),
            b"make\none\nbetween\nmake\ndone\n",
        );
    }
}

#[test]
fn tagged_nullable_int_array_break_reads_real_element_then_retires_its_provider() {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
        },
        ssa::{
            model::{EntityId, LoanKind, Operation, PlaceAccess, TerminatorKind},
            refine_subset_tests::routing::from_same_producer,
        },
    };
    use lang_frontend::{
        name_resolution::SymbolKind,
        ownership_checking::{
            UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
            UnitIterationExitKind as Exit,
        },
        type_checking::UnitSequentialIterationBinding,
    };
    let source = r#"fun make(own empty: Boolean): Array<Int?> {
    if (empty) { return arrayOf<Int?>() }
    return arrayOf<Int?>(0, null, 2)
}
fun f(): Unit {
    for (item in make(false)) {
        if (item == null) { println("null"); break }
        println("present")
    }
}
fun empty(): Unit {
    for (item in make(true)) {
        if (item == null) { println("unexpected null"); break }
        println("unexpected present")
    }
}
fun main(): Unit { f(); println("between"); empty(); println("done") }"#;
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("nullable-int-array-break.ko", source)
        } else {
            UnitSource::analyze("nullable-int-array-break.ko", source)
        }
        .unwrap();
        let plans = unit.ownership().iterations();
        assert_eq!(plans.len(), 2);
        for plan in plans {
            let descriptor = plan.descriptor();
            let provider = descriptor.statement();
            let UnitSequentialIterationBinding::Name(binding) = descriptor.binding() else {
                panic!("an actual element binding is needed");
            };
            let mut kinds = [false; 3];
            for edge in plan.exits() {
                let point = edge.point();
                let tail = match edge.kind() {
                    Exit::Fallthrough => {
                        assert!(!std::mem::replace(&mut kinds[0], true));
                        assert!(enter_element_end(edge.actions(), provider, *binding).is_empty());
                        continue;
                    }
                    Exit::Break(jump) => {
                        assert!(!std::mem::replace(&mut kinds[1], true));
                        assert_eq!(point, UnitDropPoint::ControlTransfer(jump));
                        assert_eq!(
                            unit.ownership().iteration_cleanup_at(point),
                            Some(edge.actions())
                        );
                        enter_element_end(edge.actions(), provider, *binding)
                    }
                    Exit::Exhaustion => {
                        assert!(!std::mem::replace(&mut kinds[2], true));
                        assert_eq!(point, UnitDropPoint::LoopExit(provider));
                        edge.actions()
                    }
                    other => panic!("unexpected exact exit {other:?}"),
                };
                assert!(
                    matches!(tail, [Action::FinishProvider(finished), Action::EndSource(source), Action::Drop(drop)]
                    if *finished == provider && *source == provider && drop.point() == point
                        && drop.target() == UnitDropTarget::Temporary(descriptor.source()) && !drop.is_conditional_temporary())
                );
            }
            assert_eq!(kinds, [true; 3]);
        }

        let entry = unit.declaration("main", SymbolKind::Function);
        let (lowered, routes) = crate::ssa::refine::observe_routing(|| unit.lower_entry(entry));
        let (program, entry) = lowered.unwrap();
        let module = program.module(entry.module()).unwrap();
        let make = module
            .functions
            .iter()
            .find(|f| f.name.contains(".make.d"))
            .unwrap();
        for name in [".f.d", ".empty.d"] {
            let f = module
                .functions
                .iter()
                .find(|f| f.name.contains(name))
                .unwrap();
            assert!(routes.contains(&f.name), "{routes:?}");
            let actual_factory = f
                .instructions
                .iter()
                .find(|i| {
                    matches!(i.operation,
                Operation::DirectCall { callee, .. } if callee == make.id)
                })
                .unwrap();
            let [array @ EntityId::Value(_)] = actual_factory.results.as_slice() else {
                panic!("actual owned array result");
            };
            let element = f
                .instructions
                .iter()
                .find_map(|row| match (&row.operation, row.results.as_slice()) {
                    (Operation::ContainerElementPlace { .. }, [EntityId::Place(place)]) => {
                        Some(*place)
                    }
                    _ => None,
                })
                .expect("real indexed element place");
            let actual_child = f
                .instructions
                .iter()
                .find_map(|row| match (&row.operation, row.results.as_slice()) {
                    (
                        Operation::BorrowBegin {
                            place,
                            kind: LoanKind::Shared,
                        },
                        [EntityId::Loan(loan)],
                    ) if *place == element => Some(*loan),
                    _ => None,
                })
                .expect("actual shared child loan");
            let read = f
                .instructions
                .iter()
                .find_map(|row| match (&row.operation, row.results.as_slice()) {
                    (
                        Operation::Read {
                            source: PlaceAccess::Loan(loan),
                        },
                        [value @ EntityId::Value(_)],
                    ) if from_same_producer(
                        f,
                        EntityId::Loan(*loan),
                        EntityId::Loan(actual_child),
                    ) =>
                    {
                        Some(*value)
                    }
                    _ => None,
                })
                .expect("copy of the tagged nullable element from its loan");
            // Ordinary scalar comparison emits a Boolean presence predicate;
            // it need not mint a payload loan as a NullableBranch would.
            let [predicate] = f
                .instructions
                .iter()
                .filter(|row| {
                    matches!(&row.operation,
                    Operation::NullableIsNull { owner }
                        if from_same_producer(f, EntityId::Value(*owner), read))
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one null predicate of the actual copied element");
            };
            let [condition @ EntityId::Value(_)] = predicate.results.as_slice() else {
                panic!("actual Boolean null predicate");
            };
            assert!(matches!(
                f.block(predicate.block).unwrap().terminator.as_ref().map(|term| &term.kind),
                Some(TerminatorKind::Conditional { condition: branch, .. })
                    if from_same_producer(f, EntityId::Value(*branch), *condition)
            ));
            let drops = f
                .instructions
                .iter()
                .filter(|row| {
                    matches!(row.operation,
                Operation::Drop { owner } if from_same_producer(f, EntityId::Value(owner), *array))
                })
                .collect::<Vec<_>>();
            let [left, right] = drops.as_slice() else {
                panic!("exact break and exhaustion provider release sites");
            };
            assert_ne!(left.block, right.block);
        }
        crate::ssa::verify::verify_program(&program).unwrap();
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        // 0 is Some, null ends the first iteration sequence, and an empty
        // source never enters the loop or allocates a physical backing buffer.
        assert_success(
            &run_counted_allocations_in_order(&llvm, &[0]),
            b"present\nnull\nbetween\ndone\n",
        );
    }
}

#[test]
fn nullable_int_array_continue_and_return_transport_the_actual_element_copy() {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
        },
        ssa::{
            model::{EntityId, LoanKind, Operation, PlaceAccess, TerminatorKind},
            refine_subset_tests::routing::from_same_producer,
        },
    };
    use lang_frontend::{
        name_resolution::SymbolKind,
        ownership_checking::{
            UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
            UnitIterationExitKind as Exit,
        },
        type_checking::UnitSequentialIterationBinding,
    };
    const HEADER: &str = r#"fun make(own firstNull: Boolean): Array<Int?> {
    if (firstNull) { return arrayOf<Int?>(null, 0) }
    return arrayOf<Int?>(0)
}
"#;
    let worker = r#"fun f(again: Boolean, own fallback: Int?): Int? {
    for (item in make(true)) {
        if (again) { println("skip"); continue }
        println("read")
        return item
    }
    return fallback
}"#;
    let present = worker
        .replace("fun f(", "fun present(")
        .replace("make(true)", "make(false)");
    let source = format!(
        r#"{HEADER}{worker}
{present}
fun main(): Unit {{
    val absent = f(false, 99)
    if (absent == null) {{ println("null") }}
    val exhausted = f(true, 99)
    if (exhausted!! == 99) {{ println("fallback") }}
    val zero = present(false, 99)
    if (zero!! == 0) {{ println("zero") }}
}}"#
    );
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("nullable-int-array-return.ko", &source)
        } else {
            UnitSource::analyze("nullable-int-array-return.ko", &source)
        }
        .unwrap();
        let plans = unit.ownership().iterations();
        assert_eq!(plans.len(), 2);
        for plan in plans {
            let descriptor = plan.descriptor();
            let provider = descriptor.statement();
            let UnitSequentialIterationBinding::Name(binding) = descriptor.binding() else {
                panic!("named iteration loan");
            };
            let mut seen = [false; 3];
            for exit in plan.exits() {
                let point = exit.point();
                let (slot, actions) = match exit.kind() {
                    Exit::Continue(jump) => {
                        assert_eq!(point, UnitDropPoint::ControlTransfer(jump));
                        assert_eq!(
                            unit.ownership().iteration_cleanup_at(point),
                            Some(exit.actions())
                        );
                        assert!(enter_element_end(exit.actions(), provider, *binding).is_empty());
                        assert!(!std::mem::replace(&mut seen[0], true));
                        continue;
                    }
                    Exit::Return(jump) => {
                        assert_eq!(point, UnitDropPoint::ControlTransfer(jump));
                        assert_eq!(
                            unit.ownership().iteration_cleanup_at(point),
                            Some(exit.actions())
                        );
                        (1, enter_element_end(exit.actions(), provider, *binding))
                    }
                    Exit::Exhaustion => {
                        assert_eq!(point, UnitDropPoint::LoopExit(provider));
                        (2, exit.actions())
                    }
                    kind => panic!("only exact Continue, Return and exhaustion allowed: {kind:?}"),
                };
                assert!(!std::mem::replace(&mut seen[slot], true));
                assert!(
                    matches!(actions, [Action::FinishProvider(finished), Action::EndSource(ended), Action::Drop(drop)]
                    if *finished == provider && *ended == provider && drop.point() == point
                        && drop.target() == UnitDropTarget::Temporary(descriptor.source()) && !drop.is_conditional_temporary())
                );
            }
            assert_eq!(seen, [true; 3]);
        }

        let entry = unit.declaration("main", SymbolKind::Function);
        let (lowered, routes) = crate::ssa::refine::observe_routing(|| unit.lower_entry(entry));
        let (program, entry) = lowered.unwrap();
        let module = program.module(entry.module()).unwrap();
        let make = module
            .functions
            .iter()
            .find(|f| f.name.contains(".make.d"))
            .unwrap();
        for name in [".f.d", ".present.d"] {
            let f = module
                .functions
                .iter()
                .find(|f| f.name.contains(name))
                .unwrap();
            assert!(routes.contains(&f.name), "{routes:?}");
            let array = f
                .instructions
                .iter()
                .find_map(|row| match (&row.operation, row.results.as_slice()) {
                    (Operation::DirectCall { callee, .. }, [owner @ EntityId::Value(_)])
                        if *callee == make.id =>
                    {
                        Some(*owner)
                    }
                    _ => None,
                })
                .unwrap();
            let root = f
                .instructions
                .iter()
                .find_map(|row| match (&row.operation, row.results.as_slice()) {
                    (Operation::RootPlace { owner }, [EntityId::Place(place)])
                        if from_same_producer(f, EntityId::Value(*owner), array) =>
                    {
                        Some(*place)
                    }
                    _ => None,
                })
                .unwrap();
            let source_loan = f
                .instructions
                .iter()
                .find_map(|row| match (&row.operation, row.results.as_slice()) {
                    (
                        Operation::BorrowBegin {
                            place,
                            kind: LoanKind::Shared,
                        },
                        [loan @ EntityId::Loan(_)],
                    ) if *place == root => Some(*loan),
                    _ => None,
                })
                .unwrap();
            let child =
                f.instructions
                    .iter()
                    .find_map(|row| match (&row.operation, row.results.as_slice()) {
                        (
                            Operation::ContainerElementPlace { owner, .. },
                            [EntityId::Place(place)],
                        ) if from_same_producer(f, *owner, source_loan) => Some(*place),
                        _ => None,
                    })
                    .unwrap();
            let loan = f
                .instructions
                .iter()
                .find_map(|row| match (&row.operation, row.results.as_slice()) {
                    (
                        Operation::BorrowBegin {
                            place,
                            kind: LoanKind::Shared,
                        },
                        [loan @ EntityId::Loan(_)],
                    ) if *place == child => Some(*loan),
                    _ => None,
                })
                .unwrap();
            let early = f
                .blocks
                .iter()
                .find(|block| {
                    block.terminator.as_ref().is_some_and(|term| {
                        unit.sources().slice(term.origin.span()).ok() == Some("return item")
                    })
                })
                .expect("actual typed element Return");
            let TerminatorKind::Return { values } = &early.terminator.as_ref().unwrap().kind else {
                panic!("actual return of the element copy");
            };
            let [returned] = values.as_slice() else {
                panic!("one copy");
            };
            let cleanup = early
                .instructions
                .iter()
                .filter_map(|id| {
                    let row = f.instruction(*id).unwrap();
                    match row.operation {
                        Operation::Read {
                            source: PlaceAccess::Loan(read),
                        } if from_same_producer(f, EntityId::Loan(read), loan)
                            && row.results.iter().any(|value| {
                                from_same_producer(f, EntityId::Value(*returned), *value)
                            }) =>
                        {
                            Some("copy")
                        }
                        Operation::BorrowEnd { loan: ended }
                            if from_same_producer(f, EntityId::Loan(ended), loan) =>
                        {
                            Some("end element")
                        }
                        Operation::BorrowEnd { loan: ended }
                            if from_same_producer(f, EntityId::Loan(ended), source_loan) =>
                        {
                            Some("end source")
                        }
                        Operation::Drop { owner }
                            if from_same_producer(f, EntityId::Value(owner), array) =>
                        {
                            Some("array")
                        }
                        _ => None,
                    }
                })
                .collect::<Vec<_>>();
            assert_eq!(cleanup, ["copy", "end element", "end source", "array"]);
        }
        crate::ssa::verify::verify_program(&program).unwrap();
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        assert_success(
            &run_counted_allocations_in_order(&llvm, &[0, 1, 2]),
            b"read\nnull\nskip\nskip\nfallback\nread\nzero\n",
        );
    }
}
