//! Reference ABI and bodies for closed range custody callees.
use super::{SourceMap, SourceUnitInput, standard_environments};

const CLOSED_LEAVES: &str =
    "fun id(xs:List<Int>):borrow List<Int> from xs=xs\nfun read(v:View<Int>):Unit{}\n";

#[test]
fn ordinary_lowering_proves_the_closed_leaf_reference_bodies() {
    use crate::ssa::{
        model::{
            EntityId, EntityType, LoanKind, SequentialContainerKind, SsaTypeKind, TerminatorKind,
        },
        unit_lower::lower_scalar_unit_with_entry,
        unit_lower_test_support::{analyze, declaration, parsed},
        verify::verify_program,
    };
    // This exercises these declarations through ordinary lowering; it does
    // not prove that a composed DirectRange caller is admitted.
    let mut sources = SourceMap::new();
    let text = format!("package p\n{CLOSED_LEAVES}");
    let (id, file) = parsed(&mut sources, "p/leaves.ko", &text);
    let inputs = [SourceUnitInput::new("root", "p/leaves.ko", id, &file)];
    let (environment, types) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &environment, &types);
    for name in ["id", "read"] {
        let (program, entry) = lower_scalar_unit_with_entry(
            &sources,
            &inputs,
            &names,
            &types,
            &typed,
            &owned,
            declaration(&names, "p", name),
        )
        .expect("ordinary Unit can lower this concrete leaf");
        verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let leaf = module.function(entry).unwrap();
        let [block] = leaf.blocks.as_slice() else {
            panic!("one direct entry")
        };
        let [EntityId::Loan(formal)] = block.parameters.as_slice() else {
            panic!("one concrete shared parameter");
        };
        let EntityType::Loan {
            kind: LoanKind::Shared,
            target,
        } = leaf.entity(EntityId::Loan(*formal)).unwrap().ty
        else {
            panic!("shared loan")
        };
        let list = if name == "id" {
            assert_eq!(leaf.borrow_return, Some(0));
            assert_eq!(leaf.return_types.as_slice(), &[target]);
            assert_eq!(
                block.terminator.as_ref().unwrap().kind,
                TerminatorKind::BorrowReturn { loan: *formal }
            );
            target
        } else {
            assert!(leaf.borrow_return.is_none() && leaf.return_types.is_empty());
            assert_eq!(
                block.terminator.as_ref().unwrap().kind,
                TerminatorKind::Return { values: vec![] }
            );
            let SsaTypeKind::RangeView { source } = module.types[target.index()] else {
                panic!("View metadata")
            };
            source
        };
        assert!(matches!(
            module.types[list.index()],
            SsaTypeKind::SequentialContainer {
                kind: SequentialContainerKind::List,
                ..
            }
        ));
        assert!(
            block.instructions.is_empty(),
            "no extra owner or loan in a closed leaf body"
        );
    }
}

