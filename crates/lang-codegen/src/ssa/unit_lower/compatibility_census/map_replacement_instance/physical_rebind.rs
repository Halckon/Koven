//! Follow the actual SSA entity identities of the two current-round environments.
//! Edge parameters are resolved from real edge arguments, never type equivalence.
use crate::ssa::model::{
    BlockId, ClosureCaptureOperand, Edge, EntityId, EntityType, Function, LoanKind, Module,
    Operation, Origin, PlaceAccess, SsaTypeKind, TerminatorKind,
};
use lang_frontend::source::Span;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn assert_same_round_replacement(
    module: &Module,
    function: &Function,
    spans: [Span; 2],
    if_span: Span,
    condition_span: Span,
) {
    assert_replacement(
        module,
        function,
        spans,
        false,
        None,
        false,
        Some((if_span, condition_span)),
    );
}

pub(super) fn assert_reverse_break_replacement(
    module: &Module,
    function: &Function,
    spans: [Span; 2],
    if_span: Span,
    condition_span: Span,
) {
    assert_replacement(
        module,
        function,
        spans,
        false,
        None,
        true,
        Some((if_span, condition_span)),
    );
}

pub(super) fn assert_continue_replacement(module: &Module, function: &Function, spans: [Span; 2]) {
    assert_replacement(module, function, spans, true, None, false, None);
}

pub(super) fn assert_return_replacement(
    module: &Module,
    function: &Function,
    spans: [Span; 2],
    return_span: Span,
) {
    assert_replacement(
        module,
        function,
        spans,
        false,
        Some(return_span),
        false,
        None,
    );
}

pub(super) fn assert_reverse_continue_replacement(
    module: &Module,
    function: &Function,
    spans: [Span; 2],
) {
    assert_replacement(module, function, spans, true, None, true, None);
}

pub(super) fn assert_reverse_return_replacement(
    module: &Module,
    function: &Function,
    spans: [Span; 2],
    return_span: Span,
) {
    assert_replacement(
        module,
        function,
        spans,
        false,
        Some(return_span),
        true,
        None,
    );
}

