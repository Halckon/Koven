use super::*;

pub(super) fn inspect(
    program: &Program,
    entry: FunctionId,
    [left, carrier, exit, right, outer]: [Span; 5],
) {
    use crate::ssa::model::{Edge, Instruction};
    let module = program.module(entry.module()).unwrap();
    let run = module
        .functions
        .iter()
        .find(|f| f.name.contains("run"))
        .unwrap();
    let [(prefix, when_true, when_false)] = run
        .blocks
        .iter()
        .filter_map(|b| {
            let TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } = &b.terminator.as_ref()?.kind
            else {
                return None;
            };
            Some((b, when_true, when_false))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual conditional")
    };
    let ops = |block: &crate::ssa::model::Block| {
        block
            .instructions
            .iter()
            .map(|id| run.instruction(*id).unwrap())
            .collect::<Vec<_>>()
    };
    let path = |mut edge: Edge| {
        let mut steps = Vec::new();
        let mut aliases = BTreeMap::new();
        let mut seen = BTreeSet::new();
        loop {
            assert!(seen.insert(edge.target));
            let block = run.block(edge.target).unwrap();
            assert_eq!(block.parameters.len(), edge.arguments.len());
            for (&local, &incoming) in block.parameters.iter().zip(&edge.arguments) {
                let origin = aliases.get(&incoming).copied().unwrap_or(incoming);
                assert!(aliases.insert(local, origin).is_none());
            }
            steps.extend(ops(block));
            let term = block.terminator.as_ref().unwrap();
            match &term.kind {
                TerminatorKind::Branch(next) => edge = next.clone(),
                TerminatorKind::Return { values } => {
                    assert!(values.is_empty());
                    return (steps, aliases, term.origin.span());
                }
                other => panic!("unexpected {other:?}"),
            }
        }
    };
    let prefix = ops(prefix);
    let (early, yes, actual_exit) = path(when_true.clone());
    let (normal, no, _) = path(when_false.clone());
    assert_eq!(actual_exit, exit);
    let lookup = |map: &BTreeMap<EntityId, EntityId>, id| map.get(&id).copied().unwrap_or(id);
    let begin = |instructions: &[&Instruction], loan, map: &BTreeMap<EntityId, EntityId>| {
        let [place] = instructions
            .iter()
            .filter_map(|inst| match inst.operation {
                Operation::BorrowBegin { place, .. } if inst.results == [EntityId::Loan(loan)] => {
                    Some(lookup(map, EntityId::Place(place)))
                }
                _ => None,
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("exact beginning of {loan:?}")
        };
        let [owner] = prefix
            .iter()
            .chain(instructions.iter())
            .filter_map(|inst| match inst.operation {
                Operation::RootPlace { owner } if inst.results == [place] => {
                    Some(lookup(map, EntityId::Value(owner)))
                }
                _ => None,
            })
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>()[..]
        else {
            panic!("exact source owner")
        };
        owner
    };
    let borrow = |instructions: &[&Instruction], at| {
        let [(source, child)] = instructions
            .iter()
            .filter_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (Operation::BorrowCall { source, .. }, [EntityId::Loan(child)])
                    if inst.origin.span() == at =>
                {
                    Some((*source, *child))
                }
                _ => None,
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("exact BorrowCall {at:?}");
        };
        (source, child)
    };
    let (left_source, left_child) = borrow(&prefix, left);
    let (right_source, right_child) = borrow(&normal, right);
    let left_owner = begin(&prefix, left_source, &BTreeMap::new());
    let right_owner = begin(&normal, right_source, &no);
    assert_ne!(left_owner, right_owner);
    assert!([left_owner, right_owner].iter().all(|owner| {
        prefix.iter().any(|i| {
            i.results == [*owner] && matches!(i.operation, Operation::ContainerConstruct { .. })
        })
    }));
    let [(view, protection)] = prefix
        .iter()
        .filter_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (
                Operation::RangeCall { source, .. },
                [EntityId::Value(view), EntityId::Loan(protection)],
            ) if *source == left_child && inst.origin.span() == carrier => {
                Some((*view, *protection))
            }
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual first RangeCall");
    };
    let [metadata] = prefix
        .iter()
        .filter_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (Operation::BorrowBegin { place, .. }, [EntityId::Loan(loan)])
                if prefix.iter().any(|root| {
                    root.results == [EntityId::Place(*place)]
                        && matches!(root.operation, Operation::RootPlace {owner} if owner == view)
                }) =>
            {
                Some(*loan)
            }
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one real metadata protection");
    };
    let same =
        |map: &BTreeMap<EntityId, EntityId>, actual, expected| lookup(map, actual) == expected;
    let ends = |steps: &[&Instruction], map: &BTreeMap<EntityId, EntityId>| {
        steps
            .iter()
            .filter_map(|inst| match inst.operation {
                Operation::BorrowEnd { loan }
                    if same(map, EntityId::Loan(loan), EntityId::Loan(metadata)) =>
                {
                    Some("metadata-end")
                }
                Operation::RangeEnd { view: v, source } => {
                    assert!(
                        same(map, EntityId::Value(v), EntityId::Value(view))
                            && same(map, EntityId::Loan(source), EntityId::Loan(protection))
                    );
                    Some("range-end")
                }
                Operation::BorrowEnd { loan }
                    if same(map, EntityId::Loan(loan), EntityId::Loan(left_child)) =>
                {
                    Some("left-child-end")
                }
                Operation::BorrowEnd { loan }
                    if same(map, EntityId::Loan(loan), EntityId::Loan(left_source)) =>
                {
                    Some("left-source-end")
                }
                Operation::Drop { owner } if same(map, EntityId::Value(owner), left_owner) => {
                    Some("left-drop")
                }
                Operation::Drop { owner } if same(map, EntityId::Value(owner), right_owner) => {
                    Some("right-drop")
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        ends(&early, &yes),
        [
            "metadata-end",
            "range-end",
            "left-child-end",
            "left-source-end",
            "right-drop",
            "left-drop"
        ]
    );
    assert!(!early.iter().any(|i| matches!(
        i.operation,
        Operation::BorrowCall { .. } | Operation::RangeCall { .. } | Operation::DirectCall { .. }
    )));

    let [dispatch] = normal
        .iter()
        .enumerate()
        .filter_map(|(n, inst)| match &inst.operation {
            Operation::DirectCall { arguments, .. } if inst.origin.span() == outer => {
                assert_eq!(
                    arguments
                        .iter()
                        .map(|a| lookup(&no, *a))
                        .collect::<Vec<_>>(),
                    [EntityId::Loan(metadata), EntityId::Loan(right_child)]
                );
                Some(n)
            }
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("exact actual normal dispatch");
    };
    let moved: Vec<_> = normal[dispatch + 1..]
        .iter()
        .filter_map(|inst| match &inst.operation {
            Operation::DirectCall {
                callee, arguments, ..
            } if module.function(*callee).unwrap().name.contains("consume") => {
                let [owner] = arguments.as_slice() else {
                    panic!("one consumed owner");
                };
                Some(lookup(&no, *owner))
            }
            _ => None,
        })
        .collect();
    assert_eq!(moved, [left_owner, right_owner]);
    let right_ends: Vec<_> = normal[dispatch + 1..]
        .iter()
        .filter_map(|i| match i.operation {
            Operation::BorrowEnd { loan }
                if same(&no, EntityId::Loan(loan), EntityId::Loan(right_child)) =>
            {
                Some("right-child")
            }
            Operation::BorrowEnd { loan }
                if same(&no, EntityId::Loan(loan), EntityId::Loan(right_source)) =>
            {
                Some("right-source")
            }
            _ => None,
        })
        .collect();
    assert_eq!(right_ends, ["right-child", "right-source"]);
    assert_eq!(
        ends(&normal[dispatch + 1..], &no),
        [
            "metadata-end",
            "range-end",
            "left-child-end",
            "left-source-end"
        ]
    );
}
