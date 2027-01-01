//! Break, continue and exhaustion preserve the actual Array provider.
use super::route;

#[test]
fn literal_array_break_and_exhaustion_end_the_same_original_provider_on_distinct_edges() {
    use super::super::routing::routes_from_entry;
    use crate::ssa::model::{EntityId, Operation};

    // Keep the original Compatibility control's conditional Break and add an
    // independent control condition; the provider cleanup, not syntax, admits both.
    const SOURCE: &str = r#"fun f(): Unit {
    for (item in arrayOf(1, 2)) {
        if (item == 2) { break }
    }
}
fun observe(stop: Boolean): Unit {
    for (item in arrayOf(1, 2)) {
        println("visit")
        if (stop) { break }
    }
}
fun main(): Unit { f(); observe(true); println("between"); observe(false) }"#;
    let (lowered, routes) = routes_from_entry(SOURCE, "main");
    let program = lowered.expect("ordinary provider SSA");
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();

    for name in ["f", "observe"] {
        let function = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.starts_with(&format!("koven.p.{name}.d")))
            .unwrap();
        assert!(routes.contains(&function.name), "{routes:?}");
        let owner = function
            .instructions
            .iter()
            .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (Operation::ContainerConstruct { .. }, [EntityId::Value(owner)]) => Some(*owner),
                _ => None,
            })
            .expect("the real literal array owner");
        assert_sequential_provider_break_and_exhaustion(function, owner);
    }

    let unrelated_edge = SOURCE.replace(
        "if (item == 2) { break }",
        "if (item == 1) { continue }; if (item == 2) { return }",
    );
    assert_ne!(unrelated_edge, SOURCE);
    let (lowered, routed) = route(&unrelated_edge);
    assert!(
        routed,
        "the ordinary literal provider now has its own mixed Continue/Return proof"
    );
    crate::ssa::verify::verify_program(&lowered.expect("legal mixed exits on Refine")).unwrap();

    let output = crate::native_tests::emit_link_and_run("literal-array-break.ko", SOURCE, "main");
    crate::native_tests::boxed_enum_tests::assert_success(
        &output,
        b"visit\nbetween\nvisit\nvisit\n",
    );
}

#[test]
fn ordinary_literal_string_array_conditional_break_closes_the_borrowed_element_before_owner() {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
        },
        ssa::model::{EntityId, Operation},
    };
    use lang_frontend::name_resolution::SymbolKind;

    const BODY: &str = r#"fun f(own stop: Boolean): Unit {
    for (label in arrayOf("one", "two")) {
        println(label)
        if (stop) { break }
    }
}"#;
    let source = format!("{BODY}\nfun main(): Unit {{ f(true); println(\"between\"); f(false) }}");
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("literal-string-break.ko", &source)
        } else {
            UnitSource::analyze("literal-string-break.ko", &source)
        }
        .unwrap();
        let entry = unit.declaration("main", SymbolKind::Function);
        let (lowered, routes) = crate::ssa::refine::observe_routing(|| unit.lower_entry(entry));
        let (program, entry) = lowered.expect("the owned temporary has checked cleanup");
        let f = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(".f.d"))
            .unwrap();
        assert!(routes.contains(&f.name), "{routes:?}");
        let [owner] = f
            .instructions
            .iter()
            .filter_map(|row| match (&row.operation, row.results.as_slice()) {
                (Operation::ContainerConstruct { .. }, [EntityId::Value(owner)]) => Some(*owner),
                _ => None,
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one original literal array owner");
        };
        assert_sequential_provider_break_and_exhaustion(f, owner);
        crate::ssa::verify::verify_program(&program).unwrap();
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        assert_success(
            &run_counted_allocations_in_order(&llvm, &[0, 1]),
            b"one\nbetween\none\ntwo\n",
        );
    }
    let return_source = BODY.replace(
        "if (stop) { break }",
        r#"if (stop) { return }; if (label == "one") { continue }; if (label == "two") { break }"#,
    );
    assert_ne!(return_source, BODY);
    let (lowered, refine) = route(&return_source);
    assert!(
        !refine,
        "a mixed Return/Continue/Break body remains outside the bounded lane"
    );
    let program = lowered.expect("the independently mixed exits are still legal");
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
}

