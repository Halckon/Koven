//! Mixed structural termination preserves the continuing constructor branch.
use super::{TERMINATING_CONSTRUCTOR_PREFIX, route};
use crate::ssa::{
    model::{
        BlockId, Edge, EntityId, Function, Operation, ScalarConstant, TerminatorKind, ValueId,
    },
    unit_lower_test_support::{analyze, parsed},
};
use lang_frontend::{
    name_resolution::SourceUnitInput,
    parser::{Expression, Statement},
    source::SourceMap,
    type_checking::{UnitExpressionId, UnitStatementId, standard_environments},
};
use std::process::Command;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Selector {
    Name,
    Group,
    ValueCall,
    BorrowCall,
    ImportedBorrowCall,
}

#[test]
fn mixed_structural_loop_constructor_only_allocates_on_continuing_arm() {
    check_constructor(false, false, Selector::Name);
}

#[test]
fn independently_anchored_mixed_constructor_preserves_both_native_edges_on_refine() {
    check_constructor(true, false, Selector::Name);
}

#[test]
fn grouped_constructor_condition_preserves_both_continuing_arms_on_refine() {
    let source = TERMINATING_CONSTRUCTOR_PREFIX
        .replace("while (true) { return }", "loop { break }")
        .replace("if (flag)", "if ((flag))");
    assert_eq!(source.matches("loop { break }").count(), 2);
    let (lowered, refined) = route(&source);
    assert!(
        refined,
        "grouping a named Boolean preserves the two continuing edges"
    );
    let program = lowered.expect("ordinary continuing constructor lowers");
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    check_two_continuing_constructor_arms(true);
}

#[test]
fn ordinary_two_continuing_constructor_arms_preserve_fields_on_refine() {
    check_two_continuing_constructor_arms(false);
}

fn check_two_continuing_constructor_arms(grouped_condition: bool) {
    use crate::native_tests::boxed_enum_tests::{assert_success, run_counted_allocations_in_order};

    let source = TERMINATING_CONSTRUCTOR_PREFIX
        .replace("while (true) { return }", "loop { break }")
        .replace(
            "            })\n        }",
            "            })\n            if (result.first != 1) { println(\"wrong first\"); return }\n            if (result.second == 1) { println(\"one\") } else {\n                if (result.second == 2) { println(\"two\") } else { println(\"wrong second\") }\n            }\n        }",
        );
    let source = if grouped_condition {
        source.replace("if (flag)", "if ((flag))")
    } else {
        source
    };
    assert_eq!(source.matches("loop { break }").count(), 2);
    assert_eq!(source.matches("result.first").count(), 1);
    assert_eq!(
        source.matches("if ((flag))").count(),
        usize::from(grouped_condition)
    );
    let text = format!("package p\n{source}\nfun main(): Unit {{ f(true); f(false) }}");
    let mut sources = SourceMap::new();
    let (id, file) = parsed(&mut sources, "p/main.ko", &text);
    let (env, types) = standard_environments();
    for (index, input) in [
        SourceUnitInput::new("root", "p/main.ko", id, &file),
        SourceUnitInput::memory_document(id, &file),
    ]
    .into_iter()
    .enumerate()
    {
        let inputs = [input];
        let (names, typed, owned) = analyze(&sources, &inputs, &env, &types);
        let entry = crate::ssa::unit_lower_test_support::declaration(&names, "p", "main");
        let (lowered, routed) = crate::ssa::refine::observe_routing(|| {
            crate::ssa::unit_lower::lower_scalar_unit_with_entry(
                &sources, &inputs, &names, &types, &typed, &owned, entry,
            )
        });
        let (program, entry) =
            lowered.unwrap_or_else(|error| panic!("routes={routed:?}; {error:?}"));
        let function = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.starts_with("koven.p.f.d"))
            .expect("ordinary constructor caller is emitted");
        assert!(routed.contains(&function.name), "{routed:?}");
        let prefix_function = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(".firstArgument.d"))
            .unwrap();
        let [prefix] = function.instructions.iter().filter(|i| matches!(
            i.operation, Operation::DirectCall { callee, .. } if callee == prefix_function.id
        )).collect::<Vec<_>>()[..] else { panic!("one real prefix dispatch before the split") };
        let [allocation] = function
            .instructions
            .iter()
            .filter(|i| matches!(i.operation, Operation::HeapAllocate { .. }))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one real construction after join")
        };
        let [EntityId::Value(owner)] = allocation.results.as_slice() else {
            panic!("constructed owner")
        };
        check_two_continuing_values(function, prefix, allocation, *owner);
        crate::ssa::verify::verify_program(&program).unwrap();
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        if index == 0 {
            let run = run_counted_allocations_in_order(&llvm, &[0, 1]);
            assert_success(&run, b"first argument\none\nfirst argument\ntwo\n");
        }
    }
}

