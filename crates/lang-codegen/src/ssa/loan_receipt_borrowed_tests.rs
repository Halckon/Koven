//! A borrowed receiver caller forwards a loan, while its outer caller owns cleanup.
use crate::ssa::loan_region_ssa_tests::*;

pub(super) const SOURCE: &str =
    "class Node { fun touch(): Int = 1 }\nfun run(node: Node): Unit { node.touch() }";

#[test]
fn borrowed_receiver_refines_and_forwards_entry_loan_without_owning_release() {
    verify_borrowed_receiver(SOURCE, &[("touch", "")], true);
}

#[test]
fn borrowed_receiver_refine_anchor_forwards_entry_loan_without_owning_release() {
    let anchored = SOURCE.replace(
        "{ node.touch() }",
        "{ val anchor: Int? = null; node.touch() }",
    );
    assert_ne!(anchored, SOURCE);
    verify_borrowed_receiver(&anchored, &[("touch", "")], true);
}

#[test]
fn repeated_borrowed_receiver_refines_without_reborrowing_the_imported_loan() {
    let original = SOURCE.replace("{ node.touch() }", "{ node.touch(); node.touch() }");
    let anchored = original.replace(
        "{ node.touch();",
        "{ val anchor: Int? = null; node.touch();",
    );
    assert_ne!(original, SOURCE);
    assert_ne!(anchored, original);
    verify_borrowed_receiver(&original, &[("touch", ""), ("touch", "")], true);
    verify_borrowed_receiver(&anchored, &[("touch", ""), ("touch", "")], true);
}

#[test]
fn independently_anchored_three_shared_calls_forward_the_same_entry_loan() {
    let anchored = SOURCE.replace(
        "{ node.touch() }",
        "{ val anchor: Int? = null; node.touch(); node.touch(); node.touch() }",
    );
    assert_ne!(anchored, SOURCE);
    verify_borrowed_receiver(&anchored, &[("touch", ""); 3], true);
}

#[test]
fn repeated_borrowed_receiver_with_scalar_arguments_forwards_one_entry_loan() {
    let text = r#"class Node { fun touch(own x: Int): Int { if (x == 7) { println("first") }; if (x == 9) { println("second") }; return x } }
fun run(node: Node): Unit { node.touch(7); node.touch(9) }"#;
    verify_borrowed_receiver_with_output(
        text,
        &[("touch", "7"), ("touch", "9")],
        true,
        b"first\nsecond\n",
    );

    let three = text.replace("node.touch(9) }", "node.touch(9); node.touch(7) }");
    assert_ne!(three, text);
    verify_borrowed_receiver_with_output(
        &three,
        &[("touch", "7"), ("touch", "9"), ("touch", "7")],
        true,
        b"first\nsecond\nfirst\n",
    );
}

#[test]
fn three_unanchored_borrowed_receiver_calls_forward_one_entry_loan() {
    let triple = SOURCE.replace(
        "{ node.touch() }",
        "{ node.touch(); node.touch(); node.touch() }",
    );
    // Preserve the exact source route control before making call order observable.
    verify_borrowed_receiver(&triple, &[("touch", ""); 3], true);

    let observable = r#"class Node { fun touch(): Int { println("touch"); return 1 }; fun other(): Int { println("other"); return 2 } }
fun run(node: Node): Unit { node.touch(); node.other(); node.touch() }"#;
    verify_borrowed_receiver_with_output(
        observable,
        &[("touch", ""), ("other", ""), ("touch", "")],
        true,
        b"touch\nother\ntouch\n",
    );
}

const DISTINCT_IMPORTED_METHODS: &str = "class Node { fun touch(): Int = 1; fun other(): Int = 2 }
fun run(node: Node): Unit { node.touch(); node.other() }";

