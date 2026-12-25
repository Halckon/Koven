//! Inspect the actual selected Borrow delivery while both source owners survive.
use super::{ClosureCaptureOperand, EntityId, Operation, SymbolKind, UnitSource};
use crate::ssa::model::{LoanKind, TerminatorKind};

const SOURCE: &str = include_str!(
    "../../../../../scripts/loan_kernel/phase2_replay/tests/selected_capture/cb01_selected_capture_repeat.ko"
);

#[test]
fn original_cb01_retains_both_roots_through_actual_refine_delivery() {
    assert_retained_delivery(SOURCE, false);
}

#[test]
fn callback_first_cb01_retains_both_roots_through_actual_refine_delivery() {
    let source = SOURCE
        .replace(
            "fun invoke(times: Int, action: () -> Unit)",
            "fun invoke(action: () -> Unit, times: Int)",
        )
        .replace("invoke(times, selected)", "invoke(selected, times)");
    assert_ne!(source, SOURCE);
    assert_retained_delivery(&source, true);
}

fn assert_retained_delivery(source: &str, callback_first: bool) {
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("cb01-retained.ko", source)
        } else {
            UnitSource::analyze("cb01-retained.ko", source)
        }
        .expect("original strict Unit");
        unit.assert_frontend_clean();
        let probe = unit.declaration("probe", SymbolKind::Function);
        let (lowered, routes) = crate::ssa::refine::observe_routing(|| unit.lower_entry(probe));
        let (program, entry) = lowered.expect("actual original Unit lowering");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let function = module.function(entry).unwrap();
        assert!(routes.contains(&function.name));
        let ops = |block: &crate::ssa::model::Block| {
            block
                .instructions
                .iter()
                .map(|id| function.instruction(*id).unwrap())
                .collect::<Vec<_>>()
        };
        let first = &function.blocks[0];
        let initial = ops(first);
        let formations = initial
            .iter()
            .filter(|inst| matches!(inst.operation, Operation::ClosureConstruct { .. }))
            .copied()
            .collect::<Vec<_>>();
        let [left, right] = formations.as_slice() else {
            panic!("two actual preformed environments: {formations:?}");
        };
        let physical = [*left, *right].map(|inst| {
            let Operation::ClosureConstruct { captures, .. } = &inst.operation else {
                unreachable!()
            };
            let ([ClosureCaptureOperand::Shared(capture)], [EntityId::Value(owner)]) =
                (captures.as_slice(), inst.results.as_slice())
            else {
                panic!("one real Shared capture")
            };
            let capture = initial
                .iter()
                .find(|operation| operation.results == [EntityId::Loan(*capture)])
                .unwrap();
            let Operation::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            } = capture.operation
            else {
                panic!("real shared source")
            };
            let place = initial
                .iter()
                .find(|operation| operation.results == [EntityId::Place(place)])
                .unwrap();
            let Operation::RootPlace { owner: root } = place.operation else {
                panic!("actual captured root")
            };
            (*owner, root)
        });
        assert_ne!(physical[0].0, physical[1].0);
        assert_ne!(physical[0].1, physical[1].1);
        let TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } = &first.terminator.as_ref().unwrap().kind
        else {
            panic!("actual selector")
        };
        let mut merge = None;
        let mut root_columns = None;
        let mut invoke_target = None;
        for (index, edge) in [when_true, when_false].into_iter().enumerate() {
            let block = function.block(edge.target).unwrap();
            let forward = |value| {
                let pos = edge
                    .arguments
                    .iter()
                    .position(|entity| *entity == EntityId::Value(value))
                    .unwrap();
                let EntityId::Value(value) = block.parameters[pos] else {
                    panic!("real forwarded owner")
                };
                value
            };
            let selected = forward(physical[index].0);
            let skipped = forward(physical[1 - index].0);
            let roots = physical.map(|(_, root)| forward(root));
            let instructions = ops(block);
            let drop_position = |owner| {
                let positions = instructions
                    .iter()
                    .enumerate()
                    .filter(|(_, inst)| inst.operation == Operation::Drop { owner })
                    .map(|(i, _)| i)
                    .collect::<Vec<_>>();
                let [only] = positions.as_slice() else {
                    panic!("one real environment retirement: {positions:?}");
                };
                *only
            };
            let calls = instructions
                .iter()
                .enumerate()
                .filter_map(|(index, inst)| {
                    let Operation::DirectCall {
                        callee,
                        receiver: None,
                        arguments,
                    } = &inst.operation
                    else {
                        return None;
                    };
                    let [EntityId::Loan(first), EntityId::Loan(second)] = arguments.as_slice()
                    else {
                        return None;
                    };
                    let (scalar, view) = if callback_first {
                        (second, first)
                    } else {
                        (first, second)
                    };
                    Some((index, *callee, *scalar, *view))
                })
                .collect::<Vec<_>>();
            let [(call_index, callee, scalar, view)] = calls.as_slice() else {
                panic!("one real two-Borrow argument delivery")
            };
            let (call_index, callee, scalar, view) = (*call_index, *callee, *scalar, *view);
            assert!(invoke_target.is_none_or(|other| other == callee));
            invoke_target = Some(callee);
            let (view_index, view_op) = instructions
                .iter()
                .enumerate()
                .find(|(_, inst)| inst.results == [EntityId::Loan(view)])
                .unwrap();
            let Operation::CallableViewOf { source: parent } = view_op.operation else {
                panic!("actual selected callable view")
            };
            let parent_op = instructions
                .iter()
                .find(|inst| inst.results == [EntityId::Loan(parent)])
                .unwrap();
            let Operation::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            } = parent_op.operation
            else {
                panic!("actual environment borrow")
            };
            let owner_place = instructions
                .iter()
                .find(|inst| inst.results == [EntityId::Place(place)])
                .unwrap();
            assert_eq!(
                owner_place.operation,
                Operation::RootPlace { owner: selected }
            );
            let [_, EntityId::Loan(times)] = first.parameters.as_slice() else {
                panic!("actual scalar Borrow input")
            };
            let incoming_scalar_type = function.entity(EntityId::Loan(*times)).unwrap().ty;
            assert!(matches!(
                incoming_scalar_type,
                crate::ssa::model::EntityType::Loan {
                    kind: LoanKind::Shared,
                    ..
                }
            ));
            let times_pos = edge
                .arguments
                .iter()
                .position(|argument| *argument == EntityId::Loan(*times))
                .unwrap();
            let EntityId::Loan(times) = block.parameters[times_pos] else {
                panic!("forwarded scalar input")
            };
            assert_eq!(
                function.entity(EntityId::Loan(times)).unwrap().ty,
                incoming_scalar_type
            );
            assert_eq!(
                function.entity(EntityId::Loan(scalar)).unwrap().ty,
                incoming_scalar_type
            );
            let scalar_op = instructions
                .iter()
                .find(|inst| inst.results == [EntityId::Loan(scalar)])
                .unwrap();
            assert_eq!(
                scalar_op.operation,
                Operation::SharedReborrow { source: times }
            );
            let end = |loan| {
                instructions
                    .iter()
                    .position(|inst| inst.operation == Operation::BorrowEnd { loan })
                    .unwrap()
            };
            let prints: Vec<_> = instructions
                .iter()
                .enumerate()
                .filter_map(|(index, inst)| {
                    matches!(inst.operation, Operation::PrintString { .. }).then_some(index)
                })
                .collect();
            let [print] = prints.as_slice() else {
                panic!("each exclusive arm emits exactly one original start output: {prints:?}");
            };
            let print = *print;
            assert!(
                drop_position(skipped) < print && print < view_index && view_index < call_index
            );
            if callback_first {
                let scalar_index = instructions
                    .iter()
                    .position(|inst| inst.results == [EntityId::Loan(scalar)])
                    .unwrap();
                assert!(view_index < scalar_index && scalar_index < call_index);
                // The independent scalar and callable loans may retire in
                // either order after dispatch, but the callable view must end
                // before its parent and neither loan may outlive the holder.
                assert!(call_index < end(scalar) && end(scalar) < drop_position(selected));
                assert!(
                    call_index < end(view)
                        && end(view) < end(parent)
                        && end(parent) < drop_position(selected)
                );
            } else {
                assert!(
                    call_index < end(view)
                        && end(view) < end(parent)
                        && end(parent) < end(scalar)
                        && end(scalar) < drop_position(selected)
                );
            }
            assert!(!instructions.iter().any(
                |inst| matches!(inst.operation, Operation::Drop { owner } if roots.contains(&owner))
            ));
            let TerminatorKind::Branch(join) = &block.terminator.as_ref().unwrap().kind else {
                panic!("normal join after delivery")
            };
            let columns = roots.map(|root| {
                join.arguments
                    .iter()
                    .position(|arg| *arg == EntityId::Value(root))
                    .expect("actual retained root forwarded")
            });
            assert!(merge.is_none_or(|prior| prior == join.target));
            assert!(root_columns.is_none_or(|prior| prior == columns));
            merge = Some(join.target);
            root_columns = Some(columns);
        }
        let join = function.block(merge.unwrap()).unwrap();
        let joined_roots = root_columns.unwrap().map(|column| {
            let EntityId::Value(root) = join.parameters[column] else {
                panic!("retained joined owner")
            };
            root
        });
        let suffix = ops(join);
        let root_drop_positions = joined_roots.map(|root| {
            let positions: Vec<_> = suffix
                .iter()
                .enumerate()
                .filter_map(|(index, inst)| {
                    (inst.operation == Operation::Drop { owner: root }).then_some(index)
                })
                .collect();
            let [position] = positions.as_slice() else {
                panic!("one actual retained-root drop: {positions:?}");
            };
            *position
        });
        let suffix_prints: Vec<_> = suffix
            .iter()
            .enumerate()
            .filter_map(|(index, inst)| {
                matches!(inst.operation, Operation::PrintString { .. }).then_some(index)
            })
            .collect();
        let [suffix_print] = suffix_prints.as_slice() else {
            panic!("one original owners output at the join: {suffix_prints:?}");
        };
        // Both source-qualified roots retire after their respective field reads,
        // in the original interpolation order, before its final line output.
        assert!(
            root_drop_positions[0] < root_drop_positions[1]
                && root_drop_positions[1] < *suffix_print
        );
        assert_eq!(
            module
                .function(invoke_target.unwrap())
                .unwrap()
                .instructions
                .iter()
                .filter(|inst| matches!(inst.operation, Operation::CallableInvokeView { .. }))
                .count(),
            2
        );
    }
}

