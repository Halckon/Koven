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
fn repeated_borrowed_receiver_with_scalar_arguments_keeps_the_current_route() {
    let text = "class Node { fun touch(own x: Int): Int = x }\nfun run(node: Node): Unit { node.touch(7); node.touch(9) }";
    let expected = &[("touch", "7"), ("touch", "9")];
    verify_borrowed_receiver(text, expected, false);
    let anchored = text.replace(
        "{ node.touch(7);",
        "{ val anchor: Int? = null; node.touch(7);",
    );
    assert_ne!(anchored, text);
    verify_borrowed_receiver(&anchored, expected, true);
}

#[test]
fn three_unanchored_borrowed_receiver_calls_keep_compatibility() {
    let triple = SOURCE.replace(
        "{ node.touch() }",
        "{ node.touch(); node.touch(); node.touch() }",
    );
    verify_borrowed_receiver(&triple, &[("touch", ""); 3], false);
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
            source_text.split_once('\n').unwrap().1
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
        let forwards = run_block
            .instructions
            .iter()
            .enumerate()
            .map(|(index, id)| (index, run.instruction(*id).unwrap()))
            .filter(|(_, instruction)| {
                matches!(instruction.operation, Operation::DirectCall { .. })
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
                assert_eq!(
                    definition.operation,
                    Operation::Constant(ScalarConstant::Integer(expected.parse().unwrap()))
                );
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

#[test]
fn ordinary_backend_consumes_member_argument_return_joint_receipt() {
    check_member_argument_return_joint_receipt(false);
}

#[test]
fn ordinary_member_argument_return_retires_borrowed_scalar_only_on_continuation() {
    check_member_argument_return_joint_receipt(true);
}

fn check_member_argument_return_joint_receipt(shared_scalar: bool) {
    use crate::native_tests::boxed_enum_tests::{
        assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
    };
    use crate::ssa::{
        model::{EntityId, Operation, TerminatorKind},
        verify::verify_program,
    };
    use lang_frontend::name_resolution::SymbolKind;

    let text = r#"class Reader(val tag: Int) {
        fun observe(items: List<Int>, own n: Int): Unit {
            if (items.size == 2 && n == 1 && this.tag == 9) { println("observed") }
        }
        fun present(): Int = this.tag
    }
    fun id(input: List<Int>): borrow List<Int> from input = input
    fun consume(own value: List<Int>): Unit { println("moved") }
    fun run(reader: Reader, stop: Boolean): Unit {
        val xs = listOf(7, 9)
        reader.observe(id(xs), if (stop) { return } else 1)
        consume(xs)
    }
    fun entry(): Unit {
        val reader = Reader(9)
        run(reader, true)
        run(reader, false)
        if (reader.present() == 9) { println("reader live") }
    }"#;
    let text = if shared_scalar {
        text.replace("own n: Int", "n: Int")
    } else {
        text.to_owned()
    };
    let unit = UnitSource::analyze("early-reader-member.ko", &text)
        .expect("ordinary analysis uses actual same normal and early products");
    let [normal] = unit.ownership().borrow_call_transports() else {
        panic!("one real normal joint row");
    };
    let [_, source] = normal.ended_loans();
    let [early] = unit.ownership().return_borrow_retirements_at(source.call()) else {
        panic!("one real early joint row");
    };
    assert_eq!(early.member_receiver(), normal.member_receiver());
    assert!(early.member_receiver().is_some());
    if shared_scalar {
        use lang_frontend::ownership_checking::{LoanKind, UnitLoanTarget};
        let scalar = normal
            .member_scalar()
            .expect("actual normal-only scalar token");
        assert_eq!(scalar.call(), early.member_receiver().unwrap().call());
        assert_eq!(scalar.argument(), early.control());
        assert_eq!(scalar.kind(), LoanKind::Shared);
        assert_eq!(scalar.target(), &UnitLoanTarget::Temporary(early.control()));
    } else {
        assert!(normal.member_scalar().is_none());
    }
    let (program, entry) = unit
        .lower_entry(unit.declaration("entry", SymbolKind::Function))
        .expect("ordinary backend consumes the same actual pair of full records");
    verify_program(&program).expect("actual verified SSA");
    let module = program.module(entry.module()).unwrap();
    let run = module
        .functions
        .iter()
        .find(|f| f.name.contains("run"))
        .unwrap();
    let split = &run.blocks[0];
    let EntityId::Loan(parent) = split.parameters[0] else {
        panic!("real imported Reader formal");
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
    let (list_child, list_root_loan) = run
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
        .expect("actual List BorrowCall and source");
    let origin = run
        .instructions
        .iter()
        .find_map(|inst| {
            if new_entity(inst, EntityId::Loan(list_root_loan))
                && let Operation::BorrowBegin { place, .. } = inst.operation
            {
                Some(place)
            } else {
                None
            }
        })
        .expect("real local List borrowed place");
    let backing = run
        .instructions
        .iter()
        .find_map(|inst| {
            if new_entity(inst, EntityId::Place(origin))
                && let Operation::RootPlace { owner } = inst.operation
            {
                Some(owner)
            } else {
                None
            }
        })
        .expect("real List root owner");
    let Some(TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    }) = split.terminator.as_ref().map(|term| &term.kind)
    else {
        panic!("real condition from the argument: {run:?}");
    };
    let scalar_loan = if shared_scalar {
        let operand = run
            .instructions
            .iter()
            .find_map(|inst| {
                if let Operation::DirectCall {
                    callee, arguments, ..
                } = &inst.operation
                    && module.function(*callee).unwrap().name.contains("observe")
                    && let [_, EntityId::Loan(scalar)] = arguments.as_slice()
                {
                    Some(*scalar)
                } else {
                    None
                }
            })
            .expect("actual second argument passed as a borrowed scalar");
        Some(operand)
    } else {
        None
    };
    for (mut edge, continuing) in [(when_true, false), (when_false, true)] {
        let mut roots = [
            EntityId::Loan(parent),
            EntityId::Loan(receiver_child),
            EntityId::Loan(list_child),
            EntityId::Loan(list_root_loan),
            EntityId::Value(backing),
        ];
        let mut events = Vec::new();
        let mut closed = false;
        for _ in 0..run.blocks.len() {
            let block = run.block(edge.target).unwrap();
            for root in &mut roots {
                let previous = *root;
                let mut same = edge
                    .arguments
                    .iter()
                    .zip(&block.parameters)
                    .filter_map(|(actual, next)| (*actual == previous).then_some(*next));
                if let Some(next) = same.next() {
                    *root = next;
                }
                assert!(same.next().is_none());
            }
            for &id in &block.instructions {
                let inst = run
                    .instructions
                    .iter()
                    .find(|instruction| instruction.id == id)
                    .unwrap();
                match &inst.operation {
                    Operation::BorrowBegin { .. }
                        if scalar_loan
                            .is_some_and(|loan| inst.results.contains(&EntityId::Loan(loan))) =>
                    {
                        events.push("scalar begin");
                    }
                    Operation::BorrowEnd { loan } => {
                        if Some(*loan) == scalar_loan {
                            events.push("scalar end");
                        }
                        let loan = EntityId::Loan(*loan);
                        assert_ne!(loan, roots[0], "never end inherited Reader");
                        if let Some(event) = [
                            (roots[1], "reader"),
                            (roots[2], "child"),
                            (roots[3], "source"),
                        ]
                        .into_iter()
                        .find_map(|(root, event)| (root == loan).then_some(event))
                        {
                            events.push(event);
                        }
                    }
                    Operation::Drop { owner } if EntityId::Value(*owner) == roots[4] => {
                        events.push("drop")
                    }
                    Operation::DirectCall {
                        callee,
                        receiver,
                        arguments,
                    } if module.function(*callee).unwrap().name.contains("observe") => {
                        assert_eq!(*receiver, Some(roots[1]));
                        assert_eq!(arguments.first().copied(), Some(roots[2]));
                        events.push("observe");
                    }
                    Operation::DirectCall {
                        callee, arguments, ..
                    } if module.function(*callee).unwrap().name.contains("consume") => {
                        assert_eq!(arguments.as_slice(), &[roots[4]]);
                        events.push("move");
                    }
                    _ => {}
                }
            }
            match block.terminator.as_ref().map(|term| &term.kind) {
                Some(TerminatorKind::Branch(next)) => edge = next,
                Some(TerminatorKind::Return { .. }) => {
                    closed = true;
                    break;
                }
                _ => panic!("bounded path does not return: {run:?}"),
            }
        }
        assert!(closed);
        if continuing && shared_scalar {
            assert_eq!(
                events,
                [
                    "scalar begin",
                    "observe",
                    "scalar end",
                    "child",
                    "source",
                    "reader",
                    "move"
                ]
            );
        } else if continuing {
            assert_eq!(events, ["observe", "child", "source", "reader", "move"]);
        } else {
            assert_eq!(events, ["child", "source", "reader", "drop"]);
        }
    }
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let output = run_counted_allocations_in_order(&llvm, &[1, 2, 0]);
    assert_success(&output, b"observed\nmoved\nreader live\n");

    if shared_scalar {
        let computed = text.replace(
            "if (stop) { return } else 1",
            "if (stop) { return } else 1 + 0",
        );
        let rejected = UnitSource::analyze("outside-member-return-scalar.ko", &computed)
            .err()
            .expect("no arbitrary value-producing branch");
        assert!(rejected.report.diagnostics.iter().any(|(_, diagnostic)| {
            diagnostic.code().to_string() == "L0164"
                && rejected.sources.slice(diagnostic.primary_span()) == Ok("id(xs)")
        }));
        return;
    }

    let extra = text
        .replace("own n: Int): Unit", "own n: Int, own extra: Int): Unit")
        .replace(
            "if (stop) { return } else 1)",
            "if (stop) { return } else 1, 2)",
        );
    let resource = text.replace(
        "class Reader(val tag: Int) {",
        r#"class Reader(val tag: Int) { deinit() { println("drop reader") }"#,
    );
    let different_source = text
        .replace(
            "fun run(reader: Reader, stop: Boolean)",
            "fun run(reader: Reader, stop: Boolean, other: List<Int>)",
        )
        .replace("reader.observe(id(xs),", "reader.observe(id(other),")
        .replace("run(reader, true)", "run(reader, true, listOf(8))")
        .replace("run(reader, false)", "run(reader, false, listOf(8))");
    for (candidate, operand) in [
        (extra, "id(xs)"),
        (resource, "id(xs)"),
        (different_source, "id(other)"),
    ] {
        let rejected = UnitSource::analyze("outside-member-return.ko", &candidate)
            .err()
            .expect("ordinary early member is not general admission");
        assert!(
            rejected.report.diagnostics.iter().any(|(_, diagnostic)| {
                diagnostic.code().to_string() == "L0164"
                    && rejected.sources.slice(diagnostic.primary_span()) == Ok(operand)
            }),
            "{:?}",
            rejected.report.diagnostics
        );
    }

    fn new_entity(instruction: &crate::ssa::model::Instruction, entity: EntityId) -> bool {
        instruction.results.contains(&entity)
    }
}

#[path = "loan_receipt_borrowed_tests/cross_source_methods.rs"]
mod cross_source_methods;

#[path = "loan_receipt_borrowed_tests/entry_scalar_frontier.rs"]
mod entry_scalar_frontier;

#[path = "loan_receipt_borrowed_tests/imported_value_argument.rs"]
mod imported_value_argument;