#[test]
fn independently_anchored_two_continuing_constructor_arms_feed_same_owner() {
    check_constructor(true, true, Selector::Name);
}

#[test]
fn grouped_mixed_constructor_proves_early_return_and_continuing_owner_on_refine() {
    check_constructor(false, false, Selector::Group);
}

#[test]
fn value_boolean_selector_preserves_the_prior_constructor_operand_and_early_return() {
    check_constructor(false, false, Selector::ValueCall);
}

#[test]
fn borrowed_boolean_selector_ends_its_actual_root_loan_before_either_constructor_arm() {
    check_constructor(false, false, Selector::BorrowCall);
}

#[test]
fn imported_boolean_selector_reborrows_only_its_actual_child_before_constructor_edges() {
    // Historical fixture marker for the frozen FE and Project source extractors:
    // "imported Borrow stays Compatibility". This was the old routing expectation;
    // the checked incoming Borrow now has its own actual short child receipt.
    let computed = TERMINATING_CONSTRUCTOR_PREFIX
        .replacen("while (true) { return }", "loop { return }", 1)
        .replacen("while (true) { return }", "loop { break }", 1)
        .replace("if (flag)", "if (select(flag))");
    let computed = format!(
        r#"{computed}
fun select(flag: Boolean): Boolean {{ println("selector"); return flag }}
"#
    );
    assert_eq!(computed.len(), 454, "unchanged historical source");
    check_constructor_source(&computed, false, Selector::ImportedBorrowCall);

    // An imported source is not a general Value adapter or a multi-slot selector.
    for neighbor in [
        computed.replace("fun select(flag: Boolean)", "fun select(own flag: Boolean)"),
        computed
            .replace("select(flag)", "select(true, flag)")
            .replace(
                "fun select(flag: Boolean)",
                "fun select(other: Boolean, flag: Boolean)",
            ),
    ] {
        assert_ne!(neighbor, computed);
        let (lowered, refined) = route(&neighbor);
        assert!(
            !refined,
            "outside the imported single-Borrow selector receipt"
        );
        let program = lowered.expect("legal neighbor retains its existing route");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
    }
}

fn check_constructor(anchored: bool, both_continue: bool, selector: Selector) {
    assert_eq!(
        TERMINATING_CONSTRUCTOR_PREFIX
            .matches("while (true) { return }")
            .count(),
        2
    );
    let original = TERMINATING_CONSTRUCTOR_PREFIX
        .replacen(
            "while (true) { return }",
            if both_continue {
                "loop { break }"
            } else {
                "loop { return }"
            },
            1,
        )
        .replacen("while (true) { return }", "loop { break }", 1)
        .replace(
            "            })\n        }",
            "            })\n            println(\"constructed\")\n        }",
        );
    assert_eq!(original.matches("println(\"constructed\")").count(), 1);
    let original = match selector {
        Selector::ImportedBorrowCall => unreachable!("frozen source supplied directly"),
        Selector::Name => original,
        Selector::Group => {
            let grouped = original.replacen("if (flag)", "if ((flag))", 1);
            assert_ne!(grouped, original);
            grouped
        }
        Selector::ValueCall | Selector::BorrowCall => {
            let computed = original
                .replace("fun f(flag: Boolean)", "fun f(own flag: Boolean)")
                .replacen("if (flag)", "if (select(flag))", 1);
            assert_ne!(computed, original);
            let mode = if selector == Selector::ValueCall {
                "own "
            } else {
                ""
            };
            format!(
                r#"{computed}
fun select({mode}flag: Boolean): Boolean {{ println("selector"); return flag }}
"#
            )
        }
    };
    let original = if anchored {
        let marked = original.replacen(
            "fun f(flag: Boolean): Unit {",
            "fun f(flag: Boolean): Unit {\n            val routeAnchor = 1.inv()",
            1,
        );
        assert_ne!(marked, original);
        marked
    } else {
        original
    };
    check_constructor_source(&original, both_continue, selector);
}

