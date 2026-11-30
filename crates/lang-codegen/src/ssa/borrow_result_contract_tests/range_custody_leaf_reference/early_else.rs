use super::EARLY_LIST_HANDOFF;

#[test]
fn ordinary_list_borrow_handoff_retires_on_the_else_edge() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;

    let source =
        EARLY_LIST_HANDOFF.replace("if (stop) { return } else 1", "if (stop) 1 else { return }");
    let unit = UnitSource::analyze("list-borrow-early-else.ko", &source)
        .expect("the mirrored early-return handoff passes frontend analysis");
    unit.assert_frontend_clean();
    let declaration = unit.declaration(
        "entry",
        lang_frontend::name_resolution::SymbolKind::Function,
    );
    let (program, entry) = unit.lower_entry(declaration).unwrap();
    crate::ssa::verify::verify_program(&program).unwrap();
    assert_early_handoff_ssa(&program, entry, false, OwnerInit::Construction);
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let output =
        crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(&llvm, &[0, 1]);
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"borrowed\nmoved\n");
}

#[test]
fn owned_parameter_early_handoff_releases_only_the_transferred_list() {
    assert_owned_parameter_handoff(false);
}

#[test]
fn owned_parameter_before_condition_keeps_the_original_entry_slot_on_each_edge() {
    assert_owned_parameter_handoff(true);
}

fn assert_owned_parameter_handoff(owner_first: bool) {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;

    let source = EARLY_LIST_HANDOFF
        .replace(
            "run(stop: Boolean): Unit {\n            val xs = listOf(7, 9)",
            "run(stop: Boolean, own xs: List<Int>): Unit {",
        )
        .replace(
            "run(true); run(false)",
            "val keep = listOf(1, 2, 3); run(true, listOf(7, 9)); run(false, listOf(7, 9)); if (keep.size == 3) { println(\"kept\") }; consume(keep)",
        );
    let source = if owner_first {
        source
            .replace(
                "stop: Boolean, own xs: List<Int>",
                "own xs: List<Int>, stop: Boolean",
            )
            .replace(
                "run(true, listOf(7, 9)); run(false, listOf(7, 9))",
                "run(listOf(7, 9), true); run(listOf(7, 9), false)",
            )
            .replace("if (stop) { return } else 1", "if (stop) 1 else { return }")
    } else {
        source
    };
    let unit = UnitSource::analyze("list-borrow-parameter-return.ko", &source)
        .expect("the bounded entry-owner source passes frontend analysis");
    unit.assert_frontend_clean();
    let declaration = unit.declaration(
        "entry",
        lang_frontend::name_resolution::SymbolKind::Function,
    );
    let (program, entry) = unit.lower_entry(declaration).unwrap();
    crate::ssa::verify::verify_program(&program).unwrap();
    assert_early_handoff_ssa(
        &program,
        entry,
        !owner_first,
        OwnerInit::Parameter(usize::from(!owner_first)),
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    // ID 0 is a caller-owned sibling. Only the two explicit argument owners
    // may retire within run, and the caller still uses its list afterwards.
    let output =
        crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(&llvm, &[1, 2, 0]);
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"borrowed\nmoved\nkept\n");
}

#[test]
fn factory_returned_list_is_the_exact_owner_on_both_handoff_edges() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;

    let source = format!(
        "fun fresh(): List<Int> {{ println(\"made\"); return listOf(7, 9) }}\n{}",
        EARLY_LIST_HANDOFF
            .replace("val xs = listOf(7, 9)", "val xs = fresh()")
            .replace(
                "run(true); run(false)",
                "val keep = listOf(1, 2, 3); run(true); run(false); if (keep.size == 3) { println(\"kept\") }; consume(keep)",
            ),
    );
    let unit = UnitSource::analyze("list-borrow-factory-return.ko", &source).unwrap();
    unit.assert_frontend_clean();
    let declaration = unit.declaration(
        "entry",
        lang_frontend::name_resolution::SymbolKind::Function,
    );
    let (program, entry) = unit.lower_entry(declaration).unwrap();
    crate::ssa::verify::verify_program(&program).unwrap();
    assert_early_handoff_ssa(&program, entry, true, OwnerInit::Factory);
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let output =
        crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(&llvm, &[1, 2, 0]);
    crate::native_tests::boxed_enum_tests::assert_success(
        &output,
        b"made\nmade\nborrowed\nmoved\nkept\n",
    );
}

