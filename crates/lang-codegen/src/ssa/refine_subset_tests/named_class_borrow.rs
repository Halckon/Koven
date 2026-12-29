use super::route;

#[test]
fn ordinary_named_class_borrow_call_refines_without_named_string_receipt() {
    use crate::ssa::model::{EntityId, LoanKind, Operation};

    let definitions = r#"class Node {}
fun inspect(node: Node): Unit { println("seen") }"#;
    let plain = format!("{definitions}\nfun f(own node: Node): Unit {{ inspect(node) }}");
    let anchored = format!(
        "{definitions}\nfun f(own node: Node): Unit {{ val anchor: Int? = null; inspect(node) }}"
    );
    for source in [&anchored, &plain] {
        let ((lowered, routed), receipts) =
            crate::ssa::refine::named_receipt::observe(|| route(source));
        let program = lowered.expect("ordinary Unit lowers both source forms");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        assert!(
            routed,
            "named class Borrow should refine without an unrelated anchor: {source}"
        );
        assert!(
            receipts.is_empty(),
            "String-only named receipt remains unchanged"
        );
        let function = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(".f.d"))
            .unwrap();
        let callee = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(".inspect.d"))
            .unwrap();
        let [EntityId::Value(owner)] = function
            .block(function.entry_block().unwrap())
            .unwrap()
            .parameters
            .as_slice()
        else {
            panic!("one original owner")
        };
        let root = function
            .instructions
            .iter()
            .find(|i| i.operation == (Operation::RootPlace { owner: *owner }))
            .unwrap();
        let [EntityId::Place(place)] = root.results.as_slice() else {
            panic!("exact owner root")
        };
        let begin = function
            .instructions
            .iter()
            .position(|i| {
                i.operation
                    == (Operation::BorrowBegin {
                        place: *place,
                        kind: LoanKind::Shared,
                    })
            })
            .unwrap();
        let [EntityId::Loan(loan)] = function.instructions[begin].results.as_slice() else {
            panic!("one real call loan")
        };
        let call = function.instructions.iter().position(|i| matches!(&i.operation, Operation::DirectCall { callee: target, receiver: None, arguments } if *target == callee.id && arguments.as_slice() == [EntityId::Loan(*loan)])).unwrap();
        let end = function
            .instructions
            .iter()
            .position(|i| i.operation == (Operation::BorrowEnd { loan: *loan }))
            .unwrap();
        let releases: Vec<_> = function
            .instructions
            .iter()
            .enumerate()
            .filter(|(_, i)| matches!(i.operation, Operation::Drop { .. }))
            .collect();
        let [(drop, release)] = releases.as_slice() else {
            panic!("one release")
        };
        assert_eq!(release.operation, Operation::Drop { owner: *owner });
        assert!(begin < call && call < end && end < *drop);
    }
    let source = format!("{plain}\nfun main(): Unit {{ f(Node()) }}");
    let output = crate::native_tests::emit_link_and_run("named-class-borrow.ko", &source, "main");
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"seen\n");
}