fn check_constructor_source(original: &str, both_continue: bool, selector: Selector) {
    let text = if selector == Selector::ImportedBorrowCall {
        let text = format!("package app\n{original}\nfun main(): Unit {{ f(true); f(false) }}");
        assert_eq!(text.len(), 505, "unchanged FE and Project source");
        text
    } else {
        format!("{original}\nfun main(): Unit {{ f(true); f(false) }}")
    };

    let mut sources = SourceMap::new();
    let path = if selector == Selector::ImportedBorrowCall {
        "app/main.ko"
    } else {
        "structurally-terminated.ko"
    };
    let (id, file) = parsed(&mut sources, path, &text);
    let (env, types) = standard_environments();
    let mut routed_modes = Vec::new();
    for (layout, input) in [
        SourceUnitInput::new("root", path, id, &file),
        SourceUnitInput::memory_document(id, &file),
    ]
    .into_iter()
    .enumerate()
    {
        let inputs = [input];
        let (names, typed, owned) = analyze(&sources, &inputs, &env, &types);
        let [source] = names.names().index().source_units() else {
            panic!("single checked physical source");
        };
        let unit = source.id();
        let facts = typed.types();
        let loops: Vec<_> = file
            .ast()
            .statements()
            .iter()
            .filter_map(|(stmt, node)| {
                matches!(node.payload(), Statement::Loop { .. })
                    .then_some(UnitStatementId::new(unit, stmt))
            })
            .collect();
        assert_eq!(loops.len(), 2);
        let completion: Vec<_> = loops
            .iter()
            .map(|&stmt| facts.loop_falls_through(stmt))
            .collect();
        assert_eq!(completion, [Some(both_continue), Some(true)]);
        let constructors = file
            .ast()
            .expressions()
            .iter()
            .filter_map(|(expr, node)| {
                let expression = UnitExpressionId::new(unit, expr);
                facts
                    .construction(expression)
                    .map(|descriptor| (expression, node, descriptor))
            })
            .collect::<Vec<_>>();
        let [(constructor, node, descriptor)] = constructors.as_slice() else {
            panic!("one typed nominal constructor, got {constructors:?}");
        };
        let Expression::Call { arguments, .. } = node.payload() else {
            panic!("real source call shape");
        };
        let [prefix, last] = arguments.as_slice() else {
            panic!("two source operands")
        };
        let prefix = UnitExpressionId::new(unit, prefix.value);
        let last = UnitExpressionId::new(unit, last.value);
        assert_eq!(facts.expression_falls_through(prefix), Some(true));
        assert_eq!(facts.expression_falls_through(last), Some(true));
        assert_eq!(facts.expression_falls_through(*constructor), Some(true));
        let plans: Vec<_> = owned
            .ownership()
            .construction_plans()
            .iter()
            .filter(|plan| plan.construction() == *constructor)
            .collect();
        let [plan] = plans.as_slice() else {
            panic!("one sealed constructor plan")
        };
        assert_eq!(plan.target(), descriptor.target());
        assert!(plan.terminating_operand().is_none());
        assert!(plan.root_obligation().is_some());
        assert_eq!(plan.deliveries().len(), 2);
        assert_eq!(plan.deliveries()[0].argument(), prefix);
        assert_eq!(plan.deliveries()[1].argument(), last);
        if matches!(
            selector,
            Selector::ValueCall | Selector::BorrowCall | Selector::ImportedBorrowCall
        ) {
            use lang_frontend::ownership_checking::ConstructionDeliveryKind;
            let prefix = plan.deliveries()[0];
            assert_eq!(prefix.construction(), *constructor);
            assert_eq!(
                (prefix.evaluation_index(), prefix.parameter_index()),
                (0, 0)
            );
            assert_eq!(prefix.kind(), ConstructionDeliveryKind::DeliverTemporary);
        }
        let entry = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|d| d.name() == "main")
            .unwrap()
            .id();
        let (lowered, routes) = crate::ssa::refine::observe_routing(|| {
            crate::ssa::unit_lower::lower_scalar_unit_with_entry(
                &sources, &inputs, &names, &types, &typed, &owned, entry,
            )
        });
        let (program, entry_function) =
            lowered.unwrap_or_else(|error| panic!("routes={routes:?}; {error:?}"));
        let [module] = program.modules.as_slice() else {
            panic!("one module")
        };
        let callable = module
            .functions
            .iter()
            .find(|f| f.name.contains(".f.d"))
            .unwrap();
        let prefix_function = module
            .functions
            .iter()
            .find(|f| f.name.contains(".firstArgument.d"))
            .unwrap();
        let refines = routes.contains(&callable.name);
        routed_modes.push(refines);
        assert!(
            refines,
            "the checked prefix and exact arm exits select Refine: {routes:?}"
        );
        assert_eq!(callable.instructions.iter().filter(|op| matches!(op.operation, Operation::DirectCall { callee, .. } if callee==prefix_function.id)).count(),1);
        let mut allocations = callable
            .instructions
            .iter()
            .filter(|i| matches!(i.operation, Operation::HeapAllocate { .. }));
        let allocation = allocations
            .next()
            .expect("continuing operand constructs the owner");
        assert!(allocations.next().is_none());
        let [crate::ssa::model::EntityId::Value(owner)] = allocation.results.as_slice() else {
            panic!("actual constructor owner");
        };
        let first_call = callable.instructions.iter().find(|i| matches!(
            i.operation, Operation::DirectCall { callee, .. } if callee == prefix_function.id
        )).unwrap();
        if both_continue {
            check_two_continuing_values(callable, first_call, allocation, *owner);
            crate::ssa::verify::verify_program(&program).unwrap();
            let llvm =
                crate::llvm::render_verified_program_with_entry(&program, entry_function).unwrap();
            let run = crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(
                &llvm,
                &[0, 1],
            );
            crate::native_tests::boxed_enum_tests::assert_success(
                &run,
                b"first argument\nconstructed\nfirst argument\nconstructed\n",
            );
            continue;
        }
        let mut drops = callable.instructions.iter().filter(|i| {
            matches!(
                i.operation, Operation::Drop { owner: actual } if actual == *owner
            )
        });
        let drop = drops.next().expect("constructed owner is dropped");
        assert!(drops.next().is_none());
        assert_eq!(drop.block, allocation.block);
        let block = callable.block(allocation.block).unwrap();
        let position = |id| {
            block
                .instructions
                .iter()
                .position(|actual| *actual == id)
                .unwrap()
        };
        assert!(position(allocation.id) < position(drop.id));

        let TerminatorKind::Conditional {
            condition,
            when_true,
            when_false,
            ..
        } = &callable
            .block(first_call.block)
            .unwrap()
            .terminator
            .as_ref()
            .unwrap()
            .kind
        else {
            panic!("completed prefix precedes the conditional");
        };
        if matches!(
            selector,
            Selector::ValueCall | Selector::BorrowCall | Selector::ImportedBorrowCall
        ) {
            let select_fn = module
                .functions
                .iter()
                .find(|f| f.name.contains(".select.d"))
                .unwrap();
            let calls = callable
                .instructions
                .iter()
                .filter(|row| {
                    matches!(row.operation,
                        Operation::DirectCall { callee, .. } if callee == select_fn.id
                    )
                })
                .collect::<Vec<_>>();
            let [call] = calls.as_slice() else {
                panic!("one actual selector call");
            };
            let Operation::DirectCall {
                receiver: None,
                arguments,
                ..
            } = &call.operation
            else {
                panic!("actual direct selector");
            };
            let caller_entry = callable.block(callable.entry_block().unwrap()).unwrap();
            let [flag] = caller_entry.parameters.as_slice() else {
                panic!("caller has one actual Boolean entry");
            };
            assert_eq!(call.results.as_slice(), [EntityId::Value(*condition)]);
            assert_eq!(call.block, first_call.block);
            let prefix_block = callable.block(first_call.block).unwrap();
            let row_at = |id| {
                prefix_block
                    .instructions
                    .iter()
                    .position(|row| *row == id)
                    .unwrap()
            };
            assert!(row_at(first_call.id) < row_at(call.id));
            if selector == Selector::ValueCall {
                let [EntityId::Value(operand)] = arguments.as_slice() else {
                    panic!("one Value ABI argument");
                };
                let EntityId::Value(flag) = flag else {
                    panic!("Value caller");
                };
                assert_eq!(value_origins(callable, *operand), [*flag].into());
            } else {
                use crate::ssa::model::LoanKind;
                let [EntityId::Loan(loan)] = arguments.as_slice() else {
                    panic!("one Loan ABI argument");
                };
                let begin = callable
                    .instructions
                    .iter()
                    .find(|row| row.results.as_slice() == [EntityId::Loan(*loan)])
                    .unwrap();
                if selector == Selector::ImportedBorrowCall {
                    let EntityId::Loan(imported) = flag else {
                        panic!("actual imported Boolean Loan");
                    };
                    let Operation::SharedReborrow { source } = begin.operation else {
                        panic!("imported caller must form a distinct shared child reborrow");
                    };
                    let same_source = |actual, expected| {
                        crate::ssa::refine_subset_tests::routing::from_same_producer(
                            callable, actual, expected,
                        )
                    };
                    assert_ne!(*imported, *loan);
                    assert!(same_source(
                        EntityId::Loan(source),
                        EntityId::Loan(*imported)
                    ));
                    assert_eq!(
                        callable
                            .instructions
                            .iter()
                            .filter(|row| matches!(
                                row.operation,
                                Operation::SharedReborrow { source } if same_source(
                                    EntityId::Loan(source), EntityId::Loan(*imported)
                                )
                            ))
                            .count(),
                        1,
                        "exactly one child is formed from the actual imported loan across all transported columns"
                    );
                    assert!(!callable.instructions.iter().any(|row| matches!(row.operation,
                        Operation::BorrowEnd { loan: ended } if same_source(EntityId::Loan(ended), EntityId::Loan(*imported))
                    )), "must never end the imported incoming loan");
                    assert_eq!(callable.instructions.iter().filter(|row| matches!(row.operation,
                        Operation::BorrowEnd { loan: ended } if same_source(EntityId::Loan(ended), EntityId::Loan(*loan))
                    )).count(), 1, "one child end across all transported columns");
                } else {
                    let EntityId::Value(flag) = flag else {
                        panic!("owned Value caller");
                    };
                    let Operation::BorrowBegin {
                        place,
                        kind: LoanKind::Shared,
                    } = begin.operation
                    else {
                        panic!("real shared selector loan");
                    };
                    let root = callable
                        .instructions
                        .iter()
                        .find(|row| row.results.as_slice() == [EntityId::Place(place)])
                        .unwrap();
                    let Operation::RootPlace { owner } = root.operation else {
                        panic!("loan is of the checked caller root");
                    };
                    assert_eq!(value_origins(callable, owner), [*flag].into());
                }
                let ends = callable
                    .instructions
                    .iter()
                    .filter(|row| {
                        matches!(
                            row.operation, Operation::BorrowEnd { loan: ended } if ended == *loan
                        )
                    })
                    .collect::<Vec<_>>();
                let [end] = ends.as_slice() else {
                    panic!("one physical end shared by both successor edges");
                };
                assert_eq!((begin.block, end.block), (call.block, call.block));
                assert!(row_at(first_call.id) < row_at(begin.id));
                assert!(row_at(begin.id) < row_at(call.id));
                assert!(row_at(call.id) < row_at(end.id));
            }
        }
        assert!(!reaches(callable, when_true.target, allocation.block));
        assert!(reaches(callable, when_false.target, allocation.block));
        assert!(
            callable.blocks.iter().any(|block| {
                reaches(callable, when_true.target, block.id)
                    && matches!(block.terminator.as_ref().map(|term| &term.kind),
                    Some(TerminatorKind::Return { values }) if values.is_empty())
            }),
            "early branch must actually return after the prefix"
        );

        crate::ssa::verify::verify_program(&program).unwrap();
        let llvm =
            crate::llvm::render_verified_program_with_entry(&program, entry_function).unwrap();
        if selector != Selector::Name {
            let [EntityId::Value(prefix_value)] = first_call.results.as_slice() else {
                panic!("the actual prefix value");
            };
            let Operation::HeapAllocate { payload, .. } = allocation.operation else {
                unreachable!();
            };
            let aggregate = callable
                .instructions
                .iter()
                .find(|row| row.results.as_slice() == [EntityId::Value(payload)])
                .unwrap();
            let Operation::AggregateConstruct { fields, .. } = &aggregate.operation else {
                panic!("two fields delivered to the actual owner");
            };
            let [first, second] = fields.as_slice() else {
                panic!("the class has two fields");
            };
            assert_eq!(value_origins(callable, *first), [*prefix_value].into());
            let origins = value_origins(callable, *second);
            let [second] = origins.into_iter().collect::<Vec<_>>()[..] else {
                panic!("only the continuing branch can define the second field");
            };
            let producer = callable
                .instructions
                .iter()
                .find(|row| row.results.as_slice() == [EntityId::Value(second)])
                .unwrap();
            assert_eq!(
                producer.operation,
                Operation::Constant(ScalarConstant::Integer(2))
            );
            assert!(reaches(callable, when_false.target, producer.block));
            assert!(!reaches(callable, when_true.target, producer.block));
            use crate::native_tests::boxed_enum_tests::{
                assert_success, run_counted_allocations_in_order,
            };
            // Same frozen program, both physical layouts verified above.
            // One native counted run suffices for the imported source.
            if selector == Selector::ImportedBorrowCall && layout != 0 {
                continue;
            }
            assert_success(
                &run_counted_allocations_in_order(&llvm, &[0]),
                if selector == Selector::ImportedBorrowCall {
                    b"first argument\nselector\nfirst argument\nselector\n"
                } else if matches!(selector, Selector::ValueCall | Selector::BorrowCall) {
                    b"first argument\nselector\nfirst argument\nselector\nconstructed\n"
                } else {
                    b"first argument\nfirst argument\nconstructed\n"
                },
            );
            continue;
        }
        let directory = crate::native_tests::TestDirectory::create();
        let object = directory.join("program.o");
        let program = directory.join("program");
        crate::emit_native_unit_object(
            &sources, &inputs, &names, &types, &typed, &owned, entry, &object,
        )
        .unwrap();
        let linked = Command::new(crate::test_support::clang())
            .arg(&object)
            .arg("-o")
            .arg(&program)
            .output()
            .unwrap();
        assert!(linked.status.success(), "{linked:?}");
        let run = Command::new(&program).output().unwrap();
        assert!(run.status.success(), "{run:?}");
        assert_eq!(run.stdout, b"first argument\nfirst argument\nconstructed\n");
        assert!(run.stderr.is_empty(), "{run:?}");
    }
    assert_eq!(
        routed_modes[0], routed_modes[1],
        "rooted and memory routes agree"
    );
}