#[test]
fn integer_return_handoff_preserves_distinct_scalar_results_and_exact_cleanup() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;

    let source = EARLY_LIST_HANDOFF
        .replace("run(stop: Boolean): Unit", "run(stop: Boolean): Int")
        .replace("if (stop) { return } else 1", "if (stop) { return 0 } else 1")
        .replace("consume(xs)\n        }", "consume(xs)\n            return 2\n        }")
        .replace(
            "run(true); run(false)",
            "val a = run(true); if (a == 0) { println(\"early 0\") }; val b = run(false); if (b == 2) { println(\"normal 2\") }",
        );
    let unit = UnitSource::analyze("list-borrow-int-return.ko", &source).unwrap();
    unit.assert_frontend_clean();
    let declaration = unit.declaration(
        "entry",
        lang_frontend::name_resolution::SymbolKind::Function,
    );
    let (program, entry) = unit.lower_entry(declaration).unwrap();
    crate::ssa::verify::verify_program(&program).unwrap();
    assert_handoff(
        &program,
        entry,
        true,
        OwnerInit::Construction,
        [Some(0), Some(2)],
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let output =
        crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(&llvm, &[0, 1]);
    crate::native_tests::boxed_enum_tests::assert_success(
        &output,
        b"early 0\nborrowed\nmoved\nnormal 2\n",
    );
}

pub(super) enum OwnerInit {
    Construction,
    Parameter(usize),
    Factory,
}

pub(super) fn assert_early_handoff_ssa(
    program: &crate::ssa::model::Program,
    entry: crate::ssa::model::FunctionId,
    exit_on_true: bool,
    owner_init: OwnerInit,
) {
    assert_handoff(program, entry, exit_on_true, owner_init, [None, None]);
}