#[test]
fn ordinary_named_class_two_calls_end_each_loan_before_one_owner_drop() {
    use crate::ssa::model::{EntityId, LoanKind, Operation};

    // Former unforced Compatibility control, now with a normal native driver.
    let source = r#"class Node {}
fun inspect(node: Node): Unit { println("seen") }
fun f(own node: Node): Unit { inspect(node); inspect(node) }"#;
    let ((lowered, routed), receipts) =
        crate::ssa::refine::named_receipt::observe(|| route(source));
    assert!(routed, "ordinary double Shared argument call should refine");
    assert!(receipts.is_empty(), "do not use the String receipt");
    let program = lowered.expect("ordinary Unit lowers");
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let module = &program.modules[0];
    let f = module
        .functions
        .iter()
        .find(|f| f.name.contains(".f.d"))
        .unwrap();
    let inspect = module
        .functions
        .iter()
        .find(|f| f.name.contains(".inspect.d"))
        .unwrap();
    let [EntityId::Value(owner)] = f.blocks[0].parameters.as_slice() else {
        panic!("one physical owner parameter");
    };
    let roots = f
        .instructions
        .iter()
        .filter_map(|i| match (&i.operation, i.results.as_slice()) {
            (Operation::RootPlace { owner: root }, [EntityId::Place(place)]) if root == owner => {
                Some(*place)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let mut loans = Vec::new();
    let mut last_end = None;
    for (begin, instruction) in f.instructions.iter().enumerate() {
        let (
            Operation::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            },
            [EntityId::Loan(loan)],
        ) = (&instruction.operation, instruction.results.as_slice())
        else {
            continue;
        };
        assert!(roots.contains(place), "borrow original owner");
        assert!(
            last_end.is_none_or(|end| end < begin),
            "loans do not cross calls"
        );
        assert!(!loans.contains(loan), "fresh loan each call");
        loans.push(*loan);
        let calls = f
            .instructions
            .iter()
            .enumerate()
            .filter(|(_, i)| {
                matches!(&i.operation,
                    Operation::DirectCall { callee, receiver: None, arguments }
                        if *callee == inspect.id && arguments.as_slice() == [EntityId::Loan(*loan)]
                )
            })
            .map(|(at, _)| at)
            .collect::<Vec<_>>();
        let ends = f
            .instructions
            .iter()
            .enumerate()
            .filter(|(_, i)| i.operation == Operation::BorrowEnd { loan: *loan })
            .map(|(at, _)| at)
            .collect::<Vec<_>>();
        let ([call], [end]) = (calls.as_slice(), ends.as_slice()) else {
            panic!("one direct use and end for each loan");
        };
        assert!(begin < *call && call < end);
        last_end = Some(*end);
    }
    assert_eq!(loans.len(), 2);
    let drops = f
        .instructions
        .iter()
        .enumerate()
        .filter(|(_, i)| matches!(i.operation, Operation::Drop { .. }))
        .collect::<Vec<_>>();
    let [(point, drop)] = drops.as_slice() else {
        panic!("one owner retirement")
    };
    assert_eq!(drop.operation, Operation::Drop { owner: *owner });
    assert!(last_end.unwrap() < *point);
    let source = format!("{source}\nfun main(): Unit {{ f(Node()) }}");
    let output =
        crate::native_tests::emit_link_and_run("named-class-two-borrows.ko", &source, "main");
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"seen\nseen\n");
}

#[test]
fn ordinary_named_class_sequence_retires_only_after_each_actual_call_ends() {
    let source = r#"class Node {}
fun inspect(node: Node): Unit { println("seen") }
fun f(own node: Node): Unit { inspect(node); inspect(node); inspect(node) }
fun main(): Unit { f(Node()) }"#;
    verify_named_class_sequence(source, &["inspect"; 3], b"seen\nseen\nseen\n");
}

#[test]
fn ordinary_named_class_sequence_resolves_each_distinct_target_and_retires_the_same_owner() {
    let source = r#"class Node {}
fun inspect(node: Node): Unit { println("seen") }
fun other(node: Node): Int { println("other"); return 3 }
fun f(own node: Node): Unit { inspect(node); other(node); inspect(node) }
fun main(): Unit { f(Node()) }"#;
    verify_named_class_sequence(
        source,
        &["inspect", "other", "inspect"],
        b"seen\nother\nseen\n",
    );
}

#[test]
fn ordinary_named_class_sequence_delivers_a_mixed_shared_value_abi() {
    let source = r#"class Node {}
fun inspect(node: Node): Unit { println("seen") }
fun decorated(node: Node, own marker: Int): Unit {
    if (marker == 9) { println("nine") } else { println("wrong marker") }
}
fun f(own node: Node): Unit { inspect(node); decorated(node, 9); inspect(node) }
fun main(): Unit { f(Node()) }"#;
    verify_named_class_sequence(
        source,
        &["inspect", "decorated", "inspect"],
        b"seen\nnine\nseen\n",
    );

    for call in [
        "decorated(node, marker = 9)",
        "decorated(marker = 9, node = node)",
    ] {
        let named = source.replace("decorated(node, 9)", call);
        verify_named_class_sequence(
            &named,
            &["inspect", "decorated", "inspect"],
            b"seen\nnine\nseen\n",
        );
    }

    let computed = format!(
        "fun pick(): Int {{ return 9 }}\n{}",
        source.replace(
            "decorated(node, 9)",
            "decorated(marker = pick(), node = node)"
        )
    );
    let (lowered, routed) = route(computed.split("fun main").next().unwrap());
    assert!(
        !routed,
        "an additional producer is still outside the exact scalar ABI"
    );
    let program = lowered.unwrap();
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
}

fn verify_named_class_sequence(source: &str, targets: &[&str], stdout: &[u8]) {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
        },
        ssa::model::{EntityId, LoanKind, Operation, ScalarConstant},
    };
    use lang_frontend::name_resolution::SymbolKind;

    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("named-class-three-borrows.ko", source)
        } else {
            UnitSource::analyze("named-class-three-borrows.ko", source)
        }
        .unwrap();
        let entry = unit.declaration("main", SymbolKind::Function);
        let ((lowered, routes), receipts) = crate::ssa::refine::named_receipt::observe(|| {
            crate::ssa::refine::observe_routing(|| unit.lower_entry(entry))
        });
        let (program, entry) = lowered.unwrap();
        assert!(receipts.is_empty(), "not a String receipt");
        let module = &program.modules[0];
        let f = module
            .functions
            .iter()
            .find(|f| f.name.contains(".f.d"))
            .unwrap();
        assert!(routes.contains(&f.name), "{routes:?}");
        let mut expected_targets = targets.iter();
        let [block] = f.blocks.as_slice() else {
            panic!("straight-line borrow sequence");
        };
        let [EntityId::Value(owner)] = block.parameters.as_slice() else {
            panic!("original class owner");
        };
        let rows = block
            .instructions
            .iter()
            .map(|id| f.instruction(*id).unwrap())
            .collect::<Vec<_>>();
        let mut checked = std::collections::BTreeSet::new();
        let mut prior_end = None;
        let mut prior_source_end = None;
        for (at, row) in rows.iter().enumerate() {
            let Operation::DirectCall {
                callee,
                receiver: None,
                arguments,
            } = &row.operation
            else {
                continue;
            };
            let expected = expected_targets
                .next()
                .expect("one planned call at this site");
            let target = module.function(*callee).unwrap();
            let definition = unit.sources().slice(target.origin.span()).unwrap();
            assert!(definition.starts_with(&format!("fun {expected}(")));
            assert_eq!(row.results.len(), usize::from(*expected == "other"));
            let span = row.origin.span();
            assert_eq!(
                unit.sources().slice(span).unwrap(),
                if *expected == "decorated" {
                    [
                        "decorated(node, 9)",
                        "decorated(node, marker = 9)",
                        "decorated(marker = 9, node = node)",
                    ]
                    .into_iter()
                    .find(|call| source.contains(call))
                    .expect("actual tested spelling")
                    .to_owned()
                } else {
                    format!("{expected}(node)")
                }
            );
            assert!(prior_source_end.is_none_or(|previous| previous <= span.start()));
            prior_source_end = Some(span.end());
            let mut literal_at = None;
            let loan = match arguments.as_slice() {
                [EntityId::Loan(loan)] if *expected != "decorated" => loan,
                [EntityId::Loan(loan), value @ EntityId::Value(_)] if *expected == "decorated" => {
                    let prefix = &rows[..at];
                    let (index, literal) = prefix
                        .iter()
                        .enumerate()
                        .find(|(_, row)| row.results.as_slice() == [*value])
                        .expect("actual scalar argument producer");
                    literal_at = Some(index);
                    assert_eq!(
                        literal.operation,
                        Operation::Constant(ScalarConstant::Integer(9))
                    );
                    assert_eq!(unit.sources().slice(literal.origin.span()).unwrap(), "9");
                    loan
                }
                _ => panic!("actual Shared / Value call ABI: {arguments:?}"),
            };
            assert!(checked.insert(*loan));
            let unique = |predicate: &dyn Fn(&crate::ssa::model::Instruction) -> bool| {
                let matches = rows
                    .iter()
                    .enumerate()
                    .filter(|(_, row)| predicate(row))
                    .collect::<Vec<_>>();
                let [(index, row)] = matches.as_slice() else {
                    panic!("one source-qualified action");
                };
                (*index, **row)
            };
            let (begin_at, begin) =
                unique(&|row| row.results.as_slice() == [EntityId::Loan(*loan)]);
            let Operation::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            } = begin.operation
            else {
                panic!("each call creates a distinct Shared loan");
            };
            let (root_at, root) = unique(&|row| row.results.as_slice() == [EntityId::Place(place)]);
            assert_eq!(root.operation, Operation::RootPlace { owner: *owner });
            let (end_at, _) = unique(&|row| row.operation == Operation::BorrowEnd { loan: *loan });
            assert!(root_at < begin_at && begin_at < at && at < end_at);
            if let Some(literal_at) = literal_at {
                let reverse = unit
                    .sources()
                    .slice(span)
                    .unwrap()
                    .starts_with("decorated(marker");
                assert_eq!(
                    literal_at < begin_at,
                    reverse,
                    "actual lexical argument order"
                );
            }
            assert!(prior_end.is_none_or(|previous| previous < begin_at));
            prior_end = Some(end_at);
        }
        assert_eq!(checked.len(), targets.len());
        assert!(expected_targets.next().is_none());
        let drops = rows
            .iter()
            .enumerate()
            .filter(|(_, row)| matches!(row.operation, Operation::Drop { .. }))
            .collect::<Vec<_>>();
        let [(drop_at, drop)] = drops.as_slice() else {
            panic!("exactly one owner retirement");
        };
        assert_eq!(drop.operation, Operation::Drop { owner: *owner });
        assert!(prior_end.unwrap() < *drop_at);
        crate::ssa::verify::verify_program(&program).unwrap();
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        assert_success(&run_counted_allocations_in_order(&llvm, &[0]), stdout);
    }
}