#[test]
fn distinct_shared_imported_receiver_methods_refine_without_anchor_in_both_orders() {
    verify_borrowed_receiver(
        DISTINCT_IMPORTED_METHODS,
        &[("touch", ""), ("other", "")],
        true,
    );
    let reversed = DISTINCT_IMPORTED_METHODS
        .replace("node.touch(); node.other()", "node.other(); node.touch()");
    assert_ne!(reversed, DISTINCT_IMPORTED_METHODS);
    verify_borrowed_receiver(&reversed, &[("other", ""), ("touch", "")], true);
}

#[test]
fn anchored_distinct_shared_imported_receiver_methods_keep_dispatch() {
    let anchored = DISTINCT_IMPORTED_METHODS.replace(
        "{ node.touch(); node.other() }",
        "{ val anchor: Int? = null; node.touch(); node.other() }",
    );
    assert_ne!(anchored, DISTINCT_IMPORTED_METHODS);
    verify_borrowed_receiver(&anchored, &[("touch", ""), ("other", "")], true);
}

#[test]
fn distinct_shared_imported_receiver_methods_observe_native_call_order() {
    let source = r#"class Node { fun touch(): Int { println("touch"); return 1 }; fun other(): Int { println("other"); return 2 } }
fun run(node: Node): Unit { node.touch(); node.other() }"#;
    verify_borrowed_receiver_with_output(
        source,
        &[("touch", ""), ("other", "")],
        true,
        b"touch\nother\n",
    );
    let reversed = source.replace("node.touch(); node.other()", "node.other(); node.touch()");
    assert_ne!(reversed, source);
    verify_borrowed_receiver_with_output(
        &reversed,
        &[("other", ""), ("touch", "")],
        true,
        b"other\ntouch\n",
    );
}

#[test]
fn ordinary_shared_unit_member_forwards_the_entry_loan_without_a_result_slot() {
    let source = r#"class Node { fun record(): Unit { println("record") }; fun count(): Int { println("count"); return 2 } }
fun run(node: Node): Unit { node.record(); node.count(); node.record() }"#;
    verify_borrowed_receiver_with_output(
        source,
        &[("record", ""), ("count", ""), ("record", "")],
        true,
        b"record\ncount\nrecord\n",
    );
}

fn verify_borrowed_receiver(source_text: &str, expected_calls: &[(&str, &str)], refine: bool) {
    verify_borrowed_receiver_with_output(source_text, expected_calls, refine, b"");
}

