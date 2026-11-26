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