fn assert_handoff(
    program: &crate::ssa::model::Program,
    entry: crate::ssa::model::FunctionId,
    exit_on_true: bool,
    owner_init: OwnerInit,
    returned_ints: [Option<i128>; 2],
) {
    use crate::ssa::model::{EntityId, Operation, ScalarConstant, TerminatorKind};

    let module = program.module(entry.module()).unwrap();
    let entry = module.function(entry).unwrap();
    let Operation::DirectCall { callee, .. } = entry
        .instructions
        .iter()
        .find(|instruction| matches!(instruction.operation, Operation::DirectCall { .. }))
        .unwrap()
        .operation
    else {
        unreachable!()
    };
    let run = module.function(callee).unwrap();
    let contents = run
        .instructions
        .iter()
        .find(|instruction| matches!(instruction.operation, Operation::ContainerConstruct { .. }));
    let owner = match owner_init {
        OwnerInit::Construction => contents.unwrap().results[0],
        OwnerInit::Parameter(index) => {
            assert!(
                contents.is_none(),
                "the List owner enters as an argument, not a local"
            );
            let owner = run.blocks[0].parameters[index];
            assert!(
                matches!(owner, EntityId::Value(_)),
                "entry owner is a value, not a loan"
            );
            owner
        }
        OwnerInit::Factory => {
            assert!(
                contents.is_none(),
                "the owner must not be reconstructed in the caller"
            );
            let (before_borrow, _) = run.instructions.split_at(
                run.instructions
                    .iter()
                    .position(|instruction| {
                        matches!(instruction.operation, Operation::BorrowCall { .. })
                    })
                    .unwrap(),
            );
            let [call] = before_borrow.iter().filter(|instruction|
                matches!(&instruction.operation, Operation::DirectCall { callee, arguments, receiver: None }
                    if arguments.is_empty() && module.function(*callee).unwrap().name.contains("fresh"))
            ).collect::<Vec<_>>()[..] else {
                panic!("exactly one prior factory call");
            };
            let [owner @ EntityId::Value(_)] = call.results.as_slice() else {
                panic!("one owned value returned by the actual factory");
            };
            *owner
        }
    };
    let (source, result) = run
        .instructions
        .iter()
        .find_map(|instruction| {
            let Operation::BorrowCall { source, .. } = instruction.operation else {
                return None;
            };
            Some((EntityId::Loan(source), instruction.results[0]))
        })
        .unwrap();
    let (mut early, mut normal) = run
        .blocks
        .iter()
        .find_map(|block| {
            let TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } = &block.terminator.as_ref()?.kind
            else {
                return None;
            };
            Some((when_true, when_false))
        })
        .unwrap();
    if !exit_on_true {
        std::mem::swap(&mut early, &mut normal);
    }
    for (index, (edge, expected)) in [
        (early, &["end result", "end source", "drop owner"][..]),
        (
            normal,
            &[
                "observe",
                "end scalar",
                "end result",
                "end source",
                "consume",
            ][..],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let block = run.block(edge.target).unwrap();
        let [owner, source, result] = [owner, source, result].map(|entity| {
            let column = edge
                .arguments
                .iter()
                .position(|&arg| arg == entity)
                .unwrap();
            block.parameters[column]
        });
        let mut actual = Vec::new();
        let mut scalar_argument = None;
        for &instruction in &block.instructions {
            match &run.instruction(instruction).unwrap().operation {
                Operation::BorrowEnd { loan } if EntityId::Loan(*loan) == result => {
                    actual.push("end result")
                }
                Operation::BorrowEnd { loan } if EntityId::Loan(*loan) == source => {
                    actual.push("end source")
                }
                Operation::BorrowEnd { loan } if Some(EntityId::Loan(*loan)) == scalar_argument => {
                    actual.push("end scalar")
                }
                Operation::Drop { owner: dropped } if EntityId::Value(*dropped) == owner => {
                    actual.push("drop owner")
                }
                Operation::DirectCall {
                    callee, arguments, ..
                } => {
                    let name = &module.function(*callee).unwrap().name;
                    if name.contains("observe")
                        && let [received, scalar @ EntityId::Loan(_)] = arguments.as_slice()
                        && *received == result
                    {
                        assert!(scalar_argument.replace(*scalar).is_none());
                        assert_ne!(*scalar, source);
                        assert_ne!(*scalar, result);
                        actual.push("observe");
                    } else if name.contains("consume") && arguments == &[owner] {
                        actual.push("consume");
                    } else {
                        panic!("unexpected call on handoff path: {name} {arguments:?}");
                    }
                }
                Operation::BorrowEnd { .. } | Operation::Drop { .. } => {
                    panic!("unexpected loan or owner on handoff path")
                }
                _ => {}
            }
        }
        let TerminatorKind::Return { values } = &block.terminator.as_ref().unwrap().kind else {
            panic!("both edges must reach Return");
        };
        if let Some(expected_value) = returned_ints[index] {
            let [returned] = values.as_slice() else {
                panic!("one actual Int SSA value must be returned");
            };
            let definition = block
                .instructions
                .iter()
                .position(|&id| {
                    let instruction = run.instruction(id).unwrap();
                    instruction.results.as_slice() == [EntityId::Value(*returned)]
                        && instruction.operation
                            == Operation::Constant(ScalarConstant::Integer(expected_value))
                })
                .expect("exact branch result is materialized on its own edge");
            if index == 0 {
                let cleanup = block
                    .instructions
                    .iter()
                    .position(|&id| {
                        matches!(
                            run.instruction(id).unwrap().operation,
                            Operation::BorrowEnd { .. }
                        )
                    })
                    .unwrap();
                assert!(
                    definition < cleanup,
                    "early result must be evaluated before the cleanup chain"
                );
            }
        } else {
            assert!(values.is_empty());
        }
        assert_eq!(actual, expected);
    }
}