fn verify_borrowed_receiver_with_output(
    source_text: &str,
    expected_calls: &[(&str, &str)],
    refine: bool,
    expected_stdout: &[u8],
) {
    let text = format!("{source_text}\nfun entry(): Unit {{ val node = Node(); run(node) }}");
    let mut sources = SourceMap::new();
    let (source, parsed) =
        unit_lower_test_support::parsed(&mut sources, "borrowed_receiver.ko", &text);
    let (environment, types) = standard_environments();
    for input in [
        SourceUnitInput::new("root", "borrowed_receiver.ko", source, &parsed),
        SourceUnitInput::memory_document(source, &parsed),
    ] {
        let inputs = [input];
        let (names, typed, owned) =
            unit_lower_test_support::analyze(&sources, &inputs, &environment, &types);
        let entry = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|declaration| declaration.name() == "entry")
            .unwrap()
            .id();
        let ((lowered, routed), receipts) = crate::ssa::refine::receiver_receipt::observe(|| {
            crate::ssa::refine::observe_routing(|| {
                crate::ssa::unit_lower::lower_scalar_unit_with_entry(
                    &sources, &inputs, &names, &types, &typed, &owned, entry,
                )
            })
        });
        let (program, entry) = lowered.unwrap();
        let [module] = program.modules.as_slice() else {
            panic!("one module");
        };
        let outer = module.function(entry).unwrap();
        let [block] = outer.blocks.as_slice() else {
            panic!("straight-line outer caller");
        };
        let unique = |predicate: fn(&Operation) -> bool| {
            let selected = block
                .instructions
                .iter()
                .enumerate()
                .map(|(index, id)| (index, outer.instruction(*id).unwrap()))
                .filter(|(_, instruction)| predicate(&instruction.operation))
                .collect::<Vec<_>>();
            assert_eq!(selected.len(), 1, "{:?}", outer.instructions);
            selected[0]
        };
        let (allocate_at, allocate) = unique(|op| matches!(op, Operation::HeapAllocate { .. }));
        let [EntityId::Value(owner)] = allocate.results.as_slice() else {
            panic!("one allocated owner");
        };
        let (root_at, root) = unique(|op| matches!(op, Operation::RootPlace { .. }));
        assert_eq!(root.operation, Operation::RootPlace { owner: *owner });
        let [EntityId::Place(place)] = root.results.as_slice() else {
            panic!("place rooted in this owner");
        };
        let (begin_at, begin) = unique(|op| matches!(op, Operation::BorrowBegin { .. }));
        assert_eq!(
            begin.operation,
            Operation::BorrowBegin {
                place: *place,
                kind: LoanKind::Shared
            }
        );
        let [EntityId::Loan(loan)] = begin.results.as_slice() else {
            panic!("fresh outer shared loan");
        };
        let (call_at, call) = unique(|op| matches!(op, Operation::DirectCall { .. }));
        let Operation::DirectCall {
            callee,
            receiver: None,
            arguments,
        } = &call.operation
        else {
            panic!("plain call to run");
        };
        assert_eq!(arguments, &[EntityId::Loan(*loan)]);
        assert_eq!(sources.slice(call.origin.span()).unwrap(), "run(node)");
        let (end_at, end) = unique(|op| matches!(op, Operation::BorrowEnd { .. }));
        assert_eq!(end.operation, Operation::BorrowEnd { loan: *loan });
        let (drop_at, drop) = unique(|op| matches!(op, Operation::Drop { .. }));
        assert_eq!(drop.operation, Operation::Drop { owner: *owner });
        assert!(allocate_at < root_at && root_at < begin_at && begin_at < call_at);
        assert!(call_at < end_at && end_at < drop_at);

        let run = module.function(*callee).unwrap();
        assert_eq!(
            routed.contains(&run.name),
            refine,
            "borrowed caller route with source {source_text}: {routed:?}"
        );
        assert!(receipts.iter().all(|receipt| receipt.caller != *callee));
        assert_eq!(
            sources.slice(run.origin.span()).unwrap(),
            source_text.rsplit_once('\n').unwrap().1
        );
        let [run_block] = run.blocks.as_slice() else {
            panic!("straight-line borrowed caller");
        };
        let [EntityId::Loan(imported)] = run_block.parameters.as_slice() else {
            panic!("imported shared loan, not an owned argument");
        };
        assert_ne!(loan.function(), imported.function());
        assert_eq!(
            outer.entity(EntityId::Loan(*loan)).unwrap().ty,
            run.entity(EntityId::Loan(*imported)).unwrap().ty
        );
        if source_text == SOURCE {
            assert_eq!(run.instructions.len(), 1);
        }
        assert!(run.instructions.iter().all(|instruction| !matches!(
            instruction.operation,
            Operation::BorrowBegin { .. }
                | Operation::SharedReborrow { .. }
                | Operation::BorrowEnd { .. }
                | Operation::Drop { .. }
        )));
        assert_eq!(
            run.instructions
                .iter()
                .filter(|instruction| matches!(
                    instruction.operation,
                    Operation::DirectCall { receiver: None, .. }
                ))
                .count(),
            expected_calls
                .iter()
                .filter(|(_, argument)| argument.ends_with("()"))
                .count(),
            "one direct scalar producer per expected operand, and no extra calls"
        );
        let forwards = run_block
            .instructions
            .iter()
            .enumerate()
            .map(|(index, id)| (index, run.instruction(*id).unwrap()))
            .filter(|(_, instruction)| {
                matches!(
                    instruction.operation,
                    Operation::DirectCall {
                        receiver: Some(_),
                        ..
                    }
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            forwards.len(),
            expected_calls.len(),
            "exact forwarding call count"
        );
        let mut previous = None;
        for ((call_index, forward), (name, expected)) in
            forwards.into_iter().zip(expected_calls.iter().copied())
        {
            let Operation::DirectCall {
                callee: method,
                receiver,
                arguments,
            } = &forward.operation
            else {
                panic!("forwarding member call");
            };
            assert_eq!(*receiver, Some(EntityId::Loan(*imported)));
            if expected.is_empty() {
                assert!(arguments.is_empty());
            } else {
                let [argument @ EntityId::Value(_)] = arguments.as_slice() else {
                    panic!("one actual scalar argument entity");
                };
                let (definition_index, definition) = run_block
                    .instructions
                    .iter()
                    .enumerate()
                    .map(|(index, id)| (index, run.instruction(*id).unwrap()))
                    .find(|(_, instruction)| instruction.results.as_slice() == [*argument])
                    .expect("actual call operand definition");
                assert!(definition_index < call_index);
                let value = expected
                    .split_once(" = ")
                    .map_or(expected, |(_, value)| value);
                if let Some(producer) = value.strip_suffix("()") {
                    let Operation::DirectCall {
                        callee,
                        receiver: None,
                        arguments,
                    } = &definition.operation
                    else {
                        panic!("actual argument must come from the direct scalar producer");
                    };
                    assert!(arguments.is_empty());
                    assert_eq!(sources.slice(definition.origin.span()).unwrap(), value);
                    assert!(
                        sources
                            .slice(module.function(*callee).unwrap().origin.span())
                            .unwrap()
                            .starts_with(&format!("fun {producer}("))
                    );
                    if let Some((_, _, prior_end)) = previous {
                        assert!(prior_end <= definition.origin.span().start());
                    }
                } else {
                    assert_eq!(
                        definition.operation,
                        Operation::Constant(ScalarConstant::Integer(value.parse().unwrap()))
                    );
                }
            }
            let span = forward.origin.span();
            assert_eq!(
                sources.slice(span).unwrap(),
                format!("node.{name}({expected})")
            );
            if let Some((prior_method, prior_name, prior_end)) = previous {
                assert_eq!(*method == prior_method, name == prior_name);
                assert!(prior_end <= span.start(), "successive real call sites");
            }
            previous = Some((*method, name, span.end()));
            let method = module.function(*method).unwrap();
            if !expected.is_empty() {
                let method_entry = method.block(method.entry_block().unwrap()).unwrap();
                assert!(matches!(
                    method_entry.parameters.as_slice(),
                    [EntityId::Loan(_), EntityId::Value(_)]
                ));
            }
            let source_name = format!("fun {name}(");
            let definition = sources.slice(method.origin.span()).unwrap();
            if definition.contains("): Unit {") {
                assert!(
                    method.return_types.is_empty(),
                    "Unit target has no result ABI"
                );
                assert!(forward.results.is_empty(), "Unit call transports no value");
            }
            assert!(
                sources
                    .slice(method.origin.span())
                    .unwrap()
                    .starts_with(&source_name),
                "dispatch must target the original named method {name}: {:?}",
                method.origin
            );
            for instruction in &method.instructions {
                if let Operation::Drop { owner } = instruction.operation {
                    let temporary = method.entity(EntityId::Value(owner)).unwrap().ty;
                    assert!(
                        !expected_stdout.is_empty()
                            && matches!(temporary, crate::ssa::model::EntityType::Value(ty)
                                if module.type_kind(ty) == Some(&crate::ssa::model::SsaTypeKind::StringOwner)),
                        "only the printed string temporary may be dropped by the observed method"
                    );
                }
            }
        }

        verify_program(&program).unwrap();
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        #[cfg(feature = "loan-observation-test-support")]
        {
            use lang_frontend::ownership_checking::{
                check_compilation_unit_ownership, legacy_ownership_eq, with_loan_observation,
            };
            assert!(!owned.ownership().loan_action_observations().is_empty());
            let off = with_loan_observation(false, || {
                check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed)
                    .unwrap()
                    .validate()
                    .unwrap()
            });
            assert!(legacy_ownership_eq(owned.ownership(), off.ownership()));
            assert!(off.ownership().loan_action_observations().is_empty());
            let entry_declaration = names
                .names()
                .index()
                .declarations()
                .iter()
                .find(|declaration| declaration.name() == "entry")
                .unwrap()
                .id();
            let ((off_lowered, off_routed), off_receipts) =
                crate::ssa::refine::receiver_receipt::observe(|| {
                    crate::ssa::refine::observe_routing(|| {
                        crate::ssa::unit_lower::lower_scalar_unit_with_entry(
                            &sources,
                            &inputs,
                            &names,
                            &types,
                            &typed,
                            &off,
                            entry_declaration,
                        )
                    })
                });
            let (off_program, off_entry) = off_lowered.unwrap();
            assert_eq!(
                outer.name,
                off_program.modules[0].function(off_entry).unwrap().name
            );
            assert_eq!(routed, off_routed);
            assert!(off_receipts.is_empty());
            verify_program(&off_program).unwrap();
            assert_eq!(
                crate::ssa::render_program(&program),
                crate::ssa::render_program(&off_program)
            );
            assert_eq!(
                llvm,
                crate::llvm::render_verified_program_with_entry(&off_program, off_entry).unwrap()
            );
        }

        let output =
            crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(&llvm, &[0]);
        crate::native_tests::boxed_enum_tests::assert_success(&output, expected_stdout);
    }
}