#[test]
fn ordinary_literal_string_array_continue_releases_the_element_before_advancing() {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
        },
        ssa::{
            borrow_memory_test_support::borrowed_cleanup_carrier::instructions,
            model::{EntityId, Operation},
        },
    };
    use lang_frontend::name_resolution::SymbolKind;

    const SOURCE: &str = r#"fun f(own skip: Boolean): Unit {
    for (label in arrayOf("one", "two")) {
        println(label)
        if (skip) { continue }
        println("tail")
    }
}
fun main(): Unit { f(true); println("between"); f(false) }"#;
    let text = format!("package p\n{SOURCE}");
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("p/literal-string-continue.ko", &text)
        } else {
            UnitSource::analyze("p/literal-string-continue.ko", &text)
        }
        .unwrap();
        let entry = unit.declaration("main", SymbolKind::Function);
        let (lowered, routes) = crate::ssa::refine::observe_routing(|| unit.lower_entry(entry));
        let (program, entry) =
            lowered.expect("ordinary temporary provider with exact continue cleanup");
        let f = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(".f.d"))
            .unwrap();
        assert!(routes.contains(&f.name), "{routes:?}");
        let [construct] = f
            .instructions
            .iter()
            .filter(|row| matches!(row.operation, Operation::ContainerConstruct { .. }))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one original temporary owner");
        };
        let [EntityId::Value(owner)] = construct.results.as_slice() else {
            panic!("actual array owner");
        };
        let preheader = instructions(f, construct.block).unwrap();
        let root = preheader
            .iter()
            .find_map(|row| match (&row.operation, row.results.as_slice()) {
                (Operation::RootPlace { owner: candidate }, [EntityId::Place(place)])
                    if candidate == owner =>
                {
                    Some(*place)
                }
                _ => None,
            })
            .expect("root place for that exact Array");
        assert_sequential_provider_continue_and_exhaustion(f, *owner, root, &preheader, SOURCE);
        crate::ssa::verify::verify_program(&program).unwrap();
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        assert_success(
            &run_counted_allocations_in_order(&llvm, &[0, 1]),
            b"one\ntwo\nbetween\none\ntail\ntwo\ntail\n",
        );
    }
}

fn assert_sequential_provider_break_and_exhaustion(
    function: &crate::ssa::model::Function,
    owner: crate::ssa::model::ValueId,
) {
    use super::super::routing::from_same_producer;
    use crate::ssa::{
        borrow_memory_test_support::borrowed_cleanup_carrier::instructions,
        model::{EntityId, LoanKind, Operation, TerminatorKind},
    };
    let place = function
        .instructions
        .iter()
        .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (Operation::RootPlace { owner: root }, [EntityId::Place(place)]) if *root == owner => {
                Some(*place)
            }
            _ => None,
        })
        .expect("source root place");
    let shared = |place| {
        function
            .instructions
            .iter()
            .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (
                    Operation::BorrowBegin {
                        place: origin,
                        kind: LoanKind::Shared,
                    },
                    [loan @ EntityId::Loan(_)],
                ) if *origin == place => Some(*loan),
                _ => None,
            })
            .expect("real shared borrow")
    };
    let source_loan = shared(place);
    let elem_place = function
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
        .expect("element from the original source");
    let element_loan = shared(elem_place);

    let closes = function
        .blocks
        .iter()
        .filter_map(|block| {
            let ops = instructions(function, block.id).unwrap();
            let owner_drop = ops.iter().position(|inst| {
                matches!(inst.operation, Operation::Drop { owner: dropped }
            if from_same_producer(function, EntityId::Value(dropped), EntityId::Value(owner)))
            })?;
            let loan_end = |expected| {
                ops.iter().position(|inst| {
                    matches!(inst.operation, Operation::BorrowEnd { loan }
            if from_same_producer(function, EntityId::Loan(loan), expected))
                })
            };
            let source_end = loan_end(source_loan).expect("original source end on this edge");
            assert!(source_end < owner_drop);
            let element_end = loan_end(element_loan);
            assert!(element_end.is_none_or(|element_end| element_end < source_end));
            let TerminatorKind::Branch(edge) = &block.terminator.as_ref().unwrap().kind else {
                panic!("each cleanup path then joins the loop exit")
            };
            Some((block.id, edge.target, element_end.is_some()))
        })
        .collect::<Vec<_>>();
    let [first, second] = closes.as_slice() else {
        panic!("one cleanup per Break and exhaustion edge: {closes:?}")
    };
    assert_ne!(first.0, second.0);
    assert_eq!(first.1, second.1, "both actual paths join after cleanup");
    assert_ne!(
        first.2, second.2,
        "only Break carries the active element to end"
    );
}

