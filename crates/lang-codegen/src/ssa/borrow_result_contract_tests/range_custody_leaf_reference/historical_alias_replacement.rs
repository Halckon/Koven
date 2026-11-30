use super::direct_iteration::transported_from;
use crate::ssa::{
    model::{BlockId, EntityId, FunctionId, Instruction, Operation, Program, TerminatorKind},
    range_lowering_tests::unit_with_provider_order,
    verify::{compute_dominators, verify_program},
};

const SOURCE: &str = r#"package app
        import koven.algorithms.take
        fun id(xs: List<String>): borrow List<String> from xs = xs
        fun observe(v: View<String>): Unit { for (item in v) { println(item) } }
        fun inspect(xs: List<String>): Unit { for (item in xs) { println(item) } }
        fun consume(own xs: List<String>): Unit {}
        fun refreshed(v: View<String>, word: String): List<String> { for (item in v) { println(item) }; return listOf(word.clone()) }
        fun run(flag: Boolean): Unit {
            val backing = listOf("backing".clone())
            var spare = listOf("old".clone())
            borrow val part = take(backing, 1); borrow val alias = part
            if (flag) { spare = refreshed(alias, "then") } else { spare = refreshed(alias, "else") }
            observe(alias)
            inspect(spare)
            consume(backing)
            consume(spare)
        }
        fun main(): Unit { run(true); run(false) }"#;
#[test]
fn recovered_historical_alias_rhs_overwrites_both_live_owner_arms() {
    let (program, entry) = unit_with_provider_order(SOURCE, "", true);
    assert_actual_owners(SOURCE, &program, entry, false);
}

#[test]
fn recovered_historical_alias_replacement_in_memory_document() {
    let consumer = SOURCE
        .strip_prefix("package app\n        import koven.algorithms.take\n")
        .unwrap();
    assert_memory_document(consumer, false);
}

const LIVE_OLD_SOURCE: &str = r#"fun observe(v: View<String>): Unit { for (item in v) { println(item) } }
fun inspect(xs: List<String>): Unit { for (item in xs) { println(item) } }
fun consume(own xs: List<String>): Unit {}
fun refreshed(v: View<String>, old: List<String>, word: String): List<String> {
    observe(v)
    inspect(old)
    return listOf(word.clone())
}
fun run(flag: Boolean): Unit {
    val backing = listOf("backing".clone())
    var spare = listOf("old".clone())
    block {
        borrow val part = take(backing, 1); borrow val alias = part
        if (flag) { spare = refreshed(alias, spare, "then") } else { spare = refreshed(alias, spare, "else") }
        observe(alias)
        inspect(spare)
    }
    consume(backing)
    consume(spare)
}
fun main(): Unit { run(true); run(false) }"#;

#[test]
fn actual_old_spare_borrow_in_each_range_rhs_lowers_in_memory_document() {
    assert_memory_document(LIVE_OLD_SOURCE, true);
}