#[test]
fn imported_reader_single_scalar_argument_return_ordinary_frontier() {
    use crate::native_tests::boxed_enum_tests::{
        assert_success, run_counted_allocations, unit_source::UnitSource,
    };
    use crate::ssa::{
        model::{EntityId, Operation, TerminatorKind},
        verify::verify_program,
    };

    let text = r#"class Reader(val tag: Int) {
        fun observe(n: Int): Unit {
            if (n == 1 && this.tag == 9) { println("called") }
        }
        fun present(): Int { return this.tag }
    }
    fun run(reader: Reader, stop: Boolean): Unit {
        reader.observe(if (stop) { return } else 1)
        println("normal")
    }
    fun entry(): Unit {
        val reader = Reader(9)
        run(reader, true)
        run(reader, false)
        if (reader.present() == 9) { println("receiver live") }
    }"#;
    let unit = UnitSource::analyze("ordinary-reader-scalar-return.ko", text)
        .expect("actual default front-end products");
    unit.assert_frontend_clean();
    let owned = unit.ownership();
    eprintln!(
        "ordinary frontend receiver facts={:?} early ends={:?} normal ends={:?}",
        owned.receiver_facts(),
        owned.receiver_call_prefix_ends(),
        owned.receiver_call_return_ends(),
    );
    let (program, entry) = unit
        .lower_entry(unit.declaration(
            "entry",
            lang_frontend::name_resolution::SymbolKind::Function,
        ))
        .expect("actual default backend, no receipt override");
    verify_program(&program).expect("actual SSA");
    let module = program.module(entry.module()).unwrap();
    let run = module
        .functions
        .iter()
        .find(|f| f.name.contains("run"))
        .expect("actual run");
    let EntityId::Loan(parent) = run.blocks[0].parameters[0] else {
        panic!("expected original imported Shared receiver loan");
    };
    let children = run.instructions.iter().filter_map(|instruction| {
        if matches!(instruction.operation, Operation::SharedReborrow { source } if source == parent)
            && let [EntityId::Loan(child)] = instruction.results.as_slice()
        {
            Some(*child)
        } else {
            None
        }
    }).collect::<Vec<_>>();
    let dispatches = run
        .instructions
        .iter()
        .filter(|inst| {
            matches!(inst.operation, Operation::DirectCall { callee, .. }
            if module.function(callee).unwrap().name.contains("observe"))
        })
        .collect::<Vec<_>>();
    eprintln!(
        "ordinary SSA parent={parent:?} children={children:?} actual method calls={dispatches:?}"
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let output = run_counted_allocations(&llvm, 1);
    assert_success(&output, b"called\nnormal\nreceiver live\n");

    let [child] = children.as_slice() else {
        panic!("no unique genuine child, even if dispatch behavior is correct");
    };
    let [dispatch] = dispatches.as_slice() else {
        panic!("only normal path dispatches the method");
    };
    let split = &run.blocks[0];
    let Some(TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    }) = split.terminator.as_ref().map(|term| &term.kind)
    else {
        panic!("true and false actual front-end edges: {run:?}");
    };
    for (mut edge, normal) in [(when_true, false), (when_false, true)] {
        let mut child = EntityId::Loan(*child);
        let mut parent = EntityId::Loan(parent);
        let mut child_ends = 0;
        let mut calls = 0;
        let mut returned = false;
        for _ in 0..run.blocks.len() {
            let block = run.block(edge.target).unwrap();
            let forward = |from| {
                let mut columns =
                    edge.arguments.iter().zip(&block.parameters).filter_map(
                        |(argument, parameter)| (*argument == from).then_some(*parameter),
                    );
                let slot = columns.next();
                assert!(columns.next().is_none(), "no duplicated authority");
                slot
            };
            if let Some(slot) = forward(parent) {
                parent = slot;
            }
            if let Some(slot) = forward(child) {
                child = slot;
            }
            assert_ne!(parent, child);
            for id in &block.instructions {
                let inst = run
                    .instructions
                    .iter()
                    .find(|instruction| instruction.id == *id)
                    .unwrap();
                if inst.id == dispatch.id {
                    assert_eq!(child_ends, 0, "normal dispatch precedes child retirement");
                    assert!(matches!(inst.operation,
                        Operation::DirectCall { receiver: Some(entity), .. } if entity == child));
                    calls += 1;
                }
                if let Operation::BorrowEnd { loan } = inst.operation {
                    assert_ne!(EntityId::Loan(loan), parent, "never end caller's authority");
                    child_ends += usize::from(EntityId::Loan(loan) == child);
                }
            }
            match block.terminator.as_ref().map(|term| &term.kind) {
                Some(TerminatorKind::Branch(next)) => edge = next,
                Some(TerminatorKind::Return { .. }) => {
                    returned = true;
                    break;
                }
                _ => panic!("unexpected branch within a bounded exit: {run:?}"),
            }
        }
        assert!(
            returned && child_ends == 1 && calls == usize::from(normal),
            "normal={normal}, actual child ends={child_ends}, dispatches={calls}: {run:?}"
        );
    }
}