#[test]
fn ordinary_named_class_short_borrow_then_move_preserves_the_same_actual_owner() {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
        },
        ssa::model::{EntityId, LoanKind, Operation},
    };
    use lang_frontend::name_resolution::SymbolKind;

    let source = r#"class Node(val n: Int)
fun inspect(n: Node): Unit { if (n.n == 7) { println("seen") } }
fun sink(own n: Node): Unit {}
fun f(own n: Node): Unit { inspect(n); sink(n) }
fun main(): Unit { val node = Node(7); f(node); println("after") }"#;
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("named-class-borrow-then-move.ko", source)
        } else {
            UnitSource::analyze("named-class-borrow-then-move.ko", source)
        }
        .unwrap();
        let main = unit.declaration("main", SymbolKind::Function);
        let (lowered, routes) = crate::ssa::refine::observe_routing(|| unit.lower_entry(main));
        let (program, entry) = lowered.unwrap();
        let module = program.module(entry.module()).unwrap();
        let function = |part: &str| {
            module
                .functions
                .iter()
                .find(|f| f.name.contains(part))
                .unwrap()
        };
        let f = function(".f.d");
        let inspect = function(".inspect.d");
        let sink = function(".sink.d");
        assert!(routes.contains(&f.name), "{routes:?}");
        let [block] = f.blocks.as_slice() else {
            panic!("straight-line source");
        };
        let [EntityId::Value(owner)] = block.parameters.as_slice() else {
            panic!("real caller owner");
        };
        let ops = block
            .instructions
            .iter()
            .map(|&id| f.instruction(id).unwrap())
            .collect::<Vec<_>>();
        let [root, begin, read, end, transfer] = ops.as_slice() else {
            panic!("exact borrow/retire/transfer operations {ops:?}");
        };
        assert_eq!(root.operation, Operation::RootPlace { owner: *owner });
        let [EntityId::Place(place)] = root.results.as_slice() else {
            panic!("physical owner place");
        };
        assert_eq!(
            begin.operation,
            Operation::BorrowBegin {
                place: *place,
                kind: LoanKind::Shared
            }
        );
        let [loan @ EntityId::Loan(loan_id)] = begin.results.as_slice() else {
            panic!("real shared loan");
        };
        assert!(
            matches!(&read.operation, Operation::DirectCall { callee, receiver: None, arguments }
            if *callee == inspect.id && arguments.as_slice() == [*loan])
        );
        assert_eq!(end.operation, Operation::BorrowEnd { loan: *loan_id });
        assert!(
            matches!(&transfer.operation, Operation::DirectCall { callee, receiver: None, arguments }
            if *callee == sink.id && arguments.as_slice() == [EntityId::Value(*owner)])
        );
        let [sink_block] = sink.blocks.as_slice() else {
            panic!("straight-line owning sink");
        };
        let [EntityId::Value(received)] = sink_block.parameters.as_slice() else {
            panic!("owning ABI input");
        };
        let [sink_drop] = sink_block.instructions.as_slice() else {
            panic!("one retirement by the owning sink");
        };
        assert_eq!(
            sink.instruction(*sink_drop).unwrap().operation,
            Operation::Drop { owner: *received }
        );
        crate::ssa::verify::verify_program(&program).unwrap();
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        if !rooted {
            assert_success(
                &run_counted_allocations_in_order(&llvm, &[0]),
                b"seen\nafter\n",
            );
        }
    }

    // The independently checked middle call may have observable effects.
    // Both variants must retain ordering and deliver the original owner once.
    let literal = source.replace(
        "inspect(n); sink(n)",
        "inspect(n); println(\"between\"); sink(n)",
    );
    let nullary = format!(
        "fun checkpoint(): Unit {{ println(\"between\") }}\n{}",
        source.replace("inspect(n); sink(n)", "inspect(n); checkpoint(); sink(n)")
    );
    for source in [&literal, &nullary] {
        let unit = UnitSource::analyze("named-class-borrow-middle.ko", source).unwrap();
        let main = unit.declaration("main", SymbolKind::Function);
        let (lowered, routes) = crate::ssa::refine::observe_routing(|| unit.lower_entry(main));
        let (program, entry) = lowered.expect("independent middle call on ordinary route");
        let f_span = unit.declaration_span(unit.declaration("f", SymbolKind::Function));
        let module = program.module(entry.module()).unwrap();
        let [f] = module
            .functions
            .iter()
            .filter(|f| f.origin == crate::ssa::model::Origin::Source(f_span))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one emitted f");
        };
        assert!(routes.contains(&f.name), "{routes:?}");
        crate::ssa::verify::verify_program(&program).unwrap();
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        assert_success(
            &run_counted_allocations_in_order(&llvm, &[0]),
            b"seen\nbetween\nafter\n",
        );
    }

    // An intervening call that borrows the same owner is not independent.
    // This exact pair uses separate verified short loans before the Move.
    let read_owner = source.replace("inspect(n); sink(n)", "inspect(n); inspect(n); sink(n)");
    let (result, routed) = route(read_owner.split("fun main").next().unwrap());
    assert!(
        routed,
        "two independently closed loans then the same owner Move"
    );
    crate::ssa::verify::verify_program(&result.expect("legal Compatibility neighbor")).unwrap();
}

