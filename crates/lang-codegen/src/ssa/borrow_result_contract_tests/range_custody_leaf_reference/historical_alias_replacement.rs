use super::direct_iteration::transported_from;
use crate::ssa::{
    model::{BlockId, EntityId, FunctionId, Operation, Program, TerminatorKind},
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
    assert_actual_owners(SOURCE, &program, entry);
}

#[test]
fn recovered_historical_alias_replacement_in_memory_document() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    use lang_frontend::name_resolution::{SourceUnitKey, SymbolKind};

    let provider = include_str!("../../../../../lang-std/koven/algorithms/ranges.ko")
        .strip_prefix("package koven.algorithms\n")
        .unwrap();
    // Preserve the complete consumer body. Only the two rooted module directives
    // disappear, and the same trusted provider is now in the single document.
    let consumer = SOURCE
        .strip_prefix("package app\n        import koven.algorithms.take\n")
        .unwrap();
    let source = format!("{provider}\n{consumer}");
    let analysis = UnitSource::analyze_with_type_environment(
        "trusted.ko",
        &source,
        |sources, id, types| {
            types.authorize_range_source(sources, id).unwrap();
            types.authorize_range_extension_source(sources, id).unwrap();
        },
    )
    .unwrap();
    analysis.assert_frontend_clean();
    let [document] = analysis.names().names().index().source_units() else {
        panic!("one MemoryDocument for the provider and consumer");
    };
    assert_eq!(document.key(), &SourceUnitKey::MemoryDocument);
    assert_eq!(
        analysis.sources().source_text(document.source_id()).unwrap(),
        source
    );
    let (program, entry) = analysis
        .lower_entry(analysis.declaration("main", SymbolKind::Function))
        .unwrap_or_else(|error| {
            panic!(
                "{error:?}: {:?}",
                error.span.and_then(|span| analysis.sources().slice(span).ok())
            )
        });
    verify_program(&program).unwrap();
    assert_actual_owners(&source, &program, entry);
}

fn assert_actual_owners(source_text: &str, program: &Program, entry: FunctionId) {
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
    let [(first, _), (second, _)] = rhs.as_slice() else {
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
    let [drop] = body
        .instructions
        .iter()
        .filter(|inst| {
            matches!(inst.operation, Operation::Drop { owner }
            if transported_from(body, EntityId::Value(owner), old.results[0]))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one declaration-time Drop of the actual old spare, no arm cleanup");
    };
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
            let exclusively_reaches = |from, selected, other| {
                reachable(from, selected) && !reachable(from, other)
            };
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
    assert!(dom[split.id.index()].contains(&drop.block.index()));
    for formed in [*first, *second] {
        assert_ne!(drop.block, formed.block);
        assert!(dom[formed.block.index()].contains(&drop.block.index()));
    }
    if old.block == drop.block {
        assert!(old.id < drop.id);
    } else {
        assert!(dom[drop.block.index()].contains(&old.block.index()));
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
    assert_eq!(end.block, backing.block);
    assert_eq!(backing.block, spare.block);
    assert!(end.id < backing.id && backing.id < spare.id);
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
    assert!(transported_from(body, EntityId::Value(alias_root), *range_view));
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
