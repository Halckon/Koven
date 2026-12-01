//! Literal Array mixed jumps and Unit returns close exact bindings and owners.

#[path = "literal_array_exits/computed_factory.rs"]
mod computed_factory;
use computed_factory::assert_computed_factory_argument;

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
    const OUTPUT: &[u8] =
        b"make\none\ntwo\nbetween\nmake\none\ntail\ntwo\ntail\nthree\ntail\ndone\n";
    let computed = format!(
        "fun pick(): Boolean = true\n{}",
        SOURCE.replace("make(true)", "make(pick())")
    );
    for rooted in [false, true] {
        assert_array_unit_return(
            SOURCE,
            true,
            rooted,
            Some(OUTPUT),
            ArrayProducer::LiteralFactory,
        );
        assert_array_unit_return(
            &computed,
            true,
            rooted,
            Some(OUTPUT),
            ArrayProducer::ComputedFactory,
        );
    }
}

fn assert_literal_array_unit_return(
    source_text: &str,
    mixed: bool,
    rooted: bool,
    stdout: Option<&[u8]>,
) {
    assert_array_unit_return(
        source_text,
        mixed,
        rooted,
        stdout,
        ArrayProducer::LiteralArray,
    );
}

#[derive(Clone, Copy)]
enum ArrayProducer {
    LiteralArray,
    LiteralFactory,
    ComputedFactory,
}

fn assert_array_unit_return(
    source_text: &str,
    mixed: bool,
    rooted: bool,
    stdout: Option<&[u8]>,
    producer: ArrayProducer,
) {
    let factory = !matches!(producer, ArrayProducer::LiteralArray);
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
        match producer {
            ArrayProducer::LiteralFactory => assert!(before[..dispatch_at].iter().any(|row| {
                row.results.as_slice() == [*argument]
                    && row.operation == Operation::Constant(ScalarConstant::Boolean(true))
            })),
            ArrayProducer::ComputedFactory => assert_computed_factory_argument(
                &program,
                function,
                &before[..dispatch_at],
                *argument,
            ),
            ArrayProducer::LiteralArray => unreachable!("not a factory"),
        }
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

#[path = "literal_array_exits_nullable_elements.rs"]
mod nullable_elements;