#[test]
fn ordinary_named_class_ends_short_borrow_then_returns_the_actual_owning_call_result() {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
        },
        ssa::model::{EntityId, LoanKind, Operation, TerminatorKind},
    };
    use lang_frontend::name_resolution::SymbolKind;

    let source = r#"class Node(val n: Int)
fun inspect(n: Node): Unit { if (n.n == 7) { println("seen") } }
fun through(own n: Node): Node = n
fun f(own n: Node): Node { inspect(n); return through(n) }
fun main(): Unit { val node = Node(7); val kept = f(node); if (kept.n == 7) { println("kept") } }"#;
    for fresh in [false, true] {
        let tested = if fresh {
            // The owning ABI may return a newly allocated object; do not infer
            // identity with the input from its matching static class.
            source
                .replace(
                    "fun through(own n: Node): Node = n",
                    "fun through(own n: Node): Node = Node(n.n + 1)",
                )
                .replace("if (kept.n == 7)", "if (kept.n == 8)")
        } else {
            source.to_owned()
        };
        for rooted in [false, true] {
            let unit = if rooted {
                UnitSource::analyze_rooted("named-class-borrow-return.ko", &tested)
            } else {
                UnitSource::analyze("named-class-borrow-return.ko", &tested)
            }
            .unwrap();
            let main = unit.declaration("main", SymbolKind::Function);
            let (lowered, routes) = crate::ssa::refine::observe_routing(|| unit.lower_entry(main));
            let (program, entry) = lowered.unwrap();
            let module = program.module(entry.module()).unwrap();
            let function = |part: &str| {
                module
                    .functions
                    .iter()
                    .find(|f| f.name.contains(part))
                    .unwrap()
            };
            let f = function(".f.d");
            let inspect = function(".inspect.d");
            let through = function(".through.d");
            assert!(routes.contains(&f.name), "{routes:?}");
            let [block] = f.blocks.as_slice() else {
                panic!("straight-line own-return");
            };
            let [EntityId::Value(owner)] = block.parameters.as_slice() else {
                panic!("real caller owner");
            };
            let ops = block
                .instructions
                .iter()
                .map(|&id| f.instruction(id).unwrap())
                .collect::<Vec<_>>();
            let [root, begin, read, end, transfer] = ops.as_slice() else {
                panic!("exact borrow/retire/transfer operations {ops:?}");
            };
            assert_eq!(root.operation, Operation::RootPlace { owner: *owner });
            let [EntityId::Place(place)] = root.results.as_slice() else {
                panic!("physical owner place");
            };
            assert_eq!(
                begin.operation,
                Operation::BorrowBegin {
                    place: *place,
                    kind: LoanKind::Shared
                }
            );
            let [loan @ EntityId::Loan(loan_id)] = begin.results.as_slice() else {
                panic!("real shared loan");
            };
            assert!(
                matches!(&read.operation, Operation::DirectCall { callee, receiver: None, arguments }
            if *callee == inspect.id && arguments.as_slice() == [*loan])
            );
            assert_eq!(end.operation, Operation::BorrowEnd { loan: *loan_id });
            assert!(
                matches!(&transfer.operation, Operation::DirectCall { callee, receiver: None, arguments }
            if *callee == through.id && arguments.as_slice() == [EntityId::Value(*owner)])
            );
            let [EntityId::Value(result)] = transfer.results.as_slice() else {
                panic!("owning call result, not the moved caller slot");
            };
            assert_ne!(owner, result);
            assert!(matches!(&block.terminator.as_ref().unwrap().kind,
            TerminatorKind::Return { values } if values.as_slice() == [*result]));
            crate::ssa::verify::verify_program(&program).unwrap();
            let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
            if !rooted {
                let frees: &[usize] = if fresh { &[0, 1] } else { &[0] };
                assert_success(
                    &run_counted_allocations_in_order(&llvm, frees),
                    b"seen\nkept\n",
                );
            }
        }
    }

    let extra = source.replace(
        "inspect(n); return",
        "inspect(n); println(\"between\"); return",
    );
    let (result, routed) = route(extra.split("fun main").next().unwrap());
    assert!(
        routed,
        "the exact literal effect and actual owned return now use Refine"
    );
    crate::ssa::verify::verify_program(&result.expect("legal Compatibility neighbor")).unwrap();
}

