//! Physical ownership and native evidence for one branch-local derived Range.
#[test]
fn ordinary_branch_child_range_retires_child_before_parent_continuation() {
    use super::support::{Pipeline, lower, lower_positive};
    use crate::native_tests::boxed_enum_tests::{assert_success, run_counted_allocations_in_order};
    const BRANCH: &str = "if(flag){read(take(part,1))}else{read(part)}";
    let source = format!(
        r#"
        fun read(view:View<String>):Unit{{for (item in view){{println(item)}}}}
        fun consume(own root:List<String>):Unit{{println("consume")}}
        fun scan(flag:Boolean):Unit{{
            val root=listOf("first","second")
            block {{
                borrow val part=take(root,2)
                {BRANCH}
                read(part)
            }}
            consume(root)
        }}
        fun main():Unit{{scan(true);scan(false)}}
    "#
    );
    for pipeline in [Pipeline::Unit, Pipeline::UnitReversed] {
        let lowered = lower_positive(&source, BRANCH, pipeline);
        let branch = lowered.expected_span;
        let (program, entry) =
            lowered.require_success("ordinary exact child inherits existing RangeUse");
        assert_actual_retirements(&program, entry, branch);
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        let native = run_counted_allocations_in_order(&llvm, &[0, 1]);
        assert_success(
            &native,
            b"first\nfirst\nsecond\nconsume\nfirst\nsecond\nfirst\nsecond\nconsume\n",
        );

        for wrong in [
            "if(flag){read(take(part,1));read(part)}else{read(part)}",
            "if(flag){read(take(root,1))}else{read(part)}",
        ] {
            let malformed = source.replace(BRANCH, wrong);
            let result = lower(&malformed, wrong, pipeline);
            let error = result.result.err().expect("no authority for wrong handoff");
            assert_eq!(error.kind, crate::ssa::LoweringErrorKind::UnsupportedNode);
            assert_eq!(error.span, Some(result.expected_span));
        }
    }
}

fn assert_actual_retirements(
    program: &crate::ssa::model::Program,
    entry: crate::ssa::model::FunctionId,
    control: lang_frontend::source::Span,
) {
    use crate::ssa::model::{EntityId, Operation, TerminatorKind};
    use std::collections::{BTreeMap, BTreeSet};

    let module = program.module(entry.module()).unwrap();
    let (function, branch) = module
        .functions
        .iter()
        .find_map(|f| {
            f.blocks.iter().find_map(|b| {
                let t = b.terminator.as_ref()?;
                (matches!(t.kind, TerminatorKind::Conditional { .. }) && t.origin.span() == control)
                    .then_some((f, b))
            })
        })
        .expect("real source conditional in the owning scan");
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = &branch.terminator.as_ref().unwrap().kind
    else {
        unreachable!()
    };
    let only_list: Vec<_> = function
        .instructions
        .iter()
        .filter_map(|i| {
            matches!(i.operation, Operation::ContainerConstruct { .. })
                .then_some(i.results.as_slice())
        })
        .collect();
    let [[owner @ EntityId::Value(_)]] = only_list.as_slice() else {
        panic!("one actual constructor result anchors both edges");
    };
    let rows: Vec<_> = function
        .instructions
        .iter()
        .filter_map(|i| {
            let Operation::RangeCall { callee, source, .. } = i.operation else {
                return None;
            };
            assert!(module.function(callee).unwrap().name.contains("take"));
            let [view @ EntityId::Value(_), protection @ EntityId::Loan(_)] = i.results.as_slice()
            else {
                panic!("new Range descriptor with real protection");
            };
            Some((
                i.block == branch.id,
                *view,
                *protection,
                EntityId::Loan(source),
            ))
        })
        .collect();
    let [parent, child] = rows.as_slice() else {
        panic!("only one real parent plus one true child");
    };
    assert!(parent.0 && !child.0);
    assert_ne!(parent.1, child.1);
    assert_ne!(parent.2, child.2);
    assert_ne!(parent.3, child.3);
    let producer = |id| {
        function
            .instructions
            .iter()
            .find(|i| i.results.contains(&id))
    };
    let trace = |initial: &crate::ssa::model::Edge| {
        let mut edge = initial.clone();
        let mut seen = BTreeSet::new();
        let mut aliases = BTreeMap::new();
        let mut events = Vec::new();
        let actual = |id, aliases: &BTreeMap<_, _>| aliases.get(&id).copied().unwrap_or(id);
        while seen.insert(edge.target) {
            let block = function.block(edge.target).unwrap();
            for (&param, &arg) in block.parameters.iter().zip(&edge.arguments) {
                aliases.insert(param, actual(arg, &aliases));
            }
            for i in block
                .instructions
                .iter()
                .map(|id| function.instruction(*id).unwrap())
            {
                match &i.operation {
                    Operation::RangeCall { .. } => {
                        assert_eq!(i.results.first(), Some(&child.1));
                        events.push("form-child");
                    }
                    Operation::RangeEnd { view, source } => {
                        let view = actual(EntityId::Value(*view), &aliases);
                        let lane = if view == child.1 { child } else { parent };
                        assert_eq!(view, lane.1, "must end the actual original descriptor");
                        assert_eq!(actual(EntityId::Loan(*source), &aliases), lane.2);
                        events.push(if lane.1 == child.1 {
                            "end-child"
                        } else {
                            "end-parent"
                        });
                    }
                    Operation::DirectCall {
                        callee, arguments, ..
                    } => {
                        let recipient = module.function(*callee).unwrap();
                        if recipient.name.contains("read") {
                            let [loan @ EntityId::Loan(_)] = arguments.as_slice() else {
                                panic!("actual observer receives one descriptor loan");
                            };
                            let Operation::BorrowBegin { place, .. } =
                                producer(actual(*loan, &aliases)).unwrap().operation
                            else {
                                panic!("observer actually borrows the descriptor");
                            };
                            let Operation::RootPlace { owner } =
                                producer(actual(EntityId::Place(place), &aliases))
                                    .unwrap()
                                    .operation
                            else {
                                panic!("observer borrows the original descriptor place");
                            };
                            let view = actual(EntityId::Value(owner), &aliases);
                            assert!(view == parent.1 || view == child.1);
                            events.push(if view == child.1 {
                                "read-child"
                            } else {
                                "read-parent"
                            });
                        } else if recipient.name.contains("consume") {
                            let [provided] = arguments.as_slice() else {
                                panic!("one own argument");
                            };
                            assert_eq!(actual(*provided, &aliases), *owner);
                            let [EntityId::Value(owned)] =
                                recipient.blocks[0].parameters.as_slice()
                            else {
                                panic!("consume receives owning Value, not a loan");
                            };
                            assert_eq!(
                                recipient.instructions.iter().filter(|i| {
                                    matches!(i.operation, Operation::Drop { owner } if owner == *owned)
                                }).count(),
                                1,
                                "the actual own recipient releases its original entry exactly once"
                            );
                            events.push("move-own");
                        }
                    }
                    Operation::Drop { owner: dropped } => {
                        assert_ne!(actual(EntityId::Value(*dropped), &aliases), *owner);
                    }
                    _ => {}
                }
            }
            match &block.terminator.as_ref().unwrap().kind {
                TerminatorKind::Branch(next) => edge = next.clone(),
                TerminatorKind::Return { .. } => return (seen, events),
                _ => panic!("only actual arm/merge edges after this conditional"),
            }
        }
        panic!("unexpected cycle in bounded branch proof")
    };
    let (true_blocks, yes) = trace(when_true);
    let (false_blocks, no) = trace(when_false);
    let mut join = true_blocks.intersection(&false_blocks).copied();
    let join = join.next().expect("actual shared continuation");
    let join = function.block(join).unwrap();
    assert!(
        join.instructions.iter().any(|id| {
            matches!(
                function.instruction(*id).unwrap().operation,
                Operation::RangeEnd { .. }
            )
        }),
        "the parent ends in the real postmerge block"
    );
    assert!(!false_blocks.contains(&when_true.target));
    assert_eq!(
        true_blocks
            .intersection(&false_blocks)
            .copied()
            .filter(|block| {
                function
                    .block(*block)
                    .unwrap()
                    .instructions
                    .iter()
                    .any(|id| {
                        matches!(
                            function.instruction(*id).unwrap().operation,
                            Operation::RangeEnd { .. }
                        )
                    })
            })
            .count(),
        1,
        "only the parent End is reachable from both actual branch edges"
    );
    assert_eq!(
        yes,
        [
            "form-child",
            "read-child",
            "end-child",
            "read-parent",
            "end-parent",
            "move-own"
        ]
    );
    assert_eq!(no, ["read-parent", "read-parent", "end-parent", "move-own"]);
}