fn assert_replacement(
    module: &Module,
    function: &Function,
    spans: [Span; 2],
    continuing_transfer: bool,
    return_span: Option<Span>,
    reverse: bool,
    break_condition: Option<(Span, Span)>,
) {
    assert_eq!(
        break_condition.is_some(),
        !continuing_transfer && return_span.is_none()
    );
    let unique = |predicate: &dyn Fn(&Operation) -> bool| {
        let matching: Vec<_> = function
            .instructions
            .iter()
            .filter(|inst| predicate(&inst.operation))
            .collect();
        let [inst] = matching.as_slice() else {
            panic!("unique actual operation: {matching:?}")
        };
        *inst
    };
    let key = unique(&|op| matches!(op, Operation::MapIterationKeyLoan { .. }));
    let value = unique(&|op| matches!(op, Operation::MapIterationValueLoan { .. }));
    let Operation::MapIterationKeyLoan { source, cursor } = key.operation else {
        unreachable!()
    };
    assert_eq!(
        value.operation,
        Operation::MapIterationValueLoan { source, cursor }
    );
    let ([EntityId::Loan(key_loan)], [EntityId::Loan(value_loan)]) =
        (key.results.as_slice(), value.results.as_slice())
    else {
        panic!("actual component loans")
    };
    assert_ne!(key_loan, value_loan);
    assert_eq!(key.block, value.block);
    let header = unique(&|op| matches!(op, Operation::MapIterationHasNext { .. })).block;
    let break_selector = break_condition.map(|(if_span, condition_span)| {
        // The original second formal is the incoming Shared Boolean loan.
        let entry = function.block(function.entry_block().unwrap()).unwrap();
        let [_, incoming_flag @ EntityId::Loan(_)] = entry.parameters.as_slice() else {
            panic!("actual source-order ABI parameters");
        };
        let flag_ty = function.entity(*incoming_flag).unwrap().ty;
        let EntityType::Loan {
            kind: LoanKind::Shared,
            target: boolean,
        } = flag_ty
        else {
            panic!("incoming flag is Shared");
        };
        assert_eq!(module.type_kind(boolean), Some(&SsaTypeKind::Boolean));
        let [read] = function
            .instructions
            .iter()
            .filter(|inst| {
                inst.origin == Origin::Source(condition_span)
                    && matches!(inst.operation, Operation::Read { .. })
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual read of the authored condition");
        };
        let Operation::Read {
            source: PlaceAccess::Loan(flag),
        } = read.operation
        else {
            panic!("condition reads a Shared Boolean loan");
        };
        let [EntityId::Value(flag_value)] = read.results.as_slice() else {
            panic!("the actual Boolean branch operand");
        };
        assert_eq!(
            function.entity(EntityId::Value(*flag_value)).unwrap().ty,
            EntityType::Value(boolean)
        );
        // Trace the physical loan back through every incoming SSA edge, including
        // the loop backedge. Equal types alone cannot authenticate the flag.
        use crate::ssa::borrow_memory_test_support::borrowed_cleanup_carrier::{
            incoming, parameter,
        };
        let mut pending_flag = vec![EntityId::Loan(flag)];
        let mut visited_flag = BTreeSet::new();
        let mut flag_roots = BTreeSet::new();
        while let Some(entity) = pending_flag.pop() {
            if !visited_flag.insert(entity) {
                continue;
            }
            assert_eq!(function.entity(entity).unwrap().ty, flag_ty);
            if let Some((block, slot)) = parameter(function, entity)
                && block != entry.id
            {
                let edges = incoming(function, block);
                assert!(!edges.is_empty(), "transported flag needs an incoming edge");
                pending_flag.extend(edges.iter().map(|(_, edge)| edge.arguments[slot]));
            } else {
                flag_roots.insert(entity);
            }
        }
        assert_eq!(flag_roots, BTreeSet::from([*incoming_flag]));
        (if_span, read, flag_value)
    });
    let mut formations = Vec::new();
    let parents = if reverse {
        [*value_loan, *key_loan]
    } else {
        [*key_loan, *value_loan]
    };
    for (span, parent) in spans.into_iter().zip(parents) {
        let matching: Vec<_> = function
            .instructions
            .iter()
            .filter(|inst| {
                inst.origin == Origin::Source(span)
                    && matches!(inst.operation, Operation::ClosureConstruct { .. })
            })
            .collect();
        let [formation] = matching.as_slice() else {
            panic!("one actual source formation {span:?}")
        };
        let Operation::ClosureConstruct {
            closure,
            thunk,
            captures,
        } = &formation.operation
        else {
            unreachable!()
        };
        let [EntityId::Value(owner)] = formation.results.as_slice() else {
            panic!("one actual formed owner")
        };
        let [ClosureCaptureOperand::Shared(child)] = captures.as_slice() else {
            panic!("single actual shared capture")
        };
        assert_eq!(
            module.function(*thunk).unwrap().origin,
            Origin::Source(span)
        );
        assert_eq!(
            function.entity(EntityId::Value(*owner)).unwrap().ty,
            EntityType::Value(*closure)
        );
        let child_def: Vec<_> = function
            .instructions
            .iter()
            .filter(|inst| inst.results.contains(&EntityId::Loan(*child)))
            .collect();
        let [child_def] = child_def.as_slice() else {
            panic!("one actual capture loan definition")
        };
        assert_eq!(
            child_def.operation,
            Operation::SharedReborrow { source: parent }
        );
        assert_eq!(child_def.origin, Origin::Source(span));
        formations.push((*owner, *closure, *thunk, *child));
    }
    let [
        (old, old_layout, old_thunk, old_child),
        (new, new_layout, new_thunk, new_child),
    ] = formations.as_slice()
    else {
        panic!("two independently formed environments")
    };
    assert_ne!(old, new);
    assert_ne!(old_layout, new_layout);
    assert_ne!(old_thunk, new_thunk);
    assert_ne!(old_child, new_child);
    println!(
        "map physical old={old:?}/{old_layout:?}/{old_thunk:?}/{old_child:?} new={new:?}/{new_layout:?}/{new_thunk:?}/{new_child:?} key={key_loan:?} value={value_loan:?}"
    );
    for inst in &function.instructions {
        println!("map physical inst={inst:?}");
    }

    #[derive(Clone, Default)]
    struct Path {
        aliases: BTreeMap<EntityId, EntityId>,
        visited: BTreeSet<BlockId>,
        events: Vec<&'static str>,
        predecessor: Option<BlockId>,
        edge_arguments: Vec<EntityId>,
        flag: Option<bool>,
    }
    impl Path {
        fn original(&self, entity: EntityId) -> EntityId {
            self.aliases.get(&entity).copied().unwrap_or(entity)
        }
        fn enter(&mut self, edge: &Edge, function: &Function) {
            let block = function.block(edge.target).unwrap();
            assert_eq!(block.parameters.len(), edge.arguments.len());
            let values: Vec<_> = edge
                .arguments
                .iter()
                .map(|&arg| self.original(arg))
                .collect();
            self.edge_arguments = values.clone();
            for (&param, value) in block.parameters.iter().zip(values) {
                self.aliases.insert(param, value);
            }
        }
    }
    let (old, new, old_child, new_child) = (*old, *new, *old_child, *new_child);
    let (key_loan, value_loan) = (*key_loan, *value_loan);
    let mut pending = vec![(key.block, Path::default())];
    let mut terminal = Vec::new();
    let (mut break_events, mut normal_events) = (None, None);
    let mut header_predecessors = Vec::new();
    while let Some((block_id, mut path)) = pending.pop() {
        if block_id == header {
            if break_selector.is_some() {
                assert_eq!(
                    path.flag,
                    Some(false),
                    "false arm must take the normal backedge"
                );
                assert!(
                    normal_events.replace(path.events).is_none(),
                    "one normal exit"
                );
                continue;
            }
            header_predecessors.push(path.predecessor.expect("actual header edge"));
            if continuing_transfer || return_span.is_some() {
                let retired = [
                    EntityId::Value(old),
                    EntityId::Value(new),
                    EntityId::Loan(old_child),
                    EntityId::Loan(new_child),
                    EntityId::Loan(key_loan),
                    EntityId::Loan(value_loan),
                ];
                assert!(
                    path.edge_arguments.iter().all(|arg| !retired.contains(arg)),
                    "retired current-round entities cannot cross the header"
                );
            }
            let label = if continuing_transfer && !path.events.contains(&"invoke-new") {
                "continue"
            } else {
                "normal"
            };
            terminal.push((label, path.events));
            continue;
        }
        assert!(
            path.visited.insert(block_id),
            "no repeat before actual header"
        );
        assert!(path.visited.len() <= function.blocks.len());
        let block = function.block(block_id).unwrap();
        for &id in &block.instructions {
            let inst = function.instruction(id).unwrap();
            match &inst.operation {
                Operation::ClosureConstruct { .. } if inst.results == [EntityId::Value(old)] => {
                    path.events.push("old-form")
                }
                Operation::ClosureConstruct { .. } if inst.results == [EntityId::Value(new)] => {
                    path.events.push("new-form")
                }
                Operation::Drop { owner } => match path.original(EntityId::Value(*owner)) {
                    e if e == EntityId::Value(old) => path.events.push("old-drop"),
                    e if e == EntityId::Value(new) => path.events.push("new-drop"),
                    _ => {}
                },
                Operation::CallableInvoke {
                    callable,
                    arguments,
                } => {
                    assert!(arguments.is_empty());
                    assert_eq!(
                        path.original(EntityId::Value(*callable)),
                        EntityId::Value(new)
                    );
                    path.events.push("invoke-new");
                }
                Operation::BorrowEnd { loan } => match path.original(EntityId::Loan(*loan)) {
                    e if e == EntityId::Loan(key_loan) => path.events.push("key-end"),
                    e if e == EntityId::Loan(value_loan) => path.events.push("value-end"),
                    e if continuing_transfer && e == EntityId::Loan(source) => {
                        panic!("continue must retain the actual provider lease")
                    }
                    e if return_span.is_some() && e == EntityId::Loan(source) => {
                        path.events.push("source-end")
                    }
                    e if e == EntityId::Loan(old_child) || e == EntityId::Loan(new_child) => {
                        panic!(
                            "environment Drop must not be followed by a second explicit capture end"
                        )
                    }
                    _ => {}
                },
                Operation::MapIterationNext {
                    source: next_source,
                    ..
                } => {
                    if continuing_transfer || return_span.is_some() {
                        assert_eq!(
                            path.original(EntityId::Loan(*next_source)),
                            EntityId::Loan(source),
                            "both continuing paths advance the same live provider"
                        );
                    }
                    path.events.push("next");
                }
                _ => {}
            }
        }
        path.predecessor = Some(block_id);
        let term = block.terminator.as_ref().expect("verified terminator");
        match &term.kind {
            TerminatorKind::Branch(edge) => {
                path.enter(edge, function);
                pending.push((edge.target, path));
            }
            TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } => {
                if let Some((if_span, read, flag_value)) = break_selector {
                    // The conditional terminator is anchored to the full authored
                    // if, while its producing Read is anchored to the flag operand.
                    assert_eq!(term.origin, Origin::Source(if_span));
                    assert_eq!(read.block, block_id);
                    assert_eq!(
                        condition, flag_value,
                        "actual flag read selects the two edges"
                    );
                    assert!(path.flag.is_none(), "one original conditional per round");
                }
                for (truth, edge) in [(true, when_true), (false, when_false)] {
                    let mut child = path.clone();
                    if break_selector.is_some() {
                        child.flag = Some(truth);
                    }
                    child.enter(edge, function);
                    pending.push((edge.target, child));
                }
            }
            TerminatorKind::Return { values } if values.is_empty() => {
                if let Some(authored) = return_span {
                    assert_eq!(
                        term.origin.span(),
                        authored,
                        "actual authored return terminator"
                    );
                    terminal.push(("return", path.events));
                } else {
                    assert!(
                        break_selector.is_some(),
                        "unconditional transfer must not return"
                    );
                    assert_eq!(
                        path.flag,
                        Some(true),
                        "true arm must break without invoking"
                    );
                    assert!(
                        break_events.replace(path.events).is_none(),
                        "one break exit"
                    );
                }
            }
            other => panic!("unexpected current-round endpoint {other:?}"),
        }
    }
    if break_selector.is_some() {
        assert!(terminal.is_empty());
        println!("map physical actual paths true={break_events:?}; false={normal_events:?}");
        assert_eq!(
            break_events.expect("actual true edge reaches break"),
            [
                "old-form",
                "old-drop",
                "new-form",
                "new-drop",
                "value-end",
                "key-end",
            ],
        );
        assert_eq!(
            normal_events.expect("actual false edge reaches normal backedge"),
            [
                "old-form",
                "old-drop",
                "new-form",
                "invoke-new",
                "new-drop",
                "value-end",
                "key-end",
                "next",
            ],
        );
        return;
    }
    terminal.sort();
    println!("map physical actual paths={terminal:?}");
    if continuing_transfer {
        assert_eq!(
            header_predecessors.len(),
            2,
            "two real current-round paths reach the header"
        );
        let distinct: BTreeSet<_> = header_predecessors.iter().copied().collect();
        println!(
            "map continue physical header predecessors={header_predecessors:?} distinct={distinct:?}"
        );
        // A shared latch may merge the two paths; do not claim two distinct
        // physical predecessor blocks just because both paths were traversed.
        assert!((1..=2).contains(&distinct.len()));
        assert_eq!(
            terminal,
            [
                (
                    "continue",
                    vec![
                        "old-form",
                        "old-drop",
                        "new-form",
                        "new-drop",
                        "value-end",
                        "key-end",
                        "next"
                    ]
                ),
                (
                    "normal",
                    vec![
                        "old-form",
                        "old-drop",
                        "new-form",
                        "invoke-new",
                        "new-drop",
                        "value-end",
                        "key-end",
                        "next"
                    ]
                ),
            ]
        );
        return;
    }
    if return_span.is_some() {
        assert_eq!(
            header_predecessors.len(),
            1,
            "only natural path reaches header"
        );
        assert_eq!(
            terminal,
            [
                (
                    "normal",
                    vec![
                        "old-form",
                        "old-drop",
                        "new-form",
                        "invoke-new",
                        "new-drop",
                        "value-end",
                        "key-end",
                        "next"
                    ]
                ),
                (
                    "return",
                    vec![
                        "old-form",
                        "old-drop",
                        "new-form",
                        "new-drop",
                        "value-end",
                        "key-end",
                        "source-end"
                    ]
                ),
            ]
        );
        return;
    }
    unreachable!("every supported transfer has an exact endpoint assertion");
}