#[test]
fn two_sync_sites_reborrow_one_selected_environment_then_retire_only_after_terminal() {
    use crate::ssa::model::{EntityType, Origin, ScalarConstant};
    let source = SOURCE.replace(
        "    invoke(times, selected)\n",
        "    invoke(times, selected)\n    println(\"between\")\n    invoke(2, selected)\n",
    );
    assert_ne!(SOURCE, source);
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("cb01-two-site-retained.ko", &source)
        } else {
            UnitSource::analyze("cb01-two-site-retained.ko", &source)
        }
        .expect("actual strict Unit");
        unit.assert_frontend_clean();
        let probe = unit.declaration("probe", SymbolKind::Function);
        let invoke = unit.declaration("invoke", SymbolKind::Function);
        let (lowered, routes) = crate::ssa::refine::observe_routing(|| unit.lower_entry(probe));
        let (program, entry) = lowered.expect("ordinary two-site Unit lowering");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let function = module.function(entry).unwrap();
        assert_eq!(
            function.origin,
            Origin::Source(unit.declaration_span(probe))
        );
        assert!(routes.contains(&function.name), "{routes:?}");
        let [callee] = module
            .functions
            .iter()
            .filter(|f| f.origin == Origin::Source(unit.declaration_span(invoke)))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual invoked declaration")
        };
        let ops = |block: &crate::ssa::model::Block| {
            block
                .instructions
                .iter()
                .map(|id| function.instruction(*id).unwrap())
                .collect::<Vec<_>>()
        };
        let first = function.block(function.entry_block().unwrap()).unwrap();
        let initial = ops(first);
        let formations = initial
            .iter()
            .filter(|inst| matches!(inst.operation, Operation::ClosureConstruct { .. }))
            .copied()
            .collect::<Vec<_>>();
        let [left, right] = formations.as_slice() else {
            panic!("two preformed concrete environments")
        };
        let physical = [*left, *right].map(|inst| {
            let Operation::ClosureConstruct { captures, .. } = &inst.operation else {
                unreachable!()
            };
            let ([ClosureCaptureOperand::Shared(capture)], [EntityId::Value(owner)]) =
                (captures.as_slice(), inst.results.as_slice())
            else {
                panic!("one real captured root")
            };
            let begin = initial
                .iter()
                .find(|inst| inst.results == [EntityId::Loan(*capture)])
                .unwrap();
            let Operation::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            } = begin.operation
            else {
                panic!("shared capture")
            };
            let place = initial
                .iter()
                .find(|inst| inst.results == [EntityId::Place(place)])
                .unwrap();
            let Operation::RootPlace { owner: root } = place.operation else {
                panic!("actual root place")
            };
            (*owner, root)
        });
        assert_ne!(physical[0].0, physical[1].0);
        assert_ne!(physical[0].1, physical[1].1);
        let [_, EntityId::Loan(times)] = first.parameters.as_slice() else {
            panic!("real incoming formal")
        };
        let input_type = function.entity(EntityId::Loan(*times)).unwrap().ty;
        assert!(matches!(
            input_type,
            EntityType::Loan {
                kind: LoanKind::Shared,
                ..
            }
        ));
        let TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } = &first.terminator.as_ref().unwrap().kind
        else {
            panic!("real selector")
        };
        let mut merged = None;
        for (arm, edge) in [when_true, when_false].into_iter().enumerate() {
            let block = function.block(edge.target).unwrap();
            let forward = |entity| {
                let pos = edge
                    .arguments
                    .iter()
                    .position(|row| *row == entity)
                    .unwrap();
                block.parameters[pos]
            };
            let EntityId::Value(selected) = forward(EntityId::Value(physical[arm].0)) else {
                panic!("selected concrete environment")
            };
            let EntityId::Value(skipped) = forward(EntityId::Value(physical[1 - arm].0)) else {
                panic!("unselected environment")
            };
            let roots = physical.map(|(_, r)| {
                let EntityId::Value(root) = forward(EntityId::Value(r)) else {
                    panic!("retained root")
                };
                root
            });
            let EntityId::Loan(times) = forward(EntityId::Loan(*times)) else {
                panic!("forwarded formal loan")
            };
            let instructions = ops(block);
            let exact = |predicate: &dyn Fn(&crate::ssa::model::Instruction) -> bool| {
                let [index] = instructions
                    .iter()
                    .enumerate()
                    .filter_map(|(index, row)| predicate(row).then_some(index))
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one exact operation")
                };
                index
            };
            let definition = |entity| exact(&|inst| inst.results == [entity]);
            let end = |loan| exact(&|inst| inst.operation == Operation::BorrowEnd { loan });
            let drop_at = |owner| exact(&|inst| inst.operation == Operation::Drop { owner });
            let calls: Vec<_> = instructions
                .iter()
                .enumerate()
                .filter_map(|(i, inst)| {
                    let Operation::DirectCall {
                        callee: target,
                        receiver: None,
                        arguments,
                    } = &inst.operation
                    else {
                        return None;
                    };
                    (*target == callee.id()).then_some((i, arguments.as_slice()))
                })
                .collect();
            let [(first_call, first_args), (last_call, last_args)] = calls.as_slice() else {
                panic!("exact two actual direct calls")
            };
            let [EntityId::Loan(s1), EntityId::Loan(v1)] = *first_args else {
                panic!("actual first scalar and callback loans")
            };
            let [EntityId::Loan(s2), EntityId::Loan(v2)] = *last_args else {
                panic!("actual terminal scalar and callback loans")
            };
            let [first_call, last_call] = [*first_call, *last_call];
            let [s1, v1, s2, v2] = [*s1, *v1, *s2, *v2];
            assert_eq!(
                unit.sources().slice(instructions[first_call].origin.span()),
                Ok("invoke(times, selected)")
            );
            assert_eq!(
                unit.sources().slice(instructions[last_call].origin.span()),
                Ok("invoke(2, selected)")
            );
            assert_ne!(s1, s2);
            assert_ne!(v1, v2);
            assert_eq!(function.entity(EntityId::Loan(s1)).unwrap().ty, input_type);
            assert_eq!(function.entity(EntityId::Loan(s2)).unwrap().ty, input_type);
            let s1_at = definition(EntityId::Loan(s1));
            assert_eq!(
                instructions[s1_at].operation,
                Operation::SharedReborrow { source: times }
            );
            let s2_at = definition(EntityId::Loan(s2));
            let Operation::BorrowBegin {
                place: scalar_place,
                kind: LoanKind::Shared,
            } = instructions[s2_at].operation
            else {
                panic!("terminal literal's new Shared loan")
            };
            let scalar_place_at = definition(EntityId::Place(scalar_place));
            let Operation::RootPlace { owner: literal } = instructions[scalar_place_at].operation
            else {
                panic!("original literal storage")
            };
            let literal_at = definition(EntityId::Value(literal));
            assert_eq!(
                instructions[literal_at].operation,
                Operation::Constant(ScalarConstant::Integer(2))
            );
            assert_eq!(
                unit.sources().slice(instructions[literal_at].origin.span()),
                Ok("2")
            );
            let view_parent = |view| {
                let at = definition(EntityId::Loan(view));
                let Operation::CallableViewOf { source: parent } = instructions[at].operation
                else {
                    panic!("actual callable view")
                };
                let parent_at = definition(EntityId::Loan(parent));
                let Operation::BorrowBegin {
                    place,
                    kind: LoanKind::Shared,
                } = instructions[parent_at].operation
                else {
                    panic!("actual environment borrow")
                };
                assert_eq!(
                    instructions[definition(EntityId::Place(place))].operation,
                    Operation::RootPlace { owner: selected }
                );
                (at, parent)
            };
            let (v1_at, p1) = view_parent(v1);
            let (v2_at, p2) = view_parent(v2);
            assert_ne!(p1, p2);
            let prints = instructions
                .iter()
                .enumerate()
                .filter_map(|(i, inst)| {
                    matches!(inst.operation, Operation::PrintString { .. }).then_some(i)
                })
                .collect::<Vec<_>>();
            let [start, between] = prints[..] else {
                panic!("two original outputs before final dispatch")
            };
            assert_eq!(
                unit.sources().slice(instructions[between].origin.span()),
                Ok("println(\"between\")")
            );
            assert!(
                drop_at(skipped) < start
                    && start < s1_at
                    && s1_at < v1_at
                    && v1_at < first_call
                    && first_call < end(v1)
                    && end(v1) < end(p1)
                    && end(p1) < end(s1)
                    && end(s1) < between
            );
            assert!(
                between < literal_at
                    && literal_at < scalar_place_at
                    && scalar_place_at < s2_at
                    && s2_at < v2_at
                    && v2_at < last_call
                    && last_call < end(v2)
                    && end(v2) < end(p2)
                    && end(p2) < end(s2)
                    && end(s2) < drop_at(selected)
            );
            assert!(!instructions.iter().any(
                |inst| matches!(inst.operation,Operation::Drop{owner} if roots.contains(&owner))
            ));
            let TerminatorKind::Branch(join) = &block.terminator.as_ref().unwrap().kind else {
                panic!("normal join")
            };
            let columns = roots.map(|root| {
                join.arguments
                    .iter()
                    .position(|arg| *arg == EntityId::Value(root))
                    .unwrap()
            });
            let evidence = (join.target, columns);
            assert!(merged.is_none_or(|other| other == evidence));
            merged = Some(evidence);
        }
        let (join, columns) = merged.unwrap();
        let join = function.block(join).unwrap();
        let joined_roots = columns.map(|c| {
            let EntityId::Value(r) = join.parameters[c] else {
                panic!("ordinary root column")
            };
            r
        });
        let suffix = ops(join);
        let drops = joined_roots.map(|root| {
            let [i] = suffix
                .iter()
                .enumerate()
                .filter_map(|(i, inst)| {
                    (inst.operation == Operation::Drop { owner: root }).then_some(i)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one suffix root retirement")
            };
            i
        });
        let [print] = suffix
            .iter()
            .enumerate()
            .filter_map(|(i, inst)| {
                matches!(inst.operation, Operation::PrintString { .. }).then_some(i)
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("ordinary owners output")
        };
        assert!(drops[0] < drops[1] && drops[1] < print);
    }
}
