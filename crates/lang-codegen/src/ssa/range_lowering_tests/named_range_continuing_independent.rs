//! Both arms retire the independent owner; the same Range continues to its lexical end.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

#[cfg(target_os = "macos")]
mod native;

const APP: &str = r#"
fun mark(n: Int): Unit {}
fun observe(part: View<Int>): Unit {}
fun consume(own items: List<Int>): Unit {}
fun run(flag: Boolean): Unit {
    var other = listOf(4)
    val backing = listOf(7, 9)
    borrow val part = take(backing,1)
    if (flag) { consume(other) } else { mark(2) }
    observe(part)
    consume(backing)
}
fun main(): Unit { run(true) }
"#;

#[test]
fn named_range_continuing_independent_list_move_or_drop_keeps_original_backing() {
    let rooted = format!("package app\nimport koven.algorithms.take\n{APP}");
    for (program, main) in [memory_unit_with_entry(APP), unit_with_entry(&rooted)] {
        let module = program.module(main.module()).unwrap();
        let entry = module.function(main).unwrap();
        let calls = entry
            .instructions
            .iter()
            .filter_map(|row| match row.operation {
                Operation::DirectCall { callee, .. } => Some(callee),
                _ => None,
            })
            .collect::<Vec<_>>();
        let [run] = calls.as_slice() else {
            panic!("one ordinary entry dispatch")
        };
        let run = module.function(*run).unwrap();
        let def = |id| {
            run.instructions
                .iter()
                .find(|row| row.results == [id])
                .unwrap()
        };
        let owner_of = |id| {
            let Operation::BorrowBegin { place, .. } = def(id).operation else {
                panic!("actual local Shared loan")
            };
            let Operation::RootPlace { owner } = def(EntityId::Place(place)).operation else {
                panic!("actual owner storage")
            };
            EntityId::Value(owner)
        };
        let carrier = run
            .instructions
            .iter()
            .find(|row| matches!(row.operation, Operation::RangeCall { .. }))
            .unwrap();
        let Operation::RangeCall { source, .. } = carrier.operation else {
            unreachable!()
        };
        let [view @ EntityId::Value(_), protection @ EntityId::Loan(_)] =
            carrier.results.as_slice()
        else {
            panic!("ordinary named Range and protection")
        };
        let source = EntityId::Loan(source);
        let backing = owner_of(source);
        let owners = run
            .instructions
            .iter()
            .flat_map(|row| {
                matches!(row.operation, Operation::ContainerConstruct { .. })
                    .then_some(row.results.as_slice())
                    .into_iter()
                    .flatten()
                    .copied()
            })
            .collect::<Vec<_>>();
        let [other, actual_backing] = owners.as_slice() else {
            panic!("two original Lists")
        };
        assert_eq!(*actual_backing, backing);
        assert_ne!(*other, backing);
        let TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } = &run
            .block(carrier.block)
            .unwrap()
            .terminator
            .as_ref()
            .unwrap()
            .kind
        else {
            panic!("actual Boolean split after binding")
        };
        let trace = |edge: &Edge| {
            let mut edge = edge;
            let mut visited = BTreeSet::new();
            let mut aliases = BTreeMap::new();
            let mut trace = Vec::new();
            let mut sink = None;
            let mut markers = 0;
            let resolve = |id, aliases: &BTreeMap<_, _>| aliases.get(&id).copied().unwrap_or(id);
            loop {
                assert!(visited.insert(edge.target), "no recurrence");
                let block = run.block(edge.target).unwrap();
                for (&parameter, &argument) in block.parameters.iter().zip(&edge.arguments) {
                    let actual = resolve(argument, &aliases);
                    if visited.len() > 1 {
                        assert_ne!(actual, *other, "no independent owner on a continuing edge");
                    }
                    aliases.insert(parameter, actual);
                }
                for row in block
                    .instructions
                    .iter()
                    .map(|id| run.instruction(*id).unwrap())
                {
                    let actual = |id| resolve(id, &aliases);
                    let event = match &row.operation {
                        Operation::Drop { owner } if actual(EntityId::Value(*owner)) == *other => {
                            "drop-other"
                        }
                        Operation::Drop { owner } if actual(EntityId::Value(*owner)) == backing => {
                            panic!("no caller drop of backing")
                        }
                        Operation::RangeEnd { view: used, source } => {
                            assert_eq!(
                                (
                                    actual(EntityId::Value(*used)),
                                    actual(EntityId::Loan(*source))
                                ),
                                (*view, *protection)
                            );
                            "range-end"
                        }
                        Operation::BorrowEnd { loan }
                            if actual(EntityId::Loan(*loan)) == source =>
                        {
                            "source-end"
                        }
                        Operation::DirectCall {
                            callee, arguments, ..
                        } => {
                            let [argument] = arguments.as_slice() else {
                                panic!("one actual argument")
                            };
                            let argument = actual(*argument);
                            if argument == *other || argument == backing {
                                assert!(sink.is_none_or(|previous| previous == *callee));
                                sink = Some(*callee);
                                if argument == *other {
                                    "move-other"
                                } else {
                                    "move-backing"
                                }
                            } else if matches!(argument, EntityId::Loan(_))
                                && actual(owner_of(argument)) == *view
                            {
                                "observe"
                            } else {
                                markers += 1;
                                continue;
                            }
                        }
                        _ => continue,
                    };
                    trace.push((block.id, event));
                }
                match &block.terminator.as_ref().unwrap().kind {
                    TerminatorKind::Branch(next) => edge = next,
                    TerminatorKind::Return { .. } => return (trace, markers),
                    _ => panic!("both arms must reach the same lexical tail"),
                }
            }
        };
        let (yes, true_markers) = trace(when_true);
        let (no, false_markers) = trace(when_false);
        assert_eq!((true_markers, false_markers), (0, 1));
        assert_eq!(yes[0].1, "move-other");
        assert_eq!(no[0].1, "drop-other");
        assert_ne!(yes[0].0, no[0].0);
        assert_eq!(yes[1..], no[1..], "both enter the exact same physical tail");
        assert_eq!(
            yes[1..].iter().map(|&(_, event)| event).collect::<Vec<_>>(),
            ["observe", "range-end", "source-end", "move-backing"]
        );
        verify_program(&program).unwrap();
    }
}