#[test]
fn ordinary_two_owned_class_arguments_keep_lexical_moves_and_formal_abi_separate() {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
        },
        ssa::model::{EntityId, Operation},
    };
    use lang_frontend::{
        name_resolution::SymbolKind, ownership_checking::UnitValueDeliveryKind,
        type_checking::UnitExpressionId,
    };
    let source = r#"class A(val n: Int)
class B(val n: Int)
fun sink(own left: A, own right: B): Unit {
    if (left.n == 7) { println("left") }
    if (right.n == 9) { println("right") }
}
fun f(own a: A, own b: B): Unit { sink(right = b, left = a) }
fun main(): Unit { val a = A(7); val b = B(9); f(a, b); println("after") }"#;
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("two-owning-args.ko", source)
        } else {
            UnitSource::analyze("two-owning-args.ko", source)
        }
        .unwrap();
        let span = unit.declaration_span(unit.declaration("f", SymbolKind::Function));
        let forwards: Vec<_> = unit
            .ownership()
            .value_deliveries()
            .iter()
            .filter(|row| {
                row.span().source_id() == span.source_id()
                    && row.span().start() >= span.start()
                    && row.span().end() <= span.end()
            })
            .collect();
        let [first, second] = forwards.as_slice() else {
            panic!("two source-qualified move rows and no duplicates");
        };
        let call = first.call();
        assert_eq!(second.call(), call);
        let source_call = unit
            .parsed()
            .ast()
            .expressions()
            .get(call.expression())
            .unwrap();
        let lang_frontend::parser::Expression::Call { arguments, .. } = source_call.payload()
        else {
            panic!("actual call expression");
        };
        assert_eq!(
            [first.argument(), second.argument()],
            [
                UnitExpressionId::new(call.source_unit(), arguments[0].value),
                UnitExpressionId::new(call.source_unit(), arguments[1].value)
            ]
        );
        assert_eq!(
            [first.kind(), second.kind()],
            [UnitValueDeliveryKind::Move; 2]
        );
        let mapped = unit.types().call(call).unwrap();
        let formal_slots = [0, 1].map(|lexical| {
            mapped
                .arguments()
                .iter()
                .find(|arg| arg.argument_index() == lexical)
                .unwrap()
                .parameter_index()
        });
        assert_eq!(formal_slots, [1, 0]);
        let actual_sources = [first, second].map(|row| unit.sources().slice(row.span()).unwrap());
        assert_eq!(actual_sources, ["b", "a"]);

        let main = unit.declaration("main", SymbolKind::Function);
        let (lowered, routes) = crate::ssa::refine::observe_routing(|| unit.lower_entry(main));
        let (program, entry) = lowered.unwrap();
        let module = program.module(entry.module()).unwrap();
        let f = module
            .functions
            .iter()
            .find(|f| f.origin.span() == span)
            .unwrap();
        let sink = module
            .functions
            .iter()
            .find(|f| f.name.contains(".sink.d"))
            .unwrap();
        assert!(routes.contains(&f.name), "{routes:?}");
        let [block] = f.blocks.as_slice() else {
            panic!("straight-line forwarding");
        };
        let [left @ EntityId::Value(_), right @ EntityId::Value(_)] = block.parameters.as_slice()
        else {
            panic!("two actual Value ABI owners");
        };
        let [inst] = block.instructions.as_slice() else {
            panic!("no local owners dropped");
        };
        assert_eq!(
            f.instruction(*inst).unwrap().operation,
            Operation::DirectCall {
                callee: sink.id,
                receiver: None,
                arguments: vec![*left, *right]
            }
        );
        crate::ssa::verify::verify_program(&program).unwrap();
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        assert_success(
            &run_counted_allocations_in_order(&llvm, &[0, 1]),
            b"left\nright\nafter\n",
        );
    }

    let extra = source.replace(
        "sink(right = b, left = a)",
        "println(\"prefix\"); sink(right = b, left = a)",
    );
    let (lowered, refined) = route(extra.split("fun main").next().unwrap());
    assert!(
        refined,
        "the exact literal prefix preserves the closed forwarding contract"
    );
    crate::ssa::verify::verify_program(&lowered.expect("legal Compatibility neighbor")).unwrap();
}