fn reaches(
    function: &crate::ssa::model::Function,
    start: crate::ssa::model::BlockId,
    end: crate::ssa::model::BlockId,
) -> bool {
    let mut seen = std::collections::BTreeSet::new();
    let mut pending = vec![start];
    while let Some(block) = pending.pop() {
        if block == end {
            return true;
        }
        if seen.insert(block) {
            pending.extend(
                function
                    .block(block)
                    .unwrap()
                    .terminator
                    .as_ref()
                    .unwrap()
                    .kind
                    .targets(),
            );
        }
    }
    false
}

fn check_two_continuing_values(
    f: &Function,
    prefix: &crate::ssa::model::Instruction,
    allocation: &crate::ssa::model::Instruction,
    owner: ValueId,
) {
    let [EntityId::Value(prefix_value)] = prefix.results.as_slice() else {
        panic!("prefix result")
    };
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = &f
        .block(prefix.block)
        .unwrap()
        .terminator
        .as_ref()
        .unwrap()
        .kind
    else {
        panic!("one prefix call precedes the first split")
    };
    let Operation::HeapAllocate { payload, .. } = allocation.operation else {
        unreachable!()
    };
    let construct = f
        .instructions
        .iter()
        .find(|i| i.results.as_slice() == [EntityId::Value(payload)])
        .unwrap();
    let Operation::AggregateConstruct { fields, .. } = &construct.operation else {
        panic!("payload operand")
    };
    let [first, second] = fields.as_slice() else {
        panic!("two delivered fields")
    };
    assert_eq!(value_origins(f, *first), [*prefix_value].into());
    let join = f.block(construct.block).unwrap();
    assert_eq!(allocation.block, join.id);
    let slot = join
        .parameters
        .iter()
        .position(|value| *value == EntityId::Value(*second))
        .expect("second field is the joined argument");
    for (arm, other, expected) in [(when_true, when_false, 1), (when_false, when_true, 2)] {
        let mut incoming = f.blocks.iter().filter_map(|block| {
            let TerminatorKind::Branch(edge) = &block.terminator.as_ref()?.kind else {
                return None;
            };
            (edge.target == join.id && reaches(f, arm.target, block.id)).then_some((block.id, edge))
        });
        let (predecessor, edge) = incoming
            .next()
            .expect("each actual arm supplies one argument");
        assert!(incoming.next().is_none() && !reaches(f, other.target, predecessor));
        let EntityId::Value(argument) = edge.arguments[slot] else {
            panic!("scalar branch operand")
        };
        let origins = value_origins(f, argument);
        assert_eq!(origins.len(), 1);
        let producer = f
            .instructions
            .iter()
            .find(|i| i.results.as_slice() == [EntityId::Value(*origins.first().unwrap())])
            .unwrap();
        assert_eq!(
            producer.operation,
            Operation::Constant(ScalarConstant::Integer(expected))
        );
        assert!(reaches(f, arm.target, producer.block));
    }

    // Count only releases of this allocation along each path from its actual block.
    let mut pending = vec![(join.id, 0)];
    let mut seen = std::collections::BTreeSet::<(BlockId, usize)>::new();
    let mut exits = 0;
    while let Some((block, mut releases)) = pending.pop() {
        if !seen.insert((block, releases)) {
            continue;
        }
        let block = f.block(block).unwrap();
        for id in &block.instructions {
            if let Operation::Drop { owner: dropped } = f.instruction(*id).unwrap().operation
                && value_origins(f, dropped).contains(&owner)
            {
                assert_eq!(value_origins(f, dropped), [owner].into());
                if block.id == join.id {
                    let position = |id| {
                        block
                            .instructions
                            .iter()
                            .position(|actual| *actual == id)
                            .unwrap()
                    };
                    assert!(position(allocation.id) < position(*id));
                }
                releases += 1;
            }
        }
        assert!(releases <= 1, "the same constructor was released twice");
        let terminator = &block.terminator.as_ref().unwrap().kind;
        if matches!(terminator, TerminatorKind::Return { .. }) {
            exits += 1;
            assert_eq!(
                releases, 1,
                "the constructor must be released on every normal path"
            );
        }
        pending.extend(
            terminator
                .targets()
                .into_iter()
                .map(|next| (next, releases)),
        );
    }
    assert!(exits > 0);
}