#[test]
fn factory_array_break_and_exhaustion_join_after_retiring_the_actual_returned_owner() {
    use super::super::routing::routes_from_entry;
    use crate::ssa::{
        borrow_memory_test_support::borrowed_cleanup_carrier::instructions,
        model::{EntityId, Operation},
    };

    const SOURCE: &str = r#"fun make(): Array<Int> { println("make"); return arrayOf(1, 2) }
value class Pair(val first: Int, val second: Int)
fun f(): Unit {
    for (item in make()) {
        if (item == 2) { break }
    }
}
fun produce(seed: Int): Array<Int> { println("produce"); return arrayOf(seed, seed) }
fun observe(stop: Boolean): Unit {
    for (item in produce(7)) {
        if (item == 7) { println("visit") }
        if (stop) { break }
    }
}
fun main(): Unit { f(); observe(true); println("between"); observe(false) }"#;
    let (lowered, routes) = routes_from_entry(SOURCE, "main");
    let program = lowered.expect("real ordinary Unit");
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let module = &program.modules[0];
    let named = |name| {
        module
            .functions
            .iter()
            .find(|f| f.name.starts_with(&format!("koven.p.{name}.d")))
            .unwrap()
    };
    for (caller, callee) in [("f", "make"), ("observe", "produce")] {
        let function = named(caller);
        assert!(routes.contains(&function.name), "{routes:?}");
        let calls = function
            .instructions
            .iter()
            .filter(|i| {
                matches!(&i.operation,
            Operation::DirectCall { callee: target, receiver: None, .. }
                if *target == named(callee).id)
            })
            .collect::<Vec<_>>();
        let [call] = calls.as_slice() else {
            panic!("exactly one provider dispatch per invocation")
        };
        let [EntityId::Value(owner)] = call.results.as_slice() else {
            panic!("real returned owner")
        };
        if caller == "observe" {
            let Operation::DirectCall { arguments, .. } = &call.operation else {
                unreachable!()
            };
            let [EntityId::Loan(arg)] = arguments.as_slice() else {
                panic!("one original Borrow scalar")
            };
            let preheader = function
                .blocks
                .iter()
                .find(|b| b.instructions.contains(&call.id))
                .unwrap();
            let ops = instructions(function, preheader.id).unwrap();
            let dispatch = ops.iter().position(|i| i.id == call.id).unwrap();
            let ends = ops
                .iter()
                .enumerate()
                .filter_map(|(i, op)| {
                    (op.operation == Operation::BorrowEnd { loan: *arg }).then_some(i)
                })
                .collect::<Vec<_>>();
            let [end] = ends.as_slice() else {
                panic!("unique real argument end before iteration")
            };
            let provider = ops
                .iter()
                .position(|op| op.operation == Operation::RootPlace { owner: *owner })
                .unwrap();
            assert!(dispatch < *end && *end < provider);
        }
        assert_sequential_provider_break_and_exhaustion(function, *owner);
    }

    let other_exit = SOURCE.replace(
        "if (item == 2) { break }",
        "if (item == 1) { continue }; if (item == 2) { return }",
    );
    assert_ne!(other_exit, SOURCE);
    let (lowered, refined) = route(&other_exit);
    assert!(
        refined,
        "the mixed proof accepts a real zero-argument provider result"
    );
    crate::ssa::verify::verify_program(&lowered.expect("legal mixed exits on Refine")).unwrap();

    let native = crate::native_tests::emit_link_and_run("factory-array-break.ko", SOURCE, "main");
    crate::native_tests::boxed_enum_tests::assert_success(
        &native,
        b"make\nproduce\nvisit\nbetween\nproduce\nvisit\nvisit\n",
    );
}