#[test]
fn ordinary_three_owned_class_arguments_normalize_lexical_moves_and_formal_abi() {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
        },
        ssa::model::{EntityId, Operation},
    };
    use lang_frontend::{
        name_resolution::SymbolKind, ownership_checking::UnitValueDeliveryKind,
        type_checking::UnitExpressionId,
    };
    let source = r#"class A(val n: Int)
class B(val n: Int)
class C(val n: Int)
fun sink(own left: A, own middle: B, own right: C): Unit {
    if (left.n == 7) { println("left") }
    if (middle.n == 8) { println("middle") }
    if (right.n == 9) { println("right") }
}
fun f(own a: A, own b: B, own c: C): Unit { sink(right = c, left = a, middle = b) }
fun main(): Unit { val a = A(7); val b = B(8); val c = C(9); f(a, b, c); println("after") }"#;
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("three-owning-args.ko", source)
        } else {
            UnitSource::analyze("three-owning-args.ko", source)
        }
        .unwrap();
        let span = unit.declaration_span(unit.declaration("f", SymbolKind::Function));
        let moves: Vec<_> = unit
            .ownership()
            .value_deliveries()
            .iter()
            .filter(|row| {
                row.span().source_id() == span.source_id()
                    && row.span().start() >= span.start()
                    && row.span().end() <= span.end()
            })
            .collect();
        assert_eq!(moves.len(), 3);
        let call = moves[0].call();
        let source_call = unit
            .parsed()
            .ast()
            .expressions()
            .get(call.expression())
            .unwrap();
        let lang_frontend::parser::Expression::Call { arguments, .. } = source_call.payload()
        else {
            panic!("actual call expression");
        };
        let mapped = unit.types().call(call).unwrap();
        for (ordinal, (row, actual)) in moves.iter().zip(arguments).enumerate() {
            assert_eq!(row.call(), call);
            assert_eq!(row.kind(), UnitValueDeliveryKind::Move);
            assert_eq!(
                row.argument(),
                UnitExpressionId::new(call.source_unit(), actual.value)
            );
            assert_eq!(
                unit.sources().slice(row.span()).unwrap(),
                ["c", "a", "b"][ordinal]
            );
            assert_eq!(
                mapped
                    .arguments()
                    .iter()
                    .find(|a| a.argument_index() == ordinal)
                    .unwrap()
                    .parameter_index(),
                [2, 0, 1][ordinal]
            );
        }
        let main = unit.declaration("main", SymbolKind::Function);
        let (lowered, routes) = crate::ssa::refine::observe_routing(|| unit.lower_entry(main));
        let (program, entry) = lowered.unwrap();
        let module = program.module(entry.module()).unwrap();
        let f = module
            .functions
            .iter()
            .find(|f| f.origin.span() == span)
            .unwrap();
        let sink = module
            .functions
            .iter()
            .find(|f| f.name.contains(".sink.d"))
            .unwrap();
        assert!(routes.contains(&f.name), "{routes:?}");
        let [block] = f.blocks.as_slice() else {
            panic!("straight-line forwarding");
        };
        assert!(matches!(
            block.parameters.as_slice(),
            [EntityId::Value(_), EntityId::Value(_), EntityId::Value(_)]
        ));
        let [inst] = block.instructions.as_slice() else {
            panic!("only the dispatch, no caller cleanup");
        };
        assert_eq!(
            f.instruction(*inst).unwrap().operation,
            Operation::DirectCall {
                callee: sink.id,
                receiver: None,
                arguments: block.parameters.clone()
            }
        );
        crate::ssa::verify::verify_program(&program).unwrap();
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        assert_success(
            &run_counted_allocations_in_order(&llvm, &[0, 1, 2]),
            b"left\nmiddle\nright\nafter\n",
        );
    }

    let extra = source.replace(
        "sink(right = c, left = a, middle = b)",
        "println(\"prefix\"); sink(right = c, left = a, middle = b)",
    );
    let (lowered, refined) = route(extra.split("fun main").next().unwrap());
    assert!(
        refined,
        "the exact literal prefix preserves the closed forwarding contract"
    );
    crate::ssa::verify::verify_program(&lowered.expect("legal Compatibility neighbor")).unwrap();
}