#[test]
fn actual_old_spare_borrow_in_rooted_unit_requires_the_exact_normal_sibling() {
    use crate::ssa::unit_lower_test_support::{analyze, declaration, parsed};
    use lang_frontend::{
        name_resolution::{SourceUnitInput, SourceUnitKey, UnitSymbolId},
        ownership_checking::UnitPreflightFacts,
        source::SourceMap,
        type_checking::{UnitExpressionId, standard_environments},
    };

    let tail = "        inspect(spare)\n    }\n    consume(backing)\n    consume(spare)";
    assert_eq!(LIVE_OLD_SOURCE.matches(tail).count(), 1);
    for (case, replacement) in [
        ("normal", tail),
        (
            "interposed shared read",
            "        inspect(spare)\n    }\n    inspect(backing)\n    consume(backing)\n    consume(spare)",
        ),
        (
            "foreign original owner first",
            "        inspect(spare)\n    }\n    consume(spare)\n    consume(backing)",
        ),
        (
            "terminal explicit block",
            "        inspect(spare)\n        return\n    }",
        ),
    ] {
        let mut sources = SourceMap::new();
        let consumer_text = format!(
            "package app\nimport koven.algorithms.take\n{}",
            LIVE_OLD_SOURCE.replacen(tail, replacement, 1)
        );
        let (provider_id, provider) = parsed(
            &mut sources,
            "ranges.ko",
            include_str!("../../../../../lang-std/koven/algorithms/ranges.ko"),
        );
        let (consumer_id, consumer) = parsed(&mut sources, "main.ko", &consumer_text);
        // Consumer-first inputs match the ordinary Rooted test's reversed layout.
        let inputs = [
            SourceUnitInput::new("app", "app/main.ko", consumer_id, &consumer),
            SourceUnitInput::new("std", "koven/algorithms/ranges.ko", provider_id, &provider),
        ];
        let (environment, mut types) = standard_environments();
        types.authorize_range_source(&sources, provider_id).unwrap();
        types
            .authorize_range_extension_source(&sources, provider_id)
            .unwrap();
        // Every negative must parse, type-check and pass ownership; it is an
        // ordinary provider authority negative, not an invalid source test.
        let (names, typed, owned) = analyze(&sources, &inputs, &environment, &types);
        let units = names.names().index().source_units();
        assert_eq!(units.len(), 2, "{case}");
        assert!(
            units
                .iter()
                .all(|unit| matches!(unit.key(), SourceUnitKey::Rooted { .. })),
            "{case}"
        );
        let unit = units
            .iter()
            .find(|unit| unit.source_id() == consumer_id)
            .unwrap()
            .id();
        let resolve = names.names().source_units()[unit.index()].resolution();
        let symbol = |spelling| {
            let [row] = resolve
                .symbols()
                .iter()
                .filter(|row| row.name() == spelling)
                .collect::<Vec<_>>()[..]
            else {
                panic!("{case}: one real qualified symbol for {spelling}");
            };
            UnitSymbolId::new(unit, row.id())
        };
        let if_text = r#"if (flag) { spare = refreshed(alias, spare, "then") } else { spare = refreshed(alias, spare, "else") }"#;
        let [control] = consumer
            .ast()
            .expressions()
            .iter()
            .filter_map(|(id, node)| (sources.slice(node.span()).unwrap() == if_text).then_some(id))
            .collect::<Vec<_>>()[..]
        else {
            panic!("{case}: one actual replacement If");
        };
        let control = UnitExpressionId::new(unit, control);
        let (child, parent) = (symbol("alias"), symbol("part"));
        let authorities = owned.ownership().alias_range_replacement_controls();
        if case != "normal" {
            assert!(
                authorities.is_empty(),
                "{case}: no authority for {child:?}, {parent:?} or any other binding, got {authorities:?}"
            );
            continue;
        }
        assert_eq!(authorities.len(), 2);
        assert_eq!(authorities.get(&child), Some(&control));
        assert_eq!(authorities.get(&parent), Some(&control));
        let (program, entry) = crate::ssa::unit_lower::lower_scalar_unit_with_entry(
            &sources,
            &inputs,
            &names,
            &types,
            &typed,
            &owned,
            declaration(&names, "app", "main"),
        )
        .unwrap_or_else(|error| {
            panic!(
                "{error:?}: {:?}",
                error.span.and_then(|span| sources.slice(span).ok())
            )
        });
        verify_program(&program).unwrap();
        assert_actual_owners(&consumer_text, &program, entry, true);
    }
}