#[test]
fn early_handoff_normal_operand_reads_its_actual_integer_parameter() {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
        },
        ssa::model::{EntityId, Operation, PlaceAccess},
    };
    use lang_frontend::name_resolution::SymbolKind;

    let source = EARLY_LIST_HANDOFF
        .replace("run(stop: Boolean): Unit", "run(stop: Boolean, count: Int): Unit")
        .replace("if (stop) { return } else 1", "if (stop) { return } else count")
        .replace("if (xs.size == 2 && n == 1) { println(\"borrowed\") }",
            "if (xs.size == 2 && n == 11) { println(\"n11\") }; if (xs.size == 2 && n == 22) { println(\"n22\") }; if (n == 88) { println(\"wrong\") }")
        .replace("run(true); run(false)", "run(true, 88); println(\"early\"); run(false, 11); run(false, 22)");
    let unit = UnitSource::analyze("list-borrow-dynamic-normal-argument.ko", &source).unwrap();
    let (program, entry) = unit
        .lower_entry(unit.declaration("entry", SymbolKind::Function))
        .unwrap();
    assert_early_handoff_ssa(&program, entry, true, OwnerInit::Construction);
    let module = program.module(entry.module()).unwrap();
    let actual_callee = module
        .function(entry)
        .unwrap()
        .instructions
        .iter()
        .find_map(|inst| match inst.operation {
            Operation::DirectCall { callee, .. } => Some(callee),
            _ => None,
        })
        .unwrap();
    let run = module.function(actual_callee).unwrap();
    let [_, count @ EntityId::Loan(_)] = run.blocks[0].parameters.as_slice() else {
        panic!("two source arguments including a genuine shared count entry");
    };
    let actual = run
        .instructions
        .iter()
        .find_map(|inst| match &inst.operation {
            Operation::DirectCall {
                callee, arguments, ..
            } if module.function(*callee).unwrap().name.contains("observe") => {
                let [_, EntityId::Loan(scalar)] = arguments.as_slice() else {
                    panic!("actual scalar loan");
                };
                Some(*scalar)
            }
            _ => None,
        })
        .unwrap();
    let place = run
        .instructions
        .iter()
        .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (Operation::BorrowBegin { place, .. }, [EntityId::Loan(loan)]) if *loan == actual => {
                Some(*place)
            }
            _ => None,
        })
        .unwrap();
    let owner = run
        .instructions
        .iter()
        .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (Operation::RootPlace { owner }, [EntityId::Place(p)]) if *p == place => Some(*owner),
            _ => None,
        })
        .unwrap();
    let transmitted = super::direct_iteration::transported_from;
    assert!(
        run.instructions.iter().any(|inst| {
            match (&inst.operation, inst.results.as_slice()) {
                (
                    Operation::Read {
                        source: PlaceAccess::Loan(source),
                    },
                    [read],
                ) => {
                    transmitted(run, EntityId::Loan(*source), *count)
                        && transmitted(run, EntityId::Value(owner), *read)
                }
                _ => false,
            }
        }),
        "real scalar comes from the entry count, not a guessed literal or other loan"
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let output = run_counted_allocations_in_order(&llvm, &[0, 1, 2]);
    assert_success(&output, b"early\nn11\nmoved\nn22\nmoved\n");
}

#[test]
fn early_handoff_normal_operand_leaves_unproved_integer_reads_closed() {
    use crate::native_tests::boxed_enum_tests::unit_source::{SourceRejectionKind, UnitSource};
    for (mode, operand) in [("", "(count)"), ("", "count + 1"), ("own ", "count")] {
        let source = EARLY_LIST_HANDOFF
            .replace(
                "run(stop: Boolean): Unit",
                &format!("run(stop: Boolean, {mode}count: Int): Unit"),
            )
            .replace(
                "if (stop) { return } else 1",
                &format!("if (stop) {{ return }} else {operand}"),
            )
            .replace("run(true); run(false)", "run(true, 88); run(false, 11)");
        let rejected = UnitSource::analyze("list-borrow-dynamic-normal-negative.ko", &source)
            .err()
            .expect("a neighboring unproved route must remain closed");
        assert!(matches!(rejected.kind, SourceRejectionKind::Diagnostics));
        assert!(
            rejected
                .report
                .diagnostics
                .iter()
                .any(|(stage, diagnostic)| {
                    let span = diagnostic.primary_span();
                    *stage == "ownership"
                        && diagnostic.code().to_string() == "L0164"
                        && &source[span.start()..span.end()] == "id(xs)"
                }),
            "{mode}{operand}: {rejected:?}"
        );
    }
}