#[test]
fn ordinary_named_branch_child_range_retires_its_own_binding() {
    use super::support::{Pipeline, lower, lower_positive};
    use crate::native_tests::boxed_enum_tests::{assert_success, run_counted_allocations_in_order};
    const BRANCH: &str = "if(flag){borrow val child=take(part,1);read(child)}else{read(part)}";
    let source = format!(
        r#"
        fun read(view:View<String>):Unit{{for (item in view){{println(item)}}}}
        fun consume(own root:List<String>):Unit{{println("consume")}}
        fun scan(flag:Boolean):Unit{{
            val root=listOf("first","second")
            block {{
                borrow val part=take(root,2)
                {BRANCH}
                read(part)
            }}
            consume(root)
        }}
        fun main():Unit{{scan(true);scan(false)}}
    "#
    );
    for pipeline in [Pipeline::Unit, Pipeline::UnitReversed] {
        let lowered = lower_positive(&source, BRANCH, pipeline);
        let span = lowered.expected_span;
        let (program, entry) = lowered.require_success("exact named child uses real binding End");
        assert_actual_retirements(&program, entry, span);
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        let native = run_counted_allocations_in_order(&llvm, &[0, 1]);
        assert_success(
            &native,
            b"first\nfirst\nsecond\nconsume\nfirst\nsecond\nfirst\nsecond\nconsume\n",
        );
        for wrong in [
            "if(flag){borrow val child=take(root,1);read(child)}else{read(part)}",
            "if(flag){borrow val child=take(part,1);read(child);read(child)}else{read(part)}",
            "if(flag){read(part);borrow val child=take(part,1);read(child)}else{read(part)}",
        ] {
            let wrong_source = source.replace(BRANCH, wrong);
            let result = lower(&wrong_source, wrong, pipeline);
            let error = result
                .result
                .err()
                .expect("wrong source or nonadjacent read");
            assert_eq!(error.kind, crate::ssa::LoweringErrorKind::UnsupportedNode);
            assert_eq!(error.span, Some(result.expected_span));
        }
    }
}

#[path = "local_control_continuing_pair.rs"]
mod continuing_pair;
