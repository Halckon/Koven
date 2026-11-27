//! Resolve the actual mixed List/View SSA operands, not occurrence IDs.
use super::*;
use lang_frontend::source::Span;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn assert_cleanup(
    program: &Program,
    entry: FunctionId,
    left_span: Span,
    right_span: Span,
    return_span: Span,
) {
    let module = program.module(entry.module()).unwrap();
    let main = module.function(entry).unwrap();
    let [early, normal] = main
        .instructions
        .iter()
        .filter_map(|inst| match inst.operation {
            Operation::DirectCall { callee, .. }
                if module.function(callee).unwrap().name.contains("run") =>
            {
                Some(callee)
            }
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("exact two actual run calls")
    };
    assert_eq!(early, normal);
    let run = module.function(early).unwrap();
    let [branch] = run
        .blocks
        .iter()
        .filter_map(|block| {
            let TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } = &block.terminator.as_ref()?.kind
            else {
                return None;
            };
            Some((block, when_true, when_false))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual conditional")
    };
    let (prefix, early, normal) = branch;
    let prefix = prefix
        .instructions
        .iter()
        .map(|id| run.instruction(*id).unwrap())
        .collect::<Vec<_>>();
    let owner_of = |loan| {
        let [place] = prefix
            .iter()
            .filter_map(|inst| match inst.operation {
                Operation::BorrowBegin { place, .. } if inst.results == [EntityId::Loan(loan)] => {
                    Some(place)
                }
                _ => None,
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual root borrow")
        };
        let [owner] = prefix
            .iter()
            .filter_map(|inst| match inst.operation {
                Operation::RootPlace { owner } if inst.results == [EntityId::Place(place)] => {
                    Some(owner)
                }
                _ => None,
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual root place")
        };
        owner
    };
    let [(left_source, left_child)] = prefix
        .iter()
        .filter_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (Operation::BorrowCall { source, .. }, [EntityId::Loan(child)])
                if inst.origin.span() == left_span =>
            {
                Some((*source, *child))
            }
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one BorrowCall at the actual left source")
    };
    let [(right_forward, view, protection)] = prefix
        .iter()
        .filter_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (
                Operation::RangeCall { source, .. },
                [EntityId::Value(view), EntityId::Loan(protection)],
            ) if inst.origin.span() == right_span => Some((*source, *view, *protection)),
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one RangeCall at the actual right source")
    };
    let [right_source] = prefix
        .iter()
        .filter_map(|inst| match inst.operation {
            Operation::BorrowCall { source, .. }
                if inst.results == [EntityId::Loan(right_forward)] =>
            {
                Some(source)
            }
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one original right source")
    };
    let [metadata] = prefix.iter().filter_map(|inst| match inst.results.as_slice() {
        [EntityId::Loan(loan)] if matches!(inst.operation, Operation::BorrowBegin { place, .. }
            if prefix.iter().any(|definition| definition.results == [EntityId::Place(place)]
                && matches!(definition.operation, Operation::RootPlace { owner } if owner == view))) => Some(*loan),
        _ => None,
    }).collect::<Vec<_>>()[..] else { panic!("one actual borrowed metadata loan") };
    let roots = [owner_of(left_source), owner_of(right_source)].map(EntityId::Value);
    assert_ne!(roots[0], roots[1]);
    for root in roots {
        assert!(prefix.iter().any(|inst| inst.results == [root]
            && matches!(inst.operation, Operation::ContainerConstruct { .. })));
    }
    let ends = [
        (metadata, "right metadata"),
        (right_forward, "right forward"),
        (right_source, "right source"),
        (left_child, "left child"),
        (left_source, "left source"),
    ];
    assert_eq!(
        ends.iter()
            .map(|(loan, _)| *loan)
            .collect::<BTreeSet<_>>()
            .len(),
        5
    );

    for (mut edge, is_early) in [(early, true), (normal, false)] {
        let mut aliases = BTreeMap::<EntityId, EntityId>::new();
        let mut visited = BTreeSet::new();
        let mut actions = Vec::new();
        let origin = |aliases: &BTreeMap<_, _>, id| aliases.get(&id).copied().unwrap_or(id);
        loop {
            assert!(visited.insert(edge.target));
            let block = run.block(edge.target).unwrap();
            assert_eq!(block.parameters.len(), edge.arguments.len());
            let incoming = block
                .parameters
                .iter()
                .copied()
                .zip(edge.arguments.iter().map(|&id| origin(&aliases, id)))
                .collect::<Vec<_>>();
            aliases.extend(incoming);
            let read = |id| origin(&aliases, id);
            for &inst in &block.instructions {
                match &run.instruction(inst).unwrap().operation {
                    Operation::BorrowEnd { loan } => {
                        let label = ends
                            .iter()
                            .find_map(|&(initial, label)| {
                                (read(EntityId::Loan(*loan)) == EntityId::Loan(initial))
                                    .then_some(label)
                            })
                            .expect("a real earlier loan, not guessed from order");
                        actions.push(label);
                    }
                    Operation::RangeEnd {
                        view: active,
                        source,
                    } => {
                        assert_eq!(read(EntityId::Value(*active)), EntityId::Value(view));
                        assert_eq!(read(EntityId::Loan(*source)), EntityId::Loan(protection));
                        actions.push("right range");
                    }
                    Operation::Drop { owner } => {
                        let id = read(EntityId::Value(*owner));
                        if id == roots[0] {
                            actions.push("drop left");
                        } else if id == roots[1] {
                            actions.push("drop right");
                        } else {
                            panic!("unexpected Drop {id:?}");
                        }
                    }
                    Operation::DirectCall {
                        callee,
                        arguments,
                        receiver: None,
                    } => {
                        let name = &module.function(*callee).unwrap().name;
                        let operands = arguments.iter().copied().map(read).collect::<Vec<_>>();
                        if name.contains("paired") {
                            let [left, right, EntityId::Value(_)] = operands.as_slice() else {
                                panic!("actual mixed ABI")
                            };
                            assert_eq!(*left, EntityId::Loan(left_child));
                            assert_eq!(*right, EntityId::Loan(metadata));
                            actions.push("dispatch");
                        } else if name.contains("consume") {
                            if operands == [roots[0]] {
                                actions.push("move left");
                            } else if operands == [roots[1]] {
                                actions.push("move right");
                            } else {
                                panic!("consume did not receive an original List: {operands:?}");
                            }
                        } else {
                            panic!("unexpected call {name}");
                        }
                    }
                    Operation::DirectCall { .. } => panic!("no receiver in this exact shape"),
                    _ => {}
                }
            }
            let terminal = block.terminator.as_ref().unwrap();
            match &terminal.kind {
                TerminatorKind::Branch(next) => edge = next,
                TerminatorKind::Return { values } => {
                    assert!(values.is_empty());
                    if is_early {
                        assert_eq!(terminal.origin.span(), return_span);
                    }
                    break;
                }
                other => panic!("unexpected terminal: {other:?}"),
            }
        }
        let retire = [
            "right metadata",
            "right range",
            "right forward",
            "right source",
            "left child",
            "left source",
        ];
        let expected = if is_early {
            retire
                .into_iter()
                .chain(["drop right", "drop left"])
                .collect::<Vec<_>>()
        } else {
            std::iter::once("dispatch")
                .chain(retire)
                .chain(["move left", "move right"])
                .collect()
        };
        eprintln!("actual mixed branch early={is_early}: {actions:?}");
        assert_eq!(actions, expected);
    }
}