fn value_origins(f: &Function, value: ValueId) -> std::collections::BTreeSet<ValueId> {
    let mut pending = vec![value];
    let mut seen = std::collections::BTreeSet::new();
    let mut origins = std::collections::BTreeSet::new();
    while let Some(value) = pending.pop() {
        if !seen.insert(value) {
            continue;
        }
        let entity = EntityId::Value(value);
        if let Some(i) = f.instructions.iter().find(|i| i.results.contains(&entity)) {
            if let Operation::Copy { source } = i.operation {
                pending.push(source);
            } else {
                origins.insert(value);
            }
            continue;
        }
        let (target, slot) = f
            .blocks
            .iter()
            .find_map(|block| {
                block
                    .parameters
                    .iter()
                    .position(|&p| p == entity)
                    .map(|slot| (block.id, slot))
            })
            .expect("defined SSA value");
        let mut incoming = false;
        for block in &f.blocks {
            let edges: [Option<&Edge>; 2] = match &block.terminator.as_ref().unwrap().kind {
                TerminatorKind::Branch(edge) => [Some(edge), None],
                TerminatorKind::Conditional {
                    when_true,
                    when_false,
                    ..
                } => [Some(when_true), Some(when_false)],
                _ => [None, None],
            };
            for edge in edges.into_iter().flatten().filter(|e| e.target == target) {
                let EntityId::Value(value) = edge.arguments[slot] else {
                    panic!("checked value parameter")
                };
                pending.push(value);
                incoming = true;
            }
        }
        if !incoming {
            assert_eq!(target, f.blocks[0].id);
            origins.insert(value);
        }
    }
    origins
}