#[test]
fn early_handoff_retires_factory_owned_string_payload_before_its_list() {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
        },
        ssa::model::{EntityId, Operation, TerminatorKind},
    };
    use lang_frontend::name_resolution::SymbolKind;
    let source = "fun fresh(): List<String> { return listOf(\"payload\".clone()) }
        fun id(xs: List<String>): borrow List<String> from xs = xs
        fun observe(xs: List<String>, n: Int): Unit {
            if (n == 1) { for (item in xs) { println(item) } }
        }
        fun consume(own xs: List<String>): Unit { println(\"moved\") }
        fun run(stop: Boolean): Unit {
            val xs = fresh()
            observe(id(xs), if (stop) { return } else 1)
            consume(xs)
        }
        fun entry(): Unit { run(true); println(\"early\"); run(false) }";
    let unit = UnitSource::analyze("early-string-list.ko", source).unwrap();
    let (program, entry) = unit
        .lower_entry(unit.declaration("entry", SymbolKind::Function))
        .unwrap();
    assert_early_handoff_ssa(&program, entry, true, OwnerInit::Factory);
    let module = program.module(entry.module()).unwrap();
    let factory = module
        .functions
        .iter()
        .find(|f| f.name.contains("fresh"))
        .unwrap();
    let [clone] = factory
        .instructions
        .iter()
        .filter(|inst| matches!(inst.operation, Operation::StringClone { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("factory really allocates one String buffer");
    };
    let [EntityId::Value(payload)] = clone.results.as_slice() else {
        panic!("owned String value");
    };
    let [list] = factory.instructions.iter().filter(|inst|
        matches!(&inst.operation, Operation::ContainerConstruct { elements, .. } if elements == &[*payload])
    ).collect::<Vec<_>>()[..] else {
        panic!("actual List takes ownership of the cloned String");
    };
    assert!(clone.id.index() < list.id.index());
    assert!(factory.blocks.iter().any(|block| {
        matches!(&block.terminator.as_ref().unwrap().kind, TerminatorKind::Return { values }
            if matches!(list.results.as_slice(), [EntityId::Value(owner)] if values == &[*owner]))
    }));
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    // Factory SSA allocates the String before the owning List. In the early
    // (0, 1) and normal (2, 3) calls, retire the actual payload before its list.
    let output = run_counted_allocations_in_order(&llvm, &[0, 1, 2, 3]);
    assert_success(&output, b"early\npayload\nmoved\n");
}

#[test]
fn early_handoff_retires_factory_owned_string_only_preserving_unproved_factory_and_source_boundaries()
 {
    use crate::native_tests::boxed_enum_tests::unit_source::{SourceRejectionKind, UnitSource};

    for initializer in ["listOf(\"local\".clone())", "fresh(1)"] {
        let source = format!(
            "fun fresh(n: Int): List<String> {{ return listOf(\"payload\".clone()) }}
            fun id(xs: List<String>): borrow List<String> from xs = xs
            fun observe(xs: List<String>, n: Int): Unit {{}}
            fun consume(own xs: List<String>): Unit {{}}
            fun run(stop: Boolean): Unit {{
                val xs = {initializer}
                observe(id(xs), if (stop) {{ return }} else 1)
                consume(xs)
            }}"
        );
        let rejected = UnitSource::analyze("early-string-list-negative.ko", &source)
            .err()
            .expect("other source forms must stay closed");
        assert!(matches!(rejected.kind, SourceRejectionKind::Diagnostics));
        assert!(
            rejected
                .report
                .diagnostics
                .iter()
                .any(|(stage, diagnostic)| {
                    let span = diagnostic.primary_span();
                    *stage == "ownership"
                        && diagnostic.code().to_string() == "L0164"
                        && &source[span.start()..span.end()] == "id(xs)"
                }),
            "{initializer}: {rejected:?}"
        );
    }
}
