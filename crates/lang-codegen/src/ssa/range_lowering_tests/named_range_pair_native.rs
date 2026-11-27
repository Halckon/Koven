use super::super::unit_with_provider_order;
use crate::{
    native_tests::boxed_enum_tests::{assert_success, run_counted_allocations_in_order},
    ssa::model::{Edge, EntityId, Operation, TerminatorKind},
};
use std::collections::BTreeMap;

#[test]
fn exact_named_range_pair_backend_retires_actual_sources() {
    assert_named_range_pair_paths(super::SOURCE, false);
}

#[test]
fn ordinary_mixed_named_range_pair_end_to_end_owns_entry_value() {
    assert_named_range_pair_paths(&super::named_range_pair_owned_entry::mixed_source(), true);
}

fn assert_named_range_pair_paths(source: &str, right_entry: bool) {
    for reverse in [false, true] {
        let (program, entry) = unit_with_provider_order(source, "", reverse);
        let module = program.module(entry.module()).unwrap();
        let run = module
            .functions
            .iter()
            .find(|f| f.name.contains("run"))
            .unwrap();
        let owners: Vec<_> = run
            .instructions
            .iter()
            .filter_map(|inst| {
                matches!(inst.operation, Operation::ContainerConstruct { .. })
                    .then_some(inst.results.as_slice())
            })
            .collect();
        let (xs, ys) = if right_entry {
            let [[xs]] = owners.as_slice() else {
                panic!("one List constructed in the actual callee");
            };
            let [ys @ EntityId::Value(_), EntityId::Loan(_)] = run.blocks[0].parameters.as_slice()
            else {
                panic!("own List Value ABI and borrowed Boolean ABI");
            };
            (xs, ys)
        } else {
            let [[xs], [ys]] = owners.as_slice() else {
                panic!("two original callee owners");
            };
            (xs, ys)
        };
        assert_ne!(xs, ys);
        let views: Vec<_> = run
            .instructions
            .iter()
            .filter_map(|inst| {
                let Operation::RangeCall { source, callee, .. } = inst.operation else {
                    return None;
                };
                assert!(module.function(callee).unwrap().name.contains("take"));
                let [EntityId::Value(view), EntityId::Loan(loan)] = inst.results.as_slice() else {
                    panic!("actual view + protection");
                };
                let begin = run
                    .instructions
                    .iter()
                    .find(|inst| inst.results.as_slice() == [EntityId::Loan(source)])
                    .unwrap();
                let Operation::BorrowBegin { place, .. } = begin.operation else {
                    panic!("loan from original backed List");
                };
                let root = run
                    .instructions
                    .iter()
                    .find(|inst| inst.results.as_slice() == [EntityId::Place(place)])
                    .unwrap();
                let Operation::RootPlace { owner } = root.operation else {
                    panic!("actual List placement");
                };
                Some((
                    EntityId::Value(owner),
                    EntityId::Value(*view),
                    EntityId::Loan(*loan),
                    EntityId::Loan(source),
                ))
            })
            .collect();
        let [left, right] = views.as_slice() else {
            panic!("two real standard Range calls");
        };
        assert_eq!([left.0, right.0], [*xs, *ys]);
        assert_ne!(left.1, right.1);
        assert_ne!(left.2, right.2);
        assert_ne!(left.3, right.3);
        let TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } = &run.blocks[0].terminator.as_ref().unwrap().kind
        else {
            panic!("actual qualified runtime branch");
        };
        let events = |from: &Edge| {
            let mut trace = Vec::new();
            let mut edge = from;
            let mut seen = std::collections::BTreeSet::new();
            let mut aliases = BTreeMap::new();
            let actual = |id, aliases: &BTreeMap<_, _>| aliases.get(&id).copied().unwrap_or(id);
            while seen.insert(edge.target) {
                let block = run.block(edge.target).unwrap();
                for (&param, &arg) in block.parameters.iter().zip(&edge.arguments) {
                    aliases.insert(param, actual(arg, &aliases));
                }
                for operation in block
                    .instructions
                    .iter()
                    .map(|id| &run.instruction(*id).unwrap().operation)
                {
                    let event = match operation {
                        Operation::RangeEnd { view, source } => {
                            let v = actual(EntityId::Value(*view), &aliases);
                            let lane = [left, right]
                                .into_iter()
                                .position(|row| row.1 == v)
                                .expect("same original named descriptor on selected path");
                            assert_eq!(
                                actual(EntityId::Loan(*source), &aliases),
                                [left, right][lane].2
                            );
                            ("range-end", lane)
                        }
                        Operation::BorrowEnd { loan } => {
                            let loan = actual(EntityId::Loan(*loan), &aliases);
                            let Some(lane) =
                                [left, right].into_iter().position(|row| row.3 == loan)
                            else {
                                continue;
                            };
                            ("source-end", lane)
                        }
                        Operation::Drop { owner } => {
                            let owner = actual(EntityId::Value(*owner), &aliases);
                            let Some(lane) = [*xs, *ys].into_iter().position(|id| id == owner)
                            else {
                                continue;
                            };
                            ("drop", lane)
                        }
                        Operation::DirectCall {
                            callee, arguments, ..
                        } => {
                            let name = &module.function(*callee).unwrap().name;
                            if name.contains("observe") {
                                assert!(matches!(arguments.as_slice(), [EntityId::Loan(_)]));
                                (
                                    "observe",
                                    trace
                                        .iter()
                                        .filter(|(action, _)| *action == "observe")
                                        .count(),
                                )
                            } else if name.contains("consume") {
                                let [arg] = arguments.as_slice() else {
                                    panic!("one owner per call");
                                };
                                let lane = [*xs, *ys]
                                    .into_iter()
                                    .position(|owner| owner == actual(*arg, &aliases))
                                    .expect("same source owner");
                                ("move", lane)
                            } else {
                                continue;
                            }
                        }
                        _ => continue,
                    };
                    trace.push(event);
                }
                match &block.terminator.as_ref().unwrap().kind {
                    TerminatorKind::Branch(next) => edge = next,
                    TerminatorKind::Return { .. } => return trace,
                    node => panic!("unexpected actual branch {node:?}"),
                }
            }
            panic!("cycle past named Range join")
        };
        assert_eq!(
            events(when_true),
            [
                ("range-end", 1),
                ("source-end", 1),
                ("range-end", 0),
                ("source-end", 0),
                ("drop", usize::from(!right_entry)),
                ("drop", usize::from(right_entry)),
            ]
        );
        assert_eq!(
            events(when_false),
            [
                ("observe", 0),
                ("range-end", 0),
                ("source-end", 0),
                ("observe", 1),
                ("range-end", 1),
                ("source-end", 1),
                ("move", 0),
                ("move", 1),
            ]
        );
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        if !reverse {
            let releases: &[usize] = if right_entry {
                &[1, 0, 3, 2]
            } else {
                &[1, 0, 2, 3]
            };
            let output = run_counted_allocations_in_order(&llvm, releases);
            assert_success(
                &output,
                b"continues\nseven\nseventeen\nowner consumed\nowner consumed\n",
            );
        }
    }
}