#[test]
fn actual_old_spare_borrow_in_each_range_rhs_releases_exact_native_owners() {
    use crate::native_tests::boxed_enum_tests::{assert_success, run_counted_allocations_in_order};

    let source = format!("package app\nimport koven.algorithms.take\n{LIVE_OLD_SOURCE}");
    let (program, entry) = unit_with_provider_order(&source, "", true);
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    // Each run allocates the text and buffer of backing, old, then the selected
    // replacement. A List drops its element before releasing the buffer.
    let release_order = [2, 3, 0, 1, 4, 5, 8, 9, 6, 7, 10, 11];
    let run = run_counted_allocations_in_order(&llvm, &release_order);
    assert_success(
        &run,
        b"backing\nold\nbacking\nthen\nbacking\nold\nbacking\nelse\n",
    );
}

fn assert_memory_document(consumer: &str, reads_old: bool) {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    use lang_frontend::name_resolution::{SourceUnitKey, SymbolKind};

    let provider = include_str!("../../../../../lang-std/koven/algorithms/ranges.ko")
        .strip_prefix("package koven.algorithms\n")
        .unwrap();
    let source = format!("{provider}\n{consumer}");
    let analysis =
        UnitSource::analyze_with_type_environment("trusted.ko", &source, |sources, id, types| {
            types.authorize_range_source(sources, id).unwrap();
            types.authorize_range_extension_source(sources, id).unwrap();
        })
        .unwrap();
    analysis.assert_frontend_clean();
    let [document] = analysis.names().names().index().source_units() else {
        panic!("one MemoryDocument for the provider and consumer");
    };
    assert_eq!(document.key(), &SourceUnitKey::MemoryDocument);
    assert_eq!(
        analysis
            .sources()
            .source_text(document.source_id())
            .unwrap(),
        source
    );
    let (program, entry) = analysis
        .lower_entry(analysis.declaration("main", SymbolKind::Function))
        .unwrap_or_else(|error| {
            panic!(
                "{error:?}: {:?}",
                error
                    .span
                    .and_then(|span| analysis.sources().slice(span).ok())
            )
        });
    verify_program(&program).unwrap();
    assert_actual_owners(&source, &program, entry, reads_old);
}