#[test]
fn ordinary_list_borrow_handoff_releases_before_moving_the_same_owner() {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
        },
        ssa::model::{EntityId, Operation},
    };
    use lang_frontend::name_resolution::SymbolKind;

    let source = "fun id(xs: List<Int>): borrow List<Int> from xs = xs\n        fun observe(xs: List<Int>): Unit { if (xs.size == 2) { println(\"borrowed\") } }\n        fun consume(own xs: List<Int>): Unit { if (xs.size == 2) { println(\"moved\") } }\n        fun entry(): Unit { val xs = listOf(7, 9); observe(id(xs)); consume(xs) }";
    let unit = UnitSource::analyze("list-borrow-handoff.ko", source).unwrap();
    unit.assert_frontend_clean();
    let [handoff] = unit.ownership().borrow_results().call_uses() else {
        panic!("one synchronous handoff in the original Unit");
    };
    assert!(unit.ownership().borrow_results().range_uses().is_empty());
    assert_eq!(
        handoff.end_point(),
        lang_frontend::ownership_checking::UnitDropPoint::CallReturn(handoff.call())
    );

    let (program, entry) = unit
        .lower_entry(unit.declaration("entry", SymbolKind::Function))
        .unwrap();
    crate::ssa::verify::verify_program(&program).unwrap();
    let module = program.module(entry.module()).unwrap();
    let entry_body = module.function(entry).unwrap();
    let [owner] = entry_body
        .instructions
        .iter()
        .find_map(|inst| {
            matches!(inst.operation, Operation::ContainerConstruct { .. })
                .then_some(inst.results.as_slice())
        })
        .unwrap()
    else {
        panic!("one concrete backing owner");
    };
    let (source, returned, producer) = entry_body
        .instructions
        .iter()
        .find_map(|inst| {
            if let (Operation::BorrowCall { source, .. }, [EntityId::Loan(returned)]) =
                (&inst.operation, inst.results.as_slice())
            {
                Some((*source, *returned, inst.id.index()))
            } else {
                None
            }
        })
        .unwrap();
    assert_ne!(source, returned);
    let call = |name: &str, operand: EntityId| {
        entry_body
            .instructions
            .iter()
            .find_map(|inst| match &inst.operation {
                Operation::DirectCall {
                    callee, arguments, ..
                } if module.function(*callee).unwrap().name.contains(name)
                    && arguments == &[operand] =>
                {
                    Some(inst.id.index())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("{name} must receive {operand:?}"))
    };
    let end = |loan| {
        entry_body
            .instructions
            .iter()
            .find_map(|inst| {
                (inst.operation == Operation::BorrowEnd { loan }).then_some(inst.id.index())
            })
            .unwrap()
    };
    let observe = call("observe", EntityId::Loan(returned));
    let consume = call("consume", *owner);
    assert!(
        producer < observe
            && observe < end(returned)
            && end(returned) < end(source)
            && end(source) < consume
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let output = run_counted_allocations_in_order(&llvm, &[0]);
    assert_success(&output, b"borrowed\nmoved\n");
}

const EARLY_LIST_HANDOFF: &str = "fun id(xs: List<Int>): borrow List<Int> from xs = xs
        fun observe(xs: List<Int>, n: Int): Unit {
            if (xs.size == 2 && n == 1) { println(\"borrowed\") }
        }
        fun consume(own xs: List<Int>): Unit {
            if (xs.size == 2) { println(\"moved\") }
        }
        fun run(stop: Boolean): Unit {
            val xs = listOf(7, 9)
            observe(id(xs), if (stop) { return } else 1)
            consume(xs)
        }
        fun entry(): Unit { run(true); run(false) }";

#[test]
fn ordinary_list_borrow_handoff_retires_early_and_dispatches_normally() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;

    let unit = UnitSource::analyze("list-borrow-early-argument.ko", EARLY_LIST_HANDOFF)
        .expect("the exact early-return handoff passes frontend analysis");
    unit.assert_frontend_clean();
    let declaration = unit.declaration(
        "entry",
        lang_frontend::name_resolution::SymbolKind::Function,
    );
    let (program, entry) = unit
        .lower_entry(declaration)
        .expect("the sealed early retirement should allow the exact returning branch");
    crate::ssa::verify::verify_program(&program).unwrap();
    assert_early_handoff_ssa(&program, entry, true, OwnerInit::Construction);
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let output =
        crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(&llvm, &[0, 1]);
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"borrowed\nmoved\n");
}

#[path = "range_custody_leaf_reference/early_else.rs"]
mod early_else;
use early_else::{OwnerInit, assert_early_handoff_ssa};

#[test]
fn rooted_list_borrow_handoff_uses_strict_unit_facts() {
    use crate::ssa::{
        unit_lower::lower_owned_unit_with_entry,
        unit_lower_test_support::{declaration, parsed},
    };
    use lang_frontend::{
        name_resolution::{index_compilation_unit, resolve_compilation_unit_names},
        ownership_checking::{check_compilation_unit_ownership, owned_compilation_unit_view},
        type_checking::{check_compilation_unit_types, complete_compilation_unit_types},
    };

    let mut sources = SourceMap::new();
    let text = format!("package p\n{EARLY_LIST_HANDOFF}");
    let (source, file) = parsed(&mut sources, "p/early.ko", &text);
    let inputs = [SourceUnitInput::new("root", "p/early.ko", source, &file)];
    let (name_environment, type_environment) = standard_environments();
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &name_environment)
        .unwrap()
        .validate()
        .unwrap();
    let raw = check_compilation_unit_types(&sources, &inputs, &names, &type_environment).unwrap();
    complete_compilation_unit_types(&sources, &inputs, &names, &type_environment, &raw).unwrap();
    let typed = raw.validate().unwrap();
    let ownership =
        check_compilation_unit_ownership(&sources, &inputs, &names, &type_environment, &typed)
            .unwrap()
            .validate()
            .unwrap();
    let unit = owned_compilation_unit_view(
        &sources,
        &inputs,
        &names,
        &type_environment,
        &typed,
        &ownership,
    )
    .unwrap();
    let (program, entry) =
        lower_owned_unit_with_entry(&unit, declaration(&names, "p", "entry")).unwrap();
    crate::ssa::verify::verify_program(&program).unwrap();
    assert_early_handoff_ssa(&program, entry, true, OwnerInit::Construction);
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let output =
        crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(&llvm, &[0, 1]);
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"borrowed\nmoved\n");
}

#[test]
fn named_borrow_result_feeds_a_short_range_until_the_consumer_returns() {
    assert_borrow_source_survives_range(false, false);
}

#[test]
fn named_range_binding_keeps_the_producer_source_alive_until_after_its_own_end() {
    assert_borrow_source_survives_range(true, false);
}

#[test]
fn inline_borrow_result_feeds_temporary_range_without_losing_custody() {
    assert_borrow_source_survives_range(false, true);
}

fn assert_borrow_source_survives_range(named_range: bool, inline: bool) {
    use crate::{
        native_tests::boxed_enum_tests::{assert_success, run_counted_allocations_in_order},
        ssa::{
            model::{EntityId, Operation},
            unit_lower::lower_scalar_unit_with_entry,
            unit_lower_test_support::{analyze, declaration, parsed},
            verify::verify_program,
        },
    };
    use lang_frontend::type_checking::complete_compilation_unit_types;

    let text = "package p
        fun id(xs: List<Int>): borrow List<Int> from xs = xs
        fun read(v: View<Int>): Unit { for (item in v) { if (item == 7) { println(\"range\") } else { println(\"wrong item\") } } }
        fun take(own xs: List<Int>): Unit { if (xs.size == 2) { println(\"moved\") } }
        fun entry(): Unit { val xs = listOf(7, 9); borrow val backing = id(xs); read(rangeView(backing, 0, 1)); take(xs) }";
    let immediate = "read(rangeView(backing, 0, 1))";
    let range = if inline {
        "rangeView(id(xs), 0, 1)"
    } else {
        "rangeView(backing, 0, 1)"
    };
    let (text, read) = if inline {
        (
            text.replace("borrow val backing = id(xs); ", "")
                .replace(immediate, "read(rangeView(id(xs), 0, 1))"),
            "read(rangeView(id(xs), 0, 1))",
        )
    } else if named_range {
        (
            text.replace(
                immediate,
                "borrow val part = rangeView(backing, 0, 1); read(part)",
            ),
            "read(part)",
        )
    } else {
        (text.to_owned(), immediate)
    };
    let mut sources = SourceMap::new();
    let (source, file) = parsed(&mut sources, "p/short-range-source.ko", &text);
    let (environment, mut types) = standard_environments();
    types.authorize_range_source(&sources, source).unwrap();
    for input in [
        SourceUnitInput::new("root", "p/short-range-source.ko", source, &file),
        SourceUnitInput::memory_document(source, &file),
    ] {
        let inputs = [input];
        let (names, typed, owned) = analyze(&sources, &inputs, &environment, &types);
        complete_compilation_unit_types(&sources, &inputs, &names, &types, typed.types()).unwrap();
        let results = owned.ownership().borrow_results();
        assert!(results.call_uses().is_empty());
        if inline {
            let [usage] = results.range_uses() else {
                panic!("one actual continuation");
            };
            assert_eq!(
                usage.upstream_source_loan().unwrap().call(),
                usage.source_loan().argument()
            );
        }
        if named_range {
            let [backing, part] = results.bindings() else {
                panic!("one ordinary borrowed storage and one Range");
            };
            assert_eq!(part.parent(), Some(backing.binding()));
            assert_eq!(part.origin(), backing.origin());
            let [end_part, end_backing] = results.ends() else {
                panic!("exactly one retirement per binding");
            };
            assert_eq!(end_part.binding(), part.binding());
            assert_eq!(end_backing.binding(), backing.binding());
            assert_eq!(end_part.point(), end_backing.point());
            let lang_frontend::ownership_checking::UnitDropPoint::AfterStatement(point) =
                end_part.point()
            else {
                panic!("both releases follow the real last use");
            };
            assert_eq!(point.source_unit(), part.binding().source_unit());
            assert_eq!(
                sources.slice(
                    file.ast()
                        .statements()
                        .get(point.statement())
                        .unwrap()
                        .span()
                ),
                Ok(read)
            );
        }
        let (program, entry) = lower_scalar_unit_with_entry(
            &sources,
            &inputs,
            &names,
            &types,
            &typed,
            &owned,
            declaration(&names, "p", "entry"),
        )
        .unwrap();
        verify_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let body = module.function(entry).unwrap();
        let original = |spelling: &str| {
            body.instructions
                .iter()
                .find(|inst| {
                    sources.slice(inst.origin.span()) == Ok(spelling)
                        && matches!(
                            inst.operation,
                            Operation::ContainerConstruct { .. }
                                | Operation::BorrowCall { .. }
                                | Operation::RangeConstruct { .. }
                                | Operation::DirectCall { .. }
                        )
                })
                .unwrap()
        };
        let allocation = original("listOf(7, 9)");
        let [owner @ EntityId::Value(_)] = allocation.results.as_slice() else {
            panic!("one backing owner");
        };
        let producer = original("id(xs)");
        let Operation::BorrowCall {
            source: root_loan, ..
        } = producer.operation
        else {
            panic!("use producer's real imported loan");
        };
        let [EntityId::Loan(producer_result)] = producer.results.as_slice() else {
            panic!("one returned loan");
        };
        let range = original(range);
        assert!(
            matches!(range.operation, Operation::RangeConstruct { source, .. } if source == *producer_result)
        );
        let [EntityId::Value(view), EntityId::Loan(protection)] = range.results.as_slice() else {
            panic!("Range descriptor and shared protection");
        };
        let consumer = original(read);
        let Operation::DirectCall { arguments, .. } = &consumer.operation else {
            panic!("call consumes a borrowed descriptor, not its backing owner");
        };
        let [EntityId::Loan(metadata)] = arguments.as_slice() else {
            panic!("one metadata loan");
        };
        let after_call = &body.instructions[consumer.id.index() + 1..];
        let [end_metadata, end_range, end_producer, end_root, take] = after_call else {
            panic!("exact order of terminal operations: {after_call:?}");
        };
        assert_eq!(
            end_metadata.operation,
            Operation::BorrowEnd { loan: *metadata }
        );
        assert_eq!(
            end_range.operation,
            Operation::RangeEnd {
                view: *view,
                source: *protection
            }
        );
        assert_eq!(
            end_producer.operation,
            Operation::BorrowEnd {
                loan: *producer_result
            }
        );
        assert_eq!(end_root.operation, Operation::BorrowEnd { loan: root_loan });
        assert_eq!(take.id, original("take(xs)").id);
        assert!(
            matches!(&take.operation, Operation::DirectCall { arguments, .. } if arguments.as_slice() == [*owner])
        );

        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        let output = run_counted_allocations_in_order(&llvm, &[0]);
        assert_success(&output, b"range\nmoved\n");
    }
}

mod direct_iteration;
#[path = "range_custody_leaf_reference/standard_take.rs"]
mod standard_take;

#[test]
fn derived_standard_range_has_its_own_protection_after_retiring_parent_metadata() {
    assert_derived_standard_range(DerivedRangeMode::Named);
}

#[test]
fn anonymous_derived_range_retires_actual_parent_before_reading_child() {
    assert_derived_standard_range(DerivedRangeMode::Immediate);
}

#[test]
fn bound_anonymous_derived_range_keeps_child_through_second_read() {
    assert_derived_standard_range(DerivedRangeMode::Bound);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DerivedRangeMode {
    Named,
    Immediate,
    Bound,
}

fn assert_derived_standard_range(mode: DerivedRangeMode) {
    let anonymous = mode != DerivedRangeMode::Named;
    use crate::{
        native_tests::boxed_enum_tests::{assert_success, run_counted_allocations_in_order},
        ssa::{
            model::{EntityId, Operation},
            range_lowering_tests::unit_with_provider_order,
        },
    };
    let source = "package app
        import koven.algorithms.take
        fun id(xs: List<Int>): borrow List<Int> from xs = xs
        fun observe(v: View<Int>): Unit { for (item in v) { if (item == 7) { println(\"child\") } else { println(\"wrong item\") } } }
        fun consume(own xs: List<Int>): Unit { if (xs.size == 2) { println(\"moved\") } }
        fun main(): Unit { val xs = listOf(7, 9); borrow val backing = id(xs); borrow val first = take(backing, 2); borrow val child = take(first, 1); observe(child); consume(xs) }";
    let source = if anonymous {
        source.replace("import koven.algorithms.take", "import koven.algorithms.take\nimport koven.algorithms.drop")
            .replace("borrow val backing = id(xs); borrow val first = take(backing, 2); borrow val child = take(first, 1); observe(child)", if mode == DerivedRangeMode::Bound {
                "val n: Int = 2; borrow val child = drop(take(id(xs), n), 1); observe(child); observe(child)"
            } else {
                "val n: Int = 2; observe(drop(take(id(xs), n), 1))"
            })
            .replace("item == 7", "item == 9")
    } else {
        source.to_owned()
    };
    let (program, entry) = unit_with_provider_order(&source, "", true);
    let module = program.module(entry.module()).unwrap();
    let body = module.function(entry).unwrap();
    let (root, returned) = body
        .instructions
        .iter()
        .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (Operation::BorrowCall { source, .. }, [EntityId::Loan(returned)]) => {
                Some((*source, *returned))
            }
            _ => None,
        })
        .unwrap();
    let ranges = body
        .instructions
        .iter()
        .filter_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (
                Operation::RangeCall { source, .. },
                [EntityId::Value(view), EntityId::Loan(protection)],
            ) => Some((inst.id.index(), *source, *view, *protection)),
            _ => None,
        })
        .collect::<Vec<_>>();
    let [
        (_, original, first, first_protection),
        (made_child, metadata, child, child_protection),
    ] = ranges.as_slice()
    else {
        panic!("one parent and one child");
    };
    assert_eq!(*original, returned);
    assert_ne!(*first, *child);
    assert_ne!(*first_protection, *child_protection);
    let index = |operation: Operation| {
        let occurrences = body
            .instructions
            .iter()
            .filter(|i| i.operation == operation)
            .collect::<Vec<_>>();
        let [only] = occurrences.as_slice() else {
            panic!("expected once: {operation:?}");
        };
        only.id.index()
    };
    let (metadata_index, place) = body
        .instructions
        .iter()
        .find_map(|inst| {
            if let (Operation::BorrowBegin { place, .. }, [EntityId::Loan(loan)]) =
                (&inst.operation, inst.results.as_slice())
                && loan == metadata
            {
                Some((inst.id.index(), *place))
            } else {
                None
            }
        })
        .unwrap();
    let first_place = body
        .instructions
        .iter()
        .find(|inst| inst.results.as_slice() == [EntityId::Place(place)])
        .unwrap();
    assert_eq!(
        first_place.operation,
        Operation::RootPlace { owner: *first }
    );
    assert!(first_place.id.index() < metadata_index && metadata_index < *made_child);
    let releases = [
        *made_child,
        index(Operation::BorrowEnd { loan: *metadata }),
        index(Operation::RangeEnd {
            view: *first,
            source: *first_protection,
        }),
        index(Operation::BorrowEnd { loan: returned }),
        index(Operation::BorrowEnd { loan: root }),
        index(Operation::RangeEnd {
            view: *child,
            source: *child_protection,
        }),
    ];
    assert!(
        releases.windows(2).all(|pair| pair[0] < pair[1]),
        "{releases:?}"
    );
    if anonymous {
        let producers = body
            .instructions
            .iter()
            .filter_map(|inst| {
                let Operation::RangeCall { callee, .. } = inst.operation else {
                    return None;
                };
                let value = module.function(callee).unwrap();
                assert_ne!(
                    value.origin.span().source_id(),
                    body.origin.span().source_id()
                );
                Some(value.name.as_str())
            })
            .collect::<Vec<_>>();
        let [take, drop] = producers.as_slice() else {
            panic!("real standard producer calls");
        };
        assert!(take.contains("take") && drop.contains("drop"));
        let calls = body
            .instructions
            .iter()
            .filter_map(|inst| {
                if let Operation::DirectCall {
                    callee, arguments, ..
                } = &inst.operation
                {
                    Some((
                        inst.id.index(),
                        module.function(*callee).unwrap().name.as_str(),
                        arguments,
                    ))
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        let [reads @ .., (moved, consumer, value)] = calls.as_slice() else {
            panic!("read the actual child and move the root");
        };
        assert!(consumer.contains("consume"));
        assert_eq!(
            reads.len(),
            if mode == DerivedRangeMode::Bound {
                2
            } else {
                1
            }
        );
        let [EntityId::Value(owner)] = value.as_slice() else {
            panic!("move actual List owner");
        };
        let root_owner = |loan| {
            let place = body
                .instructions
                .iter()
                .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                    (Operation::BorrowBegin { place, .. }, [EntityId::Loan(actual)])
                        if *actual == loan =>
                    {
                        Some(*place)
                    }
                    _ => None,
                })
                .unwrap();
            body.instructions
                .iter()
                .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                    (Operation::RootPlace { owner }, [EntityId::Place(actual)])
                        if *actual == place =>
                    {
                        Some(*owner)
                    }
                    _ => None,
                })
                .unwrap()
        };
        for (observed, name, args) in reads {
            assert!(name.contains("observe"));
            let [EntityId::Loan(child_metadata)] = args.as_slice() else {
                panic!("read real child metadata");
            };
            assert_eq!(root_owner(*child_metadata), *child);
            assert!(releases[4] < *observed && *observed < releases[5]);
        }
        assert_eq!(root_owner(root), *owner);
        assert!(releases[5] < *moved);
    }
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let output = run_counted_allocations_in_order(&llvm, &[0]);
    if mode == DerivedRangeMode::Bound {
        assert_success(&output, b"child\nchild\nmoved\n");
    } else {
        assert_success(&output, b"child\nmoved\n");
    }
}

#[test]
fn sibling_inline_standard_ranges_retain_independent_loans_on_the_same_root() {
    use crate::{
        native_tests::boxed_enum_tests::{assert_success, run_counted_allocations_in_order},
        ssa::{
            model::{EntityId, Operation},
            range_lowering_tests::unit_with_provider_order,
        },
    };
    let source = "package app
        import koven.algorithms.take
        import koven.algorithms.drop
        fun id(xs: List<Int>): borrow List<Int> from xs = xs
        fun observe(v: View<Int>): Unit { for (item in v) { if (item == 7) { println(\"first\") } else { println(\"second\") } } }
        fun consume(own xs: List<Int>): Unit { if (xs.size == 2) { println(\"moved\") } }
        fun main(): Unit {
            val xs = listOf(7, 9)
            borrow val first = take(id(xs), 1)
            borrow val second = drop(id(xs), 1)
            observe(first)
            observe(second)
            consume(xs)
        }";
    let (program, entry) = unit_with_provider_order(source, "", true);
    let module = program.module(entry.module()).unwrap();
    let body = module.function(entry).unwrap();
    let borrows = body
        .instructions
        .iter()
        .filter_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (Operation::BorrowCall { source, .. }, [EntityId::Loan(result)]) => {
                Some((inst.id.index(), *source, *result))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let ranges = body
        .instructions
        .iter()
        .filter_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (
                Operation::RangeCall { source, callee, .. },
                [EntityId::Value(view), EntityId::Loan(protect)],
            ) => Some((inst.id.index(), *source, *callee, *view, *protect)),
            _ => None,
        })
        .collect::<Vec<_>>();
    let [
        (id_first, root_first, loan_first),
        (id_second, root_second, loan_second),
    ] = borrows.as_slice()
    else {
        panic!("exactly two producer deliveries");
    };
    let [
        (take, take_source, take_fn, first, first_protect),
        (drop, drop_source, drop_fn, second, second_protect),
    ] = ranges.as_slice()
    else {
        panic!("each descriptor owns a separate protection");
    };
    assert!(*id_first < *take && *take < *id_second && *id_second < *drop);
    assert_eq!(take_source, loan_first);
    assert_eq!(drop_source, loan_second);
    assert_ne!(first_protect, second_protect);
    assert!(module.function(*take_fn).unwrap().name.contains("take"));
    assert!(module.function(*drop_fn).unwrap().name.contains("drop"));
    let index = |op: Operation| {
        let [only] = body
            .instructions
            .iter()
            .filter(|inst| inst.operation == op)
            .collect::<Vec<_>>()[..]
        else {
            panic!("exactly one retirement for {op:?}");
        };
        only.id.index()
    };
    let mut calls = body.instructions.iter().filter_map(|inst| {
        let Operation::DirectCall { callee, .. } = inst.operation else {
            return None;
        };
        Some((
            inst.id.index(),
            module.function(callee).unwrap().name.as_str(),
        ))
    });
    let (first_read, first_name) = calls.next().unwrap();
    let (second_read, second_name) = calls.next().unwrap();
    let (owner_move, owner_name) = calls.next().unwrap();
    assert!(calls.next().is_none());
    assert!(
        first_name.contains("observe")
            && second_name.contains("observe")
            && owner_name.contains("consume")
    );
    assert_ne!(root_first, root_second);
    assert_ne!(loan_first, loan_second);
    let sequence = [
        *drop,
        first_read,
        index(Operation::RangeEnd {
            view: *first,
            source: *first_protect,
        }),
        index(Operation::BorrowEnd { loan: *loan_first }),
        index(Operation::BorrowEnd { loan: *root_first }),
        second_read,
        index(Operation::RangeEnd {
            view: *second,
            source: *second_protect,
        }),
        index(Operation::BorrowEnd { loan: *loan_second }),
        index(Operation::BorrowEnd { loan: *root_second }),
        owner_move,
    ];
    assert!(
        sequence.windows(2).all(|pair| pair[0] < pair[1]),
        "{sequence:?}"
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    assert_success(
        &run_counted_allocations_in_order(&llvm, &[0]),
        b"first\nsecond\nmoved\n",
    );
}

#[test]
fn anonymous_derived_range_keeps_unproved_source_and_owner_moves_closed() {
    use crate::native_tests::boxed_enum_tests::unit_source::{SourceRejectionKind, UnitSource};
    let std = include_str!("../../../../lang-std/koven/algorithms/ranges.ko")
        .strip_prefix("package koven.algorithms\n")
        .unwrap();
    for body in [
        "val n: Int = 2; readAndMove(drop(take(id(xs), n), 1), xs)",
        "var n: Int = 2; observe(drop(take(id(xs), n), 1))",
        "val n: Int = 2; observe(drop(drop(take(id(xs), n), 1), 1))",
    ] {
        let source = format!(
            "{std}
            fun id(xs: List<Int>): borrow List<Int> from xs = xs
            fun observe(v: View<Int>): Unit {{}}
            fun readAndMove(v: View<Int>, own xs: List<Int>): Unit {{}}
            fun entry(): Unit {{ val xs = listOf(7,9); {body} }}"
        );
        let rejection = UnitSource::analyze_with_type_environment(
            "anonymous-derived-range-negative.ko",
            &source,
            |sources, source, types| {
                types.authorize_range_source(sources, source).unwrap();
                types
                    .authorize_range_extension_source(sources, source)
                    .unwrap();
            },
        )
        .err()
        .expect("the unsupported composition must remain closed");
        assert!(matches!(rejection.kind, SourceRejectionKind::Diagnostics));
        assert!(
            rejection
                .report
                .diagnostics
                .iter()
                .any(|(stage, diagnostic)| {
                    let span = diagnostic.primary_span();
                    *stage == "ownership"
                        && diagnostic.code().to_string() == "L0164"
                        && &source[span.start()..span.end()] == "id(xs)"
                }),
            "{body}: {rejection:?}"
        );
    }
}

#[test]
fn bound_anonymous_derived_range_rejects_moving_the_still_borrowed_root() {
    use crate::native_tests::boxed_enum_tests::unit_source::{SourceRejectionKind, UnitSource};
    let std = include_str!("../../../../lang-std/koven/algorithms/ranges.ko")
        .strip_prefix("package koven.algorithms\n")
        .unwrap();
    for (body, code, fragment) in [
        (
            "val n: Int = 2; borrow val child = drop(take(id(xs), n), 1); observe(child); consume(xs); observe(child)",
            "L0135",
            "xs",
        ),
        (
            "var n: Int = 2; borrow val child = drop(take(id(xs), n), 1); observe(child)",
            "L0164",
            "id(xs)",
        ),
        (
            "val n: Int = 2; borrow val child = drop(drop(take(id(xs), n), 1), 1); observe(child)",
            "L0164",
            "id(xs)",
        ),
    ] {
        let source = format!(
            "{std}
            fun id(xs: List<Int>): borrow List<Int> from xs = xs
            fun observe(v: View<Int>): Unit {{}}
            fun consume(own xs: List<Int>): Unit {{}}
            fun entry(): Unit {{ val xs = listOf(7,9); {body} }}"
        );
        let rejection = UnitSource::analyze_with_type_environment(
            "bound-anonymous-derived-range-negative.ko",
            &source,
            |sources, source, types| {
                types.authorize_range_source(sources, source).unwrap();
                types
                    .authorize_range_extension_source(sources, source)
                    .unwrap();
            },
        )
        .err()
        .expect("the unsupported composition must remain closed");
        assert!(matches!(rejection.kind, SourceRejectionKind::Diagnostics));
        assert!(
            rejection
                .report
                .diagnostics
                .iter()
                .any(|(stage, diagnostic)| {
                    let span = diagnostic.primary_span();
                    *stage == "ownership"
                        && diagnostic.code().to_string() == code
                        && &source[span.start()..span.end()] == fragment
                }),
            "{body}: {rejection:?}"
        );
    }
}

#[test]
fn synchronous_range_pair_retires_both_actual_backings_after_observing() {
    use crate::{
        native_tests::boxed_enum_tests::{assert_success, run_counted_allocations},
        ssa::{
            model::{EntityId, Operation},
            range_lowering_tests::unit_with_provider_order,
        },
    };

    let source = "package app
        import koven.algorithms.take
        fun id(xs: List<String>): borrow List<String> from xs = xs
        fun compare(a: View<String>, b: View<String>): Unit {
            for (item in a) { println(item) }
            for (item in b) { println(item) }
        }
        fun main(): Unit {
            val left = listOf(\"left\".clone())
            val right = listOf(\"right\".clone())
            compare(take(id(left), 1), take(id(right), 1))
        }";
    let (program, entry) = unit_with_provider_order(source, "", true);
    let module = program.module(entry.module()).unwrap();
    let body = module.function(entry).unwrap();
    let owners = body
        .instructions
        .iter()
        .filter_map(|inst| {
            matches!(inst.operation, Operation::ContainerConstruct { .. })
                .then(|| inst.results[0])
        })
        .collect::<Vec<_>>();
    let borrows = body
        .instructions
        .iter()
        .filter_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (Operation::BorrowCall { source, .. }, [EntityId::Loan(result)]) => {
                Some((*source, *result))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let ranges = body
        .instructions
        .iter()
        .filter_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (
                Operation::RangeCall { callee, source, .. },
                [EntityId::Value(view), EntityId::Loan(kept)],
            ) => {
                let producer = module.function(*callee).unwrap();
                assert!(producer.name.contains("take"));
                assert_ne!(
                    producer.origin.span().source_id(),
                    body.origin.span().source_id()
                );
                Some((*source, *view, *kept))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let [call] = body
        .instructions
        .iter()
        .filter(|inst| matches!(inst.operation, Operation::DirectCall { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual synchronous consumer");
    };
    let Operation::DirectCall {
        callee, arguments, ..
    } = &call.operation
    else {
        unreachable!()
    };
    assert!(module.function(*callee).unwrap().name.contains("compare"));
    assert_eq!(
        (owners.len(), borrows.len(), ranges.len(), arguments.len()),
        (2, 2, 2, 2)
    );
    assert_ne!(owners[0], owners[1]);
    let root_of = |target| {
        let place = body
            .instructions
            .iter()
            .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (Operation::BorrowBegin { place, .. }, [EntityId::Loan(loan)])
                    if *loan == target =>
                {
                    Some(*place)
                }
                _ => None,
            })
            .unwrap();
        body.instructions
            .iter()
            .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (Operation::RootPlace { owner }, [EntityId::Place(p)]) if *p == place => {
                    Some(*owner)
                }
                _ => None,
            })
            .unwrap()
    };
    let position = |operation| {
        let [found] = body
            .instructions
            .iter()
            .filter(|inst| inst.operation == operation)
            .collect::<Vec<_>>()[..]
        else {
            panic!("expected exactly one {operation:?}");
        };
        found.id.index()
    };
    for i in 0..2 {
        let (root, returned) = borrows[i];
        let (range_source, view, protection) = ranges[i];
        let EntityId::Value(owner) = owners[i] else {
            panic!("real allocated List");
        };
        let EntityId::Loan(metadata) = arguments[i] else {
            panic!("real metadata borrow");
        };
        assert_eq!(range_source, returned);
        assert_eq!(root_of(root), owner);
        assert_eq!(root_of(metadata), view);
        let order = [
            call.id.index(),
            position(Operation::BorrowEnd { loan: metadata }),
            position(Operation::RangeEnd {
                view,
                source: protection,
            }),
            position(Operation::BorrowEnd { loan: returned }),
            position(Operation::BorrowEnd { loan: root }),
            position(Operation::Drop { owner }),
        ];
        assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{order:?}");
    }
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let output = run_counted_allocations(&llvm, 4);
    assert_success(&output, b"left\nright\n");
}

#[test]
fn synchronous_range_pair_does_not_claim_aliases_or_unproved_operands() {
    use crate::native_tests::boxed_enum_tests::unit_source::{SourceRejectionKind, UnitSource};
    let std = include_str!("../../../../lang-std/koven/algorithms/ranges.ko")
        .strip_prefix("package koven.algorithms\n")
        .unwrap();
    for body in [
        "compare(take(id(left), 1), take(id(left), 1))",
        "var n: Int = 1; compare(take(id(left), 1), take(id(right), n))",
        "triple(take(id(left), 1), take(id(right), 1), take(id(third), 1))",
    ] {
        let source = format!("{std}
            fun id(xs: List<Int>): borrow List<Int> from xs = xs
            fun compare(a: View<Int>, b: View<Int>): Unit {{}}
            fun triple(a: View<Int>, b: View<Int>, c: View<Int>): Unit {{}}
            fun main(): Unit {{ val left=listOf(7); val right=listOf(9); val third=listOf(11); {body} }}");
        let rejected = UnitSource::analyze_with_type_environment(
            "range-pair-negative.ko",
            &source,
            |sources, source, types| {
                types.authorize_range_source(sources, source).unwrap();
                types
                    .authorize_range_extension_source(sources, source)
                    .unwrap();
            },
        )
        .err()
        .expect("the independent-source proof must remain exact");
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
                        && &source[span.start()..span.end()] == "id(left)"
                }),
            "{body}: {rejected:?}"
        );
    }
}