#[test]
fn factory_array_continue_reuses_the_actual_provider_and_advances_its_cursor() {
    use super::super::routing::routes_from_entry;
    use crate::ssa::{
        borrow_memory_test_support::borrowed_cleanup_carrier::instructions,
        model::{EntityId, Operation},
    };

    const SOURCE: &str = r#"fun make(seed: Int): Array<Int> { println("make"); return arrayOf(seed, 8) }
fun f(): Unit {
    for (item in make(7)) {
        if (item == 7) { continue }
        println("visit")
    }
}
fun main(): Unit { f() }"#;

    let (program, routes) = routes_from_entry(SOURCE, "main");
    let program = program.expect("ordinary Unit lowers the original Continue edge");
    let function = program.modules[0]
        .functions
        .iter()
        .find(|f| f.name.starts_with("koven.p.f.d"))
        .expect("actual f");
    assert!(routes.contains(&function.name), "{routes:?}");
    crate::ssa::verify::verify_program(&program).unwrap();

    let [call] = function
        .instructions
        .iter()
        .filter(|i| matches!(i.operation, Operation::DirectCall { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("the factory is evaluated once");
    };
    let [EntityId::Value(provider_owner)] = call.results.as_slice() else {
        panic!("the original factory result");
    };
    let Operation::DirectCall { arguments, .. } = &call.operation else {
        unreachable!()
    };
    let [EntityId::Loan(factory_argument)] = arguments.as_slice() else {
        panic!("the original scalar Borrow argument");
    };
    let preheader = instructions(function, call.block).unwrap();
    let starts_at = preheader.iter().position(|i| i.id == call.id).unwrap();
    let argument_ends = preheader
        .iter()
        .enumerate()
        .filter_map(|(index, i)| {
            (i.operation
                == (Operation::BorrowEnd {
                    loan: *factory_argument,
                }))
            .then_some(index)
        })
        .collect::<Vec<_>>();
    let [arg_end] = argument_ends.as_slice() else {
        panic!("one actual short loan end");
    };
    let (root_at, root) = preheader
        .iter()
        .enumerate()
        .find_map(|(index, i)| match (&i.operation, i.results.as_slice()) {
            (Operation::RootPlace { owner }, [EntityId::Place(place)])
                if owner == provider_owner =>
            {
                Some((index, *place))
            }
            _ => None,
        })
        .expect("iteration root is the direct factory result");
    assert!(starts_at < *arg_end && *arg_end < root_at);
    assert_sequential_provider_continue_and_exhaustion(
        function,
        *provider_owner,
        root,
        &preheader,
        SOURCE,
    );

    let mixed = SOURCE.replace(
        "if (item == 7) { continue }",
        "if (item == 7) { continue }; if (item == 8) { return }; if (item == 9) { break }",
    );
    let (program, refined) = route(&mixed);
    assert!(
        refined,
        "the mixed proof now owns distinct Continue, Return and Break edges"
    );
    crate::ssa::verify::verify_program(&program.expect("valid mixed exits on Refine")).unwrap();

    let output =
        crate::native_tests::emit_link_and_run("factory-array-continue.ko", SOURCE, "main");
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"make\nvisit\n");
}

fn assert_sequential_provider_continue_and_exhaustion(
    function: &crate::ssa::model::Function,
    owner: crate::ssa::model::ValueId,
    root: crate::ssa::model::PlaceId,
    preheader: &[&crate::ssa::model::Instruction],
    source_text: &str,
) {
    use super::super::routing::from_same_producer;
    use crate::ssa::{
        borrow_memory_test_support::borrowed_cleanup_carrier::{instructions, parameter},
        model::{
            BinaryOperator, ComparisonOperator, EntityId, LoanKind, Operation, ScalarConstant,
            TerminatorKind,
        },
    };

    let shared_of = |place| {
        function
            .instructions
            .iter()
            .find_map(|i| match (&i.operation, i.results.as_slice()) {
                (
                    Operation::BorrowBegin {
                        place: origin,
                        kind: LoanKind::Shared,
                    },
                    [loan @ EntityId::Loan(_)],
                ) if *origin == place => Some(*loan),
                _ => None,
            })
            .expect("actual shared loan")
    };
    let source = shared_of(root);
    let (element, cursor) = function
        .instructions
        .iter()
        .find_map(|i| match (&i.operation, i.results.as_slice()) {
            (Operation::ContainerElementPlace { owner, index }, [EntityId::Place(place)])
                if from_same_producer(function, *owner, source) =>
            {
                Some((*place, *index))
            }
            _ => None,
        })
        .expect("element and cursor of the same provider");
    let element = shared_of(element);
    let header = function.blocks.iter().find(|b|
        matches!(b.terminator.as_ref().map(|t| &t.kind), Some(TerminatorKind::Conditional { when_true, .. })
            if function.block(when_true.target).is_some_and(|body|
                body.instructions.iter().any(|id| matches!(function.instruction(*id).unwrap().operation,
                    Operation::ContainerElementPlace { index, .. } if index == cursor))))
    ).expect("the actual provider header");
    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = &header.terminator.as_ref().unwrap().kind
    else {
        unreachable!()
    };
    let header_test = instructions(function, header.id)
        .unwrap()
        .into_iter()
        .find(|inst| inst.results == [EntityId::Value(*condition)])
        .expect("actual provider header condition");
    let Operation::Compare {
        operator: ComparisonOperator::LessThan,
        left: header_cursor,
        ..
    } = header_test.operation
    else {
        panic!("the real provider bound comparison")
    };
    let (_, cursor_slot) = parameter(function, EntityId::Value(header_cursor)).unwrap();
    let (element_block, element_cursor_slot) =
        parameter(function, EntityId::Value(cursor)).unwrap();
    assert_eq!(element_block, when_true.target);
    assert_eq!(
        when_true.arguments[element_cursor_slot],
        EntityId::Value(header_cursor)
    );

    let qualified_start = "package p\n".len() + source_text.find("continue").unwrap();
    let back = function.blocks.iter().find(|block|
        block.terminator.as_ref().is_some_and(|term| term.origin.span().start() == qualified_start
            && matches!(&term.kind, TerminatorKind::Branch(edge) if edge.target == header.id))
    ).expect("the actual qualified Continue branches to the same header");
    let TerminatorKind::Branch(edge) = &back.terminator.as_ref().unwrap().kind else {
        unreachable!()
    };
    let on_back = instructions(function, back.id).unwrap();
    assert!(
        on_back.iter().all(|row| match row.operation {
            Operation::BorrowEnd { loan } =>
                !from_same_producer(function, EntityId::Loan(loan), source),
            Operation::Drop { owner: dropped } =>
                !from_same_producer(function, EntityId::Value(dropped), EntityId::Value(owner)),
            _ => true,
        }),
        "the continuing edge retains custody of the original provider"
    );
    let closes = on_back
        .iter()
        .enumerate()
        .filter_map(|(position, i)| match i.operation {
            Operation::BorrowEnd { loan }
                if from_same_producer(function, EntityId::Loan(loan), element) =>
            {
                Some(position)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let [closes] = closes.as_slice() else {
        panic!("Continue ends its own current element exactly once")
    };
    let advances = on_back
        .iter()
        .enumerate()
        .filter_map(|(position, i)| match (&i.operation, i.results.as_slice()) {
            (
                Operation::Binary {
                    operator: BinaryOperator::Add,
                    right,
                    ..
                },
                [next @ EntityId::Value(_)],
            ) if edge.arguments[cursor_slot] == *next
                && preheader.iter().any(|candidate| {
                    matches!(
                        candidate.operation,
                        Operation::Constant(ScalarConstant::Integer(1))
                    ) && matches!(candidate.results.as_slice(), [one]
                        if from_same_producer(function, EntityId::Value(*right), *one))
                }) =>
            {
                Some(position)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let [advance] = advances.as_slice() else {
        panic!("Continue advances a real carried cursor")
    };
    assert!(closes < advance);
    assert!(
        edge.arguments
            .iter()
            .copied()
            .any(|actual| from_same_producer(function, actual, source))
    );
    assert!(
        edge.arguments
            .iter()
            .copied()
            .any(|actual| from_same_producer(function, actual, EntityId::Value(owner)))
    );

    let root_drops = function
        .instructions
        .iter()
        .filter(|i| {
            matches!(i.operation, Operation::Drop { owner: dropped }
            if from_same_producer(
                function,
                EntityId::Value(dropped),
                EntityId::Value(owner),
            ))
        })
        .collect::<Vec<_>>();
    let [drop] = root_drops.as_slice() else {
        panic!("only exhaustion drops the original provider");
    };
    // Literal and factory layouts may split the straight exhaustion path
    // differently. Follow the false edge to the unique provider cleanup.
    let mut exhaustion = Vec::new();
    let mut current = when_false.target;
    let mut visited = std::collections::HashSet::new();
    loop {
        assert!(visited.insert(current), "exhaustion cannot revisit a block");
        assert_ne!(current, header.id, "exhaustion cannot re-enter the loop");
        exhaustion.extend(instructions(function, current).unwrap());
        if current == drop.block {
            break;
        }
        let block = function.block(current).unwrap();
        let TerminatorKind::Branch(next) = &block.terminator.as_ref().unwrap().kind else {
            panic!("exhaustion must reach the unique provider drop on a straight path");
        };
        current = next.target;
    }
    let drop_at = exhaustion.iter().position(|i| i.id == drop.id).unwrap();
    let ends = exhaustion
        .iter()
        .enumerate()
        .filter_map(|(index, i)| match i.operation {
            Operation::BorrowEnd { loan }
                if from_same_producer(function, EntityId::Loan(loan), source) =>
            {
                Some(index)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let [end] = ends.as_slice() else {
        panic!("unique exhaustion end of the same provider");
    };
    assert!(*end < drop_at);
}

#[test]
fn literal_integer_array_continue_closes_only_the_current_element() {
    use super::super::routing::routes_from_entry;
    use crate::ssa::{
        borrow_memory_test_support::borrowed_cleanup_carrier::instructions,
        model::{EntityId, Operation},
    };
    const SOURCE: &str = r#"fun f(): Unit {
    for (item in arrayOf(1, 2)) {
        if (item == 1) { continue }
        if (item == 2) { println("second") }
    }
}
fun main(): Unit { f() }"#;
    let (program, routes) = routes_from_entry(SOURCE, "main");
    let program = program.expect("ordinary literal Int Array Continue");
    crate::ssa::verify::verify_program(&program).unwrap();
    let function = program.modules[0]
        .functions
        .iter()
        .find(|f| f.name.starts_with("koven.p.f.d"))
        .unwrap();
    assert!(routes.contains(&function.name), "{routes:?}");
    let [construct] = function
        .instructions
        .iter()
        .filter(|inst| matches!(inst.operation, Operation::ContainerConstruct { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual one literal construction")
    };
    let [EntityId::Value(owner)] = construct.results.as_slice() else {
        panic!("the literal provider owner")
    };
    let preheader = instructions(function, construct.block).unwrap();
    let root = preheader
        .iter()
        .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (Operation::RootPlace { owner: actual }, [EntityId::Place(root)])
                if actual == owner =>
            {
                Some(*root)
            }
            _ => None,
        })
        .expect("exact literal owner root");
    assert_sequential_provider_continue_and_exhaustion(function, *owner, root, &preheader, SOURCE);

    let output =
        crate::native_tests::emit_link_and_run("literal-int-array-continue.ko", SOURCE, "main");
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"second\n");
}

#[path = "provider_loop_edges/l02.rs"]
mod l02;
