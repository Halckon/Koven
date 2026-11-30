use super::{Operation, SymbolKind, UnitSource};
use crate::{
    native_tests::boxed_enum_tests::{assert_success, run_counted_allocations_in_order},
    ssa::model::{ClosureCaptureOperand, EntityId, PlaceAccess, TerminatorKind},
};
use lang_frontend::{ownership_checking::UnitLoweringFacts, type_checking::UnitStatementId};

#[test]
fn exclusive_owned_arms_move_the_same_root_into_distinct_environments() {
    const SOURCE: &str = "fun read(xs: List<Int>) { val observed = xs[0] }
fun run(own xs: List<Int>, flag: Boolean) {
    var f: move () -> Unit = if (flag) (move { read(xs); println(\"left\") }) else (move { read(xs); println(\"right\") })
    val g = f
    val used = g()
}";
    for rooted in [false, true] {
        let analyze = |text| {
            if rooted {
                UnitSource::analyze_rooted("same-root-owned.ko", text)
            } else {
                UnitSource::analyze("same-root-owned.ko", text)
            }
        };
        let unit = analyze(SOURCE).unwrap();
        unit.assert_frontend_clean();
        let source = unit.names().names().index().source_units()[0].id();
        let receipts = unit
            .parsed()
            .ast()
            .statements()
            .iter()
            .filter_map(|(id, _)| {
                unit.ownership()
                    .owned_conditional_alias_cleanup(UnitStatementId::new(source, id))
            })
            .collect::<Vec<_>>();
        let [receipt] = receipts.as_slice() else {
            panic!("one exact owned handoff receipt")
        };
        let [left, right] = receipt.captures();
        assert_ne!(left.0, right.0);
        assert_eq!((left.1, left.2, left.3), (right.1, right.2, right.3));
        assert!(receipt.drops().0.is_none());

        let (program, entry) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .unwrap();
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let function = program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap();
        let start = &function.blocks[0];
        let [root, EntityId::Loan(flag)] = *start.parameters.as_slice() else {
            panic!("physical root and flag")
        };
        let TerminatorKind::Conditional {
            condition,
            when_true,
            when_false,
        } = &start.terminator.as_ref().unwrap().kind
        else {
            panic!("actual exclusive edges")
        };
        assert!(start.instructions.iter().any(|id| {
            let inst = function.instruction(*id).unwrap();
            inst.operation
                == Operation::Read {
                    source: PlaceAccess::Loan(flag),
                }
                && inst.results == [EntityId::Value(*condition)]
        }));
        let concrete = [when_true, when_false].map(|edge| {
            let body = function.block(edge.target).unwrap();
            let transported = edge
                .arguments
                .iter()
                .position(|arg| *arg == root)
                .map_or(root, |i| body.parameters[i]);
            let EntityId::Value(transported) = transported else {
                panic!("physical moved root")
            };
            let ops = body
                .instructions
                .iter()
                .map(|id| function.instruction(*id).unwrap())
                .collect::<Vec<_>>();
            let [formation, use_once, release] = ops.as_slice() else {
                panic!("construct/invoke/recursive drop only: {ops:?}")
            };
            let Operation::ClosureConstruct {
                closure,
                thunk,
                captures,
            } = &formation.operation
            else {
                panic!("physical selected environment")
            };
            assert_eq!(captures, &[ClosureCaptureOperand::Owned(transported)]);
            let [EntityId::Value(owner)] = formation.results.as_slice() else {
                panic!("constructed environment")
            };
            assert_eq!(
                use_once.operation,
                Operation::CallableInvoke {
                    callable: *owner,
                    arguments: vec![]
                }
            );
            assert_eq!(release.operation, Operation::Drop { owner: *owner });
            let TerminatorKind::Branch(join) = &body.terminator.as_ref().unwrap().kind else {
                panic!("join Unit")
            };
            assert!(join.arguments.is_empty());
            (*closure, *thunk, join.target)
        });
        assert_ne!(concrete[0].0, concrete[1].0);
        assert_ne!(concrete[0].1, concrete[1].1);
        assert_eq!(concrete[0].2, concrete[1].2);

        let executable = format!(
            "{SOURCE}\nfun entry(): Unit {{ run(listOf(7), true); run(listOf(9), false) }}"
        );
        let ir = analyze(&executable).unwrap().lower_to_llvm();
        assert_success(
            &run_counted_allocations_in_order(&ir, &[0, 1]),
            b"left\nright\n",
        );

        let unowned = SOURCE.replace(
            "move { read(xs); println(\"right\") }",
            "move { println(\"right\") }",
        );
        let sequential = SOURCE.replace(
            "    var f:",
            "    val prior = move { read(xs) }\n    var f:",
        );
        for control in [&unowned, &sequential] {
            assert_ne!(control, SOURCE);
            if let Ok(unit) = analyze(control) {
                let source = unit.names().names().index().source_units()[0].id();
                assert!(unit.parsed().ast().statements().iter().all(|(id, _)| {
                    unit.ownership()
                        .owned_conditional_alias_cleanup(UnitStatementId::new(source, id))
                        .is_none()
                }));
            }
        }
    }
}

const ORIGINAL_IDLE: &str =
    "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, flag: Boolean, flags: List<Boolean>) {
            var f: move () -> Unit = if (flag) (move { read(xs) }) else (move { read(xs) })
            for (_ in flags) { val marker = 1 }
            val used = f()
        }";

#[test]
fn original_idle_loop_preserves_the_selected_owned_capture_slot() {
    let source = ORIGINAL_IDLE;
    for rooted in [false, true] {
        let analyze = |text| {
            if rooted {
                UnitSource::analyze_rooted("owned-same-root-idle-loop.ko", text)
            } else {
                UnitSource::analyze("owned-same-root-idle-loop.ko", text)
            }
            .unwrap()
        };
        let unit = analyze(source);
        unit.assert_frontend_clean();
        let source = unit.names().names().index().source_units()[0].id();
        let receipts = unit
            .parsed()
            .ast()
            .statements()
            .iter()
            .filter_map(|(id, _)| {
                unit.ownership()
                    .owned_conditional_alias_cleanup(UnitStatementId::new(source, id))
            })
            .collect::<Vec<_>>();
        let [receipt] = receipts.as_slice() else {
            panic!("exact own root to physical arm plus untouched backedge witness")
        };
        let provider = receipt
            .idle_provider()
            .expect("same root kept over actual ordinary provider");
        let [left, right] = receipt.captures();
        assert_ne!(left.0, right.0);
        assert_eq!((left.1, left.2, left.3), (right.1, right.2, right.3));
        assert_eq!(receipt.bindings().0, receipt.bindings().1);
        assert!(receipt.drops().0.is_none());
        assert!(unit.ownership().iteration(provider).is_some());

        let (program, entry) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .unwrap();
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let run = program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap();
        assert_eq!(run.instructions.iter().filter(|inst| matches!(&inst.operation, Operation::ClosureConstruct { captures, .. } if matches!(captures.as_slice(), [ClosureCaptureOperand::Owned(_)]))).count(), 2);
        assert_eq!(
            run.instructions
                .iter()
                .filter(|inst| matches!(inst.operation, Operation::ContainerLength { .. }))
                .count(),
            2
        );
        assert_eq!(
            run.instructions
                .iter()
                .filter(|inst| matches!(inst.operation, Operation::CallableInvoke { .. }))
                .count(),
            2
        );
        assert_eq!(
            run.instructions
                .iter()
                .filter(|inst| matches!(inst.operation, Operation::Drop { .. }))
                .count(),
            2
        );

        let visible = ORIGINAL_IDLE
            .replacen(
                "move { read(xs) }",
                "move { read(xs); println(\"left\") }",
                1,
            )
            .replace(
                "else (move { read(xs) })",
                "else (move { read(xs); println(\"right\") })",
            )
            .replace(
                "fun read(xs: List<Int>) {}",
                "fun read(xs: List<Int>) { val byte = xs[0] }",
            );
        let executable = format!(
            "{visible}\nfun entry(): Unit {{ run(listOf(7), true, listOf<Boolean>()); run(listOf(9), false, listOf(true, false, true)) }}"
        );
        let ir = analyze(&executable).lower_to_llvm();
        assert_success(
            &run_counted_allocations_in_order(&ir, &[0, 1, 2]),
            b"left\nright\n",
        );
        let changed_body = ORIGINAL_IDLE.replace("val marker = 1", "val marker = f()");
        let unit = analyze(&changed_body);
        assert!(unit.parsed().ast().statements().iter().all(|(id, _)| {
            unit.ownership()
                .owned_conditional_alias_cleanup(UnitStatementId::new(source, id))
                .is_none()
        }));
    }
}

/// The old Exit-phi fixture ensures the physical slot selected at exhaustion is
/// the one dropped on call return. Ordinary SSA keeps them in separate CFG arms.
#[test]
fn original_same_root_owned_slots_survive_exhaustion_and_terminal_cleanup() {
    use crate::ssa::model::{ClosureCaptureMode, Edge, SsaTypeKind};
    use lang_frontend::ownership_checking::{UnitDropPoint, UnitDropTarget, UnitIterationExitKind};
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("owned-slot-exhaustion.ko", ORIGINAL_IDLE)
        } else {
            UnitSource::analyze("owned-slot-exhaustion.ko", ORIGINAL_IDLE)
        }
        .unwrap();
        unit.assert_frontend_clean();
        let source = unit.names().names().index().source_units()[0].id();
        let receipts = unit
            .parsed()
            .ast()
            .statements()
            .iter()
            .filter_map(|(id, _)| {
                unit.ownership()
                    .owned_conditional_alias_cleanup(UnitStatementId::new(source, id))
            })
            .collect::<Vec<_>>();
        let [receipt] = receipts.as_slice() else {
            panic!("owned per-arm receipt")
        };
        let provider = receipt.idle_provider().unwrap();
        let (split, call) = receipt.points();
        let (unselected, flat) = receipt.drops();
        assert!(unselected.is_none());
        assert_eq!(flat.point(), UnitDropPoint::CallReturn(call));
        assert_eq!(flat.target(), UnitDropTarget::Named(receipt.bindings().0));
        assert_eq!(
            unit.ownership()
                .drops()
                .iter()
                .filter(|row| row.point() == flat.point())
                .copied()
                .collect::<Vec<_>>(),
            [flat]
        );
        let plan = unit.ownership().iteration(provider).unwrap();
        let exhaustion_point = UnitDropPoint::LoopExit(provider);
        assert!(
            plan.exits()
                .iter()
                .any(|exit| exit.point() == exhaustion_point
                    && exit.kind() == UnitIterationExitKind::Exhaustion)
        );
        let [left, right] = receipt.captures();
        assert_ne!(left.0, right.0);
        assert_eq!((left.1, left.2, left.3), (0, right.2, right.3));
        assert_eq!(right.1, 0);
        assert!(!unit.ownership().drops().iter().any(|drop| {
            drop.target() == UnitDropTarget::Named(left.2)
                || matches!(drop.point(), UnitDropPoint::BranchExit { control, .. } if control == split)
        }));

        let (program, entry) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .unwrap();
        crate::ssa::verify::verify_program(&program).unwrap();
        let llvm = crate::llvm::render_verified_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let run = module.function(entry).unwrap();
        let entry = &run.blocks[0];
        let [root, EntityId::Loan(flag), EntityId::Loan(flags)] = *entry.parameters.as_slice()
        else {
            panic!("original signature")
        };
        let root_ty = run.entity(root).unwrap().ty.semantic_type();
        let term = |block| &run.block(block).unwrap().terminator.as_ref().unwrap().kind;
        let ops = |block| {
            run.block(block)
                .unwrap()
                .instructions
                .iter()
                .map(|id| run.instruction(*id).unwrap())
                .collect::<Vec<_>>()
        };
        let carry = |edge: &Edge, id| {
            edge.arguments
                .iter()
                .position(|actual| *actual == id)
                .map_or(id, |index| {
                    run.block(edge.target).unwrap().parameters[index]
                })
        };
        let TerminatorKind::Conditional {
            condition,
            when_true,
            when_false,
        } = term(entry.id)
        else {
            panic!("original exclusive selector");
        };
        assert_eq!(
            ops(entry.id)
                .iter()
                .filter(|inst| inst.operation
                    == Operation::Read {
                        source: PlaceAccess::Loan(flag)
                    }
                    && inst.results == [EntityId::Value(*condition)])
                .count(),
            1
        );
        let mut identities = Vec::new();
        for arm in [when_true, when_false] {
            let EntityId::Value(selected) = carry(arm, root) else {
                panic!("real original xs")
            };
            let arm_ops = ops(arm.target);
            let mut formed = arm_ops
                .iter()
                .filter(|inst| matches!(inst.operation, Operation::ClosureConstruct { .. }));
            let formed = formed.next().unwrap();
            let Operation::ClosureConstruct {
                closure,
                thunk,
                captures,
            } = &formed.operation
            else {
                unreachable!()
            };
            assert_eq!(captures, &[ClosureCaptureOperand::Owned(selected)]);
            let Some(SsaTypeKind::ConcreteClosure {
                environment,
                captures,
                ..
            }) = module.type_kind(*closure)
            else {
                panic!("physical closure layout")
            };
            assert_eq!(captures.len(), 1);
            assert_eq!(
                (captures[0].mode, captures[0].ty),
                (ClosureCaptureMode::Owned, root_ty)
            );
            let owner = formed.results[0];
            assert_eq!(run.entity(owner).unwrap().ty.semantic_type(), *closure);
            identities.push((*closure, *environment, *thunk, owner));

            let source = carry(arm, EntityId::Loan(flags));
            let source = arm_ops.iter().find(|inst| matches!(inst.operation, Operation::SharedReborrow { source: loan } if EntityId::Loan(loan) == source))
                .expect("ordinary provider reborrows the real flags").results[0];
            let TerminatorKind::Branch(header) = term(arm.target) else {
                panic!("ordinary loop header")
            };
            let header_owner = carry(header, owner);
            let header_source = carry(header, source);
            let TerminatorKind::Conditional {
                when_true: body,
                when_false: exhausted,
                ..
            } = term(header.target)
            else {
                panic!("zero and nonzero iteration edges")
            };
            let TerminatorKind::Branch(back) = term(body.target) else {
                panic!("normal backedge")
            };
            assert_eq!(back.target, header.target);
            assert_eq!(carry(back, carry(body, header_owner)), header_owner);
            assert!(ops(body.target).iter().all(|inst| !matches!(
                inst.operation,
                Operation::ClosureConstruct { .. }
                    | Operation::CallableInvoke { .. }
                    | Operation::Drop { .. }
            )));

            let mut current = exhausted.target;
            let mut owner = carry(exhausted, header_owner);
            let mut source = carry(exhausted, header_source);
            let mut seen = std::collections::BTreeSet::new();
            let mut phase = 0;
            loop {
                assert!(seen.insert(current), "no cycle on exhaustion");
                for inst in ops(current) {
                    phase = match (phase, &inst.operation) {
                        (0, Operation::BorrowEnd { loan }) if EntityId::Loan(*loan) == source => 1,
                        (
                            1,
                            Operation::CallableInvoke {
                                callable,
                                arguments,
                            },
                        ) if EntityId::Value(*callable) == owner && arguments.is_empty() => 2,
                        (2, Operation::Drop { owner: dropped })
                            if EntityId::Value(*dropped) == owner =>
                        {
                            3
                        }
                        _ => panic!("unexpected exhaustion/terminal action: {inst:?}"),
                    };
                }
                if phase == 3 {
                    break;
                }
                let TerminatorKind::Branch(edge) = term(current) else {
                    panic!("only a direct continuation to the terminal lifetime")
                };
                owner = carry(edge, owner);
                source = carry(edge, source);
                current = edge.target;
            }

            let drop_name = format!("@koven.drop.t{}(", closure.index());
            let root_drop = format!("@koven.drop.t{}(", root_ty.index());
            let glue = llvm
                .lines()
                .skip_while(|line| !(line.starts_with("define ") && line.contains(&drop_name)))
                .skip(1)
                .take_while(|line| *line != "}")
                .collect::<Vec<_>>();
            assert_eq!(
                glue.iter()
                    .filter(|line| line.contains("capture0 = extractvalue")
                        && line.trim_end().ends_with(", 0"))
                    .count(),
                1
            );
            assert_eq!(
                glue.iter()
                    .filter(|line| line.contains("call ")
                        && line.contains(&root_drop)
                        && line.contains("%capture0"))
                    .count(),
                1
            );
        }
        assert_ne!(identities[0].0, identities[1].0);
        assert_ne!(identities[0].2, identities[1].2);
        assert_ne!(identities[0].3, identities[1].3);
    }
}
