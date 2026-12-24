//! Follow the actual SSA entity identities of the two current-round environments.
//! Edge parameters are resolved from real edge arguments, never type equivalence.
use crate::ssa::model::{
    BlockId, ClosureCaptureOperand, Edge, EntityId, EntityType, Function, Module, Operation,
    Origin, TerminatorKind,
};
use lang_frontend::source::Span;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn assert_same_round_replacement(
    module: &Module,
    function: &Function,
    spans: [Span; 2],
) {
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
    let mut formations = Vec::new();
    for (span, parent) in spans.into_iter().zip([*key_loan, *value_loan]) {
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
            for (&param, value) in block.parameters.iter().zip(values) {
                self.aliases.insert(param, value);
            }
        }
    }
    let (old, new, old_child, new_child) = (*old, *new, *old_child, *new_child);
    let (key_loan, value_loan) = (*key_loan, *value_loan);
    let mut pending = vec![(key.block, Path::default())];
    let mut terminal = Vec::new();
    while let Some((block_id, mut path)) = pending.pop() {
        if block_id == header {
            terminal.push(("normal", path.events));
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
                    e if e == EntityId::Loan(old_child) || e == EntityId::Loan(new_child) => {
                        panic!(
                            "environment Drop must not be followed by a second explicit capture end"
                        )
                    }
                    _ => {}
                },
                Operation::MapIterationNext { .. } => path.events.push("next"),
                _ => {}
            }
        }
        let term = block.terminator.as_ref().expect("verified terminator");
        match &term.kind {
            TerminatorKind::Branch(edge) => {
                path.enter(edge, function);
                pending.push((edge.target, path));
            }
            TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } => {
                for edge in [when_true, when_false] {
                    let mut child = path.clone();
                    child.enter(edge, function);
                    pending.push((edge.target, child));
                }
            }
            TerminatorKind::Return { values } if values.is_empty() => {
                terminal.push(("break", path.events))
            }
            other => panic!("unexpected current-round endpoint {other:?}"),
        }
    }
    terminal.sort();
    println!("map physical actual paths={terminal:?}");
    assert_eq!(
        terminal,
        [
            (
                "break",
                vec![
                    "old-form",
                    "old-drop",
                    "new-form",
                    "new-drop",
                    "value-end",
                    "key-end"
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
}
