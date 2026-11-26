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

#[test]
fn original_idle_loop_preserves_the_selected_owned_capture_slot() {
    const SOURCE: &str = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, flag: Boolean, flags: List<Boolean>) {
            var f: move () -> Unit = if (flag) (move { read(xs) }) else (move { read(xs) })
            for (_ in flags) { val marker = 1 }
            val used = f()
        }";
    for rooted in [false, true] {
        let analyze = |text| {
            if rooted {
                UnitSource::analyze_rooted("owned-same-root-idle-loop.ko", text)
            } else {
                UnitSource::analyze("owned-same-root-idle-loop.ko", text)
            }
            .unwrap()
        };
        let unit = analyze(SOURCE);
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

        let visible = SOURCE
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
        let changed_body = SOURCE.replace("val marker = 1", "val marker = f()");
        let unit = analyze(&changed_body);
        assert!(unit.parsed().ast().statements().iter().all(|(id, _)| {
            unit.ownership()
                .owned_conditional_alias_cleanup(UnitStatementId::new(source, id))
                .is_none()
        }));
    }
}
