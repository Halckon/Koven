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