#[test]
fn ordinary_backend_consumes_same_normal_member_joint_retirement() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    use crate::ssa::{
        model::{EntityId, Operation},
        verify::verify_program,
    };
    use lang_frontend::name_resolution::SymbolKind;
    let text = r#"class Reader(val tag: Int) {
        fun observe(xs: List<Int>): Unit {
            if (xs.size == 2 && this.tag == 9) { println("observed") }
        }
        fun present(): Int = this.tag
    }
    fun id(input: List<Int>): borrow List<Int> from input = input
    fun consume(own data: List<Int>): Unit {}
    fun run(reader: Reader): Unit {
        val xs = listOf(7, 9)
        reader.observe(id(xs))
        consume(xs)
    }
    fun entry(): Unit {
        val reader = Reader(9)
        run(reader)
        if (reader.present() == 9) { println("reader live") }
    }"#;
    let unit = UnitSource::analyze("normal-reader-member.ko", text)
        .expect("default source-authenticated admission produces actual owned Unit");
    let [transaction] = unit.ownership().borrow_call_transports() else {
        panic!("one actual normal consumer transaction");
    };
    let receiver = transaction
        .member_receiver()
        .expect("actual receiver in the same sealed row");
    assert_eq!(transaction.ended_loans()[0].call(), receiver.call());
    let (program, entry) = unit
        .lower_entry(unit.declaration("entry", SymbolKind::Function))
        .expect("default ordinary backend consumes actual sealed joint row");
    verify_program(&program).expect("actual verified SSA");
    let module = program.module(entry.module()).unwrap();
    let run = module
        .functions
        .iter()
        .find(|f| f.name.contains("run"))
        .unwrap();
    let EntityId::Loan(parent) = run.blocks[0].parameters[0] else {
        panic!("actual original Reader formal");
    };
    let receiver_child = run
        .instructions
        .iter()
        .find_map(|inst| {
            if matches!(inst.operation, Operation::SharedReborrow { source } if source == parent)
                && let [EntityId::Loan(child)] = inst.results.as_slice()
            {
                Some(*child)
            } else {
                None
            }
        })
        .expect("actual SharedReborrow child");
    assert!(!run.instructions.iter().any(|inst| matches!(inst.operation,
        Operation::BorrowEnd { loan } if loan == parent
    )));
    let (list_child, upstream) = run
        .instructions
        .iter()
        .find_map(|inst| {
            if let Operation::BorrowCall { source, .. } = inst.operation
                && let [EntityId::Loan(child)] = inst.results.as_slice()
            {
                Some((*child, source))
            } else {
                None
            }
        })
        .expect("actual List BorrowCall result and backing loan");
    let relevant: Vec<_> = run
        .instructions
        .iter()
        .filter_map(|inst| match &inst.operation {
            Operation::DirectCall {
                callee,
                receiver,
                arguments,
            } if module.function(*callee).unwrap().name.contains("observe") => {
                assert_eq!(*receiver, Some(EntityId::Loan(receiver_child)));
                assert_eq!(arguments.as_slice(), &[EntityId::Loan(list_child)]);
                Some("observe")
            }
            Operation::BorrowEnd { loan } if *loan == list_child => Some("child"),
            Operation::BorrowEnd { loan } if *loan == upstream => Some("upstream"),
            Operation::BorrowEnd { loan } if *loan == receiver_child => Some("receiver"),
            Operation::DirectCall { callee, .. }
                if module.function(*callee).unwrap().name.contains("consume") =>
            {
                Some("move")
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        relevant,
        ["observe", "child", "upstream", "receiver", "move"]
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let output = crate::native_tests::boxed_enum_tests::run_counted_allocations(&llvm, 2);
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"observed\nreader live\n");

    let extra = text
        .replace(
            "fun observe(xs: List<Int>)",
            "fun observe(xs: List<Int>, extra: Int)",
        )
        .replace("reader.observe(id(xs))", "reader.observe(id(xs), 1)");
    let rejected = UnitSource::analyze("normal-reader-extra-operand.ko", &extra)
        .err()
        .expect("other call shapes do not enter the normal-only route");
    assert!(rejected.report.diagnostics.iter().any(|(_, diagnostic)| {
        diagnostic.code().to_string() == "L0164"
            && rejected.sources.slice(diagnostic.primary_span()) == Ok("id(xs)")
    }));
}

#[path = "loan_receipt_borrowed_tests/member_argument_return.rs"]
mod member_argument_return;

#[path = "loan_receipt_borrowed_tests/cross_source_methods.rs"]
mod cross_source_methods;

#[path = "loan_receipt_borrowed_tests/entry_scalar_frontier.rs"]
mod entry_scalar_frontier;

#[path = "loan_receipt_borrowed_tests/imported_value_argument.rs"]
mod imported_value_argument;

#[path = "loan_receipt_borrowed_tests/two_imported_roots.rs"]
mod two_imported_roots;

#[path = "loan_receipt_borrowed_tests/reversed_named_operands.rs"]
mod reversed_named_operands;

#[path = "loan_receipt_borrowed_tests/mapped_operand_cleanup.rs"]
mod mapped_operand_cleanup;