fn assert_actual_owners(source_text: &str, program: &Program, entry: FunctionId, reads_old: bool) {
    let module = program.module(entry.module()).unwrap();
    let body = module
        .functions
        .iter()
        .find(|f| f.name.split('.').any(|part| part == "run"))
        .unwrap();
    let named_calls = |name: &str| {
        body.instructions
            .iter()
            .filter_map(|inst| match &inst.operation {
                Operation::DirectCall {
                    callee, arguments, ..
                } if module
                    .function(*callee)
                    .unwrap()
                    .name
                    .split('.')
                    .any(|part| part == name) =>
                {
                    Some((inst, arguments))
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let rhs = named_calls("refreshed");
    let [(first, first_args), (second, second_args)] = rhs.as_slice() else {
        panic!("exact two RHS calls");
    };
    assert_ne!(first.block, second.block);
    let old_at = source_text.find(r#"listOf("old".clone())"#).unwrap();
    let [old] = body
        .instructions
        .iter()
        .filter(|instruction| {
            let span = instruction.origin.span();
            span.start() == old_at
                && span.end() == old_at + r#"listOf("old".clone())"#.len()
                && matches!(instruction.results.as_slice(), [EntityId::Value(_)])
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual old spare formation");
    };
    let old_drops = body
        .instructions
        .iter()
        .filter(|inst| {
            matches!(inst.operation, Operation::Drop { owner }
            if transported_from(body, EntityId::Value(owner), old.results[0]))
        })
        .collect::<Vec<_>>();
    let reachable = |start: BlockId, target: BlockId| {
        let mut pending = vec![start];
        let mut seen = std::collections::BTreeSet::new();
        while let Some(id) = pending.pop() {
            if id == target {
                return true;
            }
            if seen.insert(id) {
                pending.extend(
                    body.block(id)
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
    };
    let [split] = body
        .blocks
        .iter()
        .filter(|block| {
            let Some(TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            }) = block.terminator.as_ref().map(|term| &term.kind)
            else {
                return false;
            };
            let exclusively_reaches =
                |from, selected, other| reachable(from, selected) && !reachable(from, other);
            (exclusively_reaches(when_true.target, first.block, second.block)
                && exclusively_reaches(when_false.target, second.block, first.block))
                || (exclusively_reaches(when_true.target, second.block, first.block)
                    && exclusively_reaches(when_false.target, first.block, second.block))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual split into the two replacement calls");
    };
    let dom = compute_dominators(body);
    let ordered = |before: &Instruction, after: &Instruction| {
        if before.block == after.block {
            before.id < after.id
        } else {
            dom[after.block.index()].contains(&before.block.index())
        }
    };
    if reads_old {
        assert_eq!(old_drops.len(), 2);
        for (formed, args) in [(*first, first_args), (*second, second_args)] {
            let [_, EntityId::Loan(old_loan), _] = args.as_slice() else {
                panic!("each replacement reads the actual old owner through a synchronous loan");
            };
            let [borrow] = body
                .instructions
                .iter()
                .filter(|inst| {
                    matches!(inst.operation, Operation::BorrowBegin { .. })
                        && inst.results.as_slice() == [EntityId::Loan(*old_loan)]
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual old instance loan");
            };
            let Operation::BorrowBegin { place, .. } = borrow.operation else {
                unreachable!()
            };
            let [root] = body
                .instructions
                .iter()
                .filter_map(|inst| match &inst.operation {
                    Operation::RootPlace { owner }
                        if inst.results.as_slice() == [EntityId::Place(place)] =>
                    {
                        Some(*owner)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("read the old generation's actual root");
            };
            assert!(transported_from(
                body,
                EntityId::Value(root),
                old.results[0]
            ));
            let [loan_end] = body
                .instructions
                .iter()
                .filter(|inst| inst.operation == Operation::BorrowEnd { loan: *old_loan })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual old loan end");
            };
            let [drop] = old_drops
                .iter()
                .copied()
                .filter(|inst| inst.block == formed.block)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one old Drop in each RHS arm, not before the split");
            };
            assert!(
                ordered(borrow, formed) && ordered(formed, loan_end) && ordered(loan_end, drop)
            );
        }
    } else {
        let [drop] = old_drops.as_slice() else {
            panic!("one declaration-time Drop of the actual old spare, no arm cleanup");
        };
        assert!(dom[split.id.index()].contains(&drop.block.index()));
        for formed in [*first, *second] {
            assert_ne!(drop.block, formed.block);
            assert!(dom[formed.block.index()].contains(&drop.block.index()));
        }
        assert!(ordered(old, drop));
    }
    let observers = named_calls("observe");
    let [(observer, observer_args)] = observers.as_slice() else {
        panic!("one common observer");
    };
    let [end] = body
        .instructions
        .iter()
        .filter(|inst| matches!(inst.operation, Operation::RangeEnd { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual Range End");
    };
    assert_eq!(observer.block, end.block);
    assert!(observer.id < end.id);
    let moves = named_calls("consume");
    let [(backing, backing_args), (spare, spare_args)] = moves.as_slice() else {
        panic!("the two original owning calls");
    };
    assert!(ordered(end, backing) && ordered(backing, spare));
    let Operation::RangeEnd { view, source } = end.operation else {
        unreachable!()
    };
    let [producer] = body
        .instructions
        .iter()
        .filter(|inst| {
            matches!(inst.operation, Operation::RangeCall { callee, .. }
            if module.function(callee).unwrap().name.split('.').any(|part| part == "take"))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual standard RangeCall");
    };
    let [range_view, protecting] = producer.results.as_slice() else {
        panic!("actual RangeCall pair");
    };
    assert!(transported_from(body, EntityId::Value(view), *range_view));
    assert!(transported_from(body, EntityId::Loan(source), *protecting));
    let [observed_alias] = observer_args.as_slice() else {
        panic!("one actual shared argument to the common observer");
    };
    let [alias_place] = body
        .instructions
        .iter()
        .filter_map(|instruction| match &instruction.operation {
            Operation::BorrowBegin { place, .. }
                if matches!(instruction.results.as_slice(), [loan]
                    if transported_from(body, *observed_alias, *loan)) =>
            {
                Some(*place)
            }
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("the observed alias is formed by a real borrow of the Range descriptor");
    };
    let [alias_root] = body
        .instructions
        .iter()
        .filter_map(|instruction| match &instruction.operation {
            Operation::RootPlace { owner }
                if instruction.results.as_slice() == [EntityId::Place(alias_place)] =>
            {
                Some(*owner)
            }
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("the observed alias has one actual descriptor RootPlace");
    };
    assert!(transported_from(
        body,
        EntityId::Value(alias_root),
        *range_view
    ));
    let [alias_end] = body
        .instructions
        .iter()
        .filter(|instruction| {
            matches!(instruction.operation, Operation::BorrowEnd { loan }
                if EntityId::Loan(loan) == *observed_alias)
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("the actual observed alias loan ends once");
    };
    assert_eq!(alias_end.block, end.block);
    assert!(observer.id < alias_end.id && alias_end.id < end.id);
    let backing_text = r#"listOf("backing".clone())"#;
    let backing_at = source_text.find(backing_text).unwrap();
    let [initial_backing] = body
        .instructions
        .iter()
        .filter(|instruction| {
            let span = instruction.origin.span();
            span.start() == backing_at
                && span.end() == backing_at + backing_text.len()
                && matches!(instruction.results.as_slice(), [EntityId::Value(_)])
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual backing formation");
    };
    assert!(transported_from(
        body,
        backing_args[0],
        initial_backing.results[0]
    ));

    let inspections = named_calls("inspect");
    let [(_, inspect_args)] = inspections.as_slice() else {
        panic!("one common inspection of spare");
    };
    let [place] = body
        .instructions
        .iter()
        .filter_map(|inst| match &inst.operation {
            Operation::BorrowBegin { place, .. }
                if inst.results.as_slice() == inspect_args.as_slice() =>
            {
                Some(*place)
            }
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("inspection borrows the actual joined spare");
    };
    let [owner] = body
        .instructions
        .iter()
        .filter_map(|inst| match &inst.operation {
            Operation::RootPlace { owner }
                if inst.results.as_slice() == [EntityId::Place(place)] =>
            {
                Some(*owner)
            }
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("inspection has one actual spare RootPlace");
    };
    assert!(transported_from(
        body,
        spare_args[0],
        EntityId::Value(owner)
    ));
    let mut pending = vec![spare_args[0]];
    let mut seen = std::collections::BTreeSet::new();
    let mut leaves = std::collections::BTreeSet::new();
    while let Some(value) = pending.pop() {
        if !seen.insert(value) {
            continue;
        }
        let Some((target, slot)) = body.blocks.iter().find_map(|block| {
            Some((
                block.id,
                block.parameters.iter().position(|&param| param == value)?,
            ))
        }) else {
            leaves.insert(value);
            continue;
        };
        pending.extend(
            body.blocks
                .iter()
                .flat_map(|block| match block.terminator.as_ref().map(|t| &t.kind) {
                    Some(TerminatorKind::Branch(edge)) => [Some(edge), None],
                    Some(TerminatorKind::Conditional {
                        when_true,
                        when_false,
                        ..
                    }) => [Some(when_true), Some(when_false)],
                    _ => [None, None],
                })
                .flatten()
                .filter(|edge| edge.target == target)
                .map(|edge| edge.arguments[slot]),
        );
    }
    assert_eq!(
        leaves,
        [first.results[0], second.results[0]].into_iter().collect()
    );
    crate::llvm::render_verified_program_with_entry(program, entry).unwrap();
}

#[test]
fn lexical_range_owner_authority_isolated_on_colliding_rooted_source_ids() {
    use crate::ssa::unit_lower_test_support::{analyze, parsed};
    use lang_frontend::{
        name_resolution::{SourceUnitInput, UnitSymbolId},
        ownership_checking::UnitPreflightFacts,
        source::SourceMap,
        type_checking::{UnitExpressionId, standard_environments},
    };

    let mut sources = SourceMap::new();
    let (provider_id, provider) = parsed(
        &mut sources,
        "ranges.ko",
        include_str!("../../../../../lang-std/koven/algorithms/ranges.ko"),
    );
    let prefix = |package| format!("package {package}\nimport koven.algorithms.take\n");
    let tail = "    consume(backing)\n    consume(spare)";
    assert_eq!(LIVE_OLD_SOURCE.matches(tail).count(), 1);
    let foreign_tail = "    consume(spare)\n    consume(backing)";
    let (accepted_id, accepted) = parsed(
        &mut sources,
        "left.ko",
        &format!("{}{LIVE_OLD_SOURCE}", prefix("left")),
    );
    let (rejected_id, rejected) = parsed(
        &mut sources,
        "right.ko",
        &format!(
            "{}{}",
            prefix("right"),
            LIVE_OLD_SOURCE.replacen(tail, foreign_tail, 1),
        ),
    );
    let inputs = [
        SourceUnitInput::new("same-root", "right/main.ko", rejected_id, &rejected),
        SourceUnitInput::new(
            "same-root",
            "koven/algorithms/ranges.ko",
            provider_id,
            &provider,
        ),
        SourceUnitInput::new("same-root", "left/main.ko", accepted_id, &accepted),
    ];
    let (environment, mut types) = standard_environments();
    types.authorize_range_source(&sources, provider_id).unwrap();
    types
        .authorize_range_extension_source(&sources, provider_id)
        .unwrap();
    let (names, _, owned) = analyze(&sources, &inputs, &environment, &types);
    let identity = |id, ast: &lang_frontend::parser::ParsedFile| {
        let unit = names
            .names()
            .index()
            .source_units()
            .iter()
            .find(|unit| unit.source_id() == id)
            .unwrap()
            .id();
        let resolve = names.names().source_units()[unit.index()].resolution();
        let local = |name| {
            let [row] = resolve
                .symbols()
                .iter()
                .filter(|row| row.name() == name)
                .collect::<Vec<_>>()[..]
            else {
                panic!("unique source-local identity for {name}");
            };
            UnitSymbolId::new(unit, row.id())
        };
        let [control] = ast
            .ast()
            .expressions()
            .iter()
            .filter_map(|(id, node)| {
                sources
                    .slice(node.span())
                    .ok()
                    .is_some_and(|text| text.starts_with("if (flag) { spare = refreshed("))
                    .then_some(id)
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one original replacement If");
        };
        (
            [local("alias"), local("part")],
            UnitExpressionId::new(unit, control),
        )
    };
    let (left, left_control) = identity(accepted_id, &accepted);
    let (right, right_control) = identity(rejected_id, &rejected);
    for (accepted, rejected) in left.into_iter().zip(right) {
        assert_eq!(
            accepted.symbol(),
            rejected.symbol(),
            "real local symbol collision"
        );
        assert_ne!(accepted.source_unit(), rejected.source_unit());
    }
    assert_eq!(
        left_control.expression(),
        right_control.expression(),
        "real local expression collision"
    );
    assert_ne!(left_control.source_unit(), right_control.source_unit());

    let authorities = owned.ownership().alias_range_replacement_controls();
    assert_eq!(authorities.len(), 2);
    for binding in left {
        assert_eq!(authorities.get(&binding), Some(&left_control));
    }
    for binding in right {
        assert!(
            !authorities.contains_key(&binding),
            "foreign qualified binding"
        );
    }
}
