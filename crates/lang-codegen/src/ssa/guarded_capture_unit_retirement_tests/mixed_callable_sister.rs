//! Same mixed operands in a legal scope, without a second move from a thunk.
use super::{ClosureCaptureOperand, EntityId, Operation, SymbolKind, UnitSource};
use crate::ssa::model::{EntityType, PlaceAccess, SsaTypeKind, TerminatorKind};

const SOURCE: &str = r#"fun make(): move () -> Unit = move {}
fun read(xs: List<Int>) {}
fun run(flag: Boolean, own xs: List<Int>): Unit {
    if (flag) {
        val concrete: move () -> Unit = (move { read(xs) })
        val first = concrete()
        val second = concrete()
    } else {
        val pointer: move () -> Unit = (make())
        val first = pointer()
        val second = pointer()
    }
}"#;

#[test]
fn mixed_arms_keep_separate_readonly_callable_owners_through_two_calls() {
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("mixed-callable-sister.ko", SOURCE)
        } else {
            UnitSource::analyze("mixed-callable-sister.ko", SOURCE)
        }
        .unwrap();
        let (program, entry) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .unwrap_or_else(|error| {
                panic!(
                    "legal arm-local layout, rooted={rooted}: {error:?} {:?}",
                    error.span.and_then(|span| unit.sources().slice(span).ok())
                )
            });
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let run = module.function(entry).unwrap();
        let [flag, EntityId::Value(xs)] = run.blocks[0].parameters.as_slice() else {
            panic!("original Boolean selector and owned List parameter");
        };
        let TerminatorKind::Conditional {
            condition,
            when_true,
            when_false,
        } = &run.blocks[0].terminator.as_ref().unwrap().kind
        else {
            panic!("the original selector must choose the arms");
        };
        assert!(
            match flag {
                EntityId::Value(flag) => condition == flag,
                EntityId::Loan(flag) => run.instructions.iter().any(|inst| {
                    inst.operation
                        == Operation::Read {
                            source: PlaceAccess::Loan(*flag),
                        }
                        && inst.results == [EntityId::Value(*condition)]
                }),
                EntityId::Place(_) => false,
            },
            "the arm split must read the real flag"
        );
        assert_ne!(when_true.target, when_false.target);
        let inspect = |edge: &crate::ssa::model::Edge, concrete: bool| {
            let arm = run.block(edge.target).unwrap();
            let operand = edge
                .arguments
                .iter()
                .position(|entity| *entity == EntityId::Value(*xs))
                .map_or(EntityId::Value(*xs), |position| arm.parameters[position]);
            let operations: Vec<_> = arm
                .instructions
                .iter()
                .map(|id| run.instruction(*id).unwrap())
                .collect();
            let constructors: Vec<_> = operations
                .iter()
                .filter(|inst| matches!(inst.operation, Operation::ClosureConstruct { .. }))
                .collect();
            let factories: Vec<_> = operations
                .iter()
                .filter(|inst| {
                    matches!(inst.operation, Operation::DirectCall { callee, .. }
                        if module.function(callee).unwrap().name.contains("make"))
                })
                .collect();
            let result = if concrete {
                let [formation] = constructors.as_slice() else {
                    panic!("one concrete environment on true, got {constructors:?}");
                };
                let Operation::ClosureConstruct { captures, .. } = &formation.operation else {
                    unreachable!();
                };
                let EntityId::Value(xs) = operand else {
                    panic!("concrete capture must receive the actual owner");
                };
                assert_eq!(captures.as_slice(), [ClosureCaptureOperand::Owned(xs)]);
                assert!(factories.is_empty(), "must not evaluate the false producer");
                *formation
            } else {
                let [formation] = factories.as_slice() else {
                    panic!("one real factory call on false, got {factories:?}");
                };
                assert!(constructors.is_empty(), "no true environment on false");
                *formation
            };
            let [EntityId::Value(owner)] = result.results.as_slice() else {
                panic!("actual arm-local callable value");
            };
            let EntityType::Value(layout) = run.entity(EntityId::Value(*owner)).unwrap().ty else {
                panic!("the owner is a value");
            };
            assert!(if concrete {
                matches!(
                    module.types[layout.index()],
                    SsaTypeKind::ConcreteClosure { .. }
                )
            } else {
                matches!(
                    module.types[layout.index()],
                    SsaTypeKind::FunctionPointer { .. }
                )
            });
            let calls: Vec<_> = operations
                .iter()
                .filter_map(|inst| match inst.operation {
                    Operation::CallableInvoke { callable, .. } => Some((inst.id, callable)),
                    _ => None,
                })
                .collect();
            let [(first, first_owner), (second, second_owner)] = calls.as_slice() else {
                panic!("two ordinary invocations of that arm's callable: {calls:?}");
            };
            assert_eq!([*first_owner, *second_owner], [*owner; 2]);
            let drops: Vec<_> = operations
                .iter()
                .filter_map(|inst| match inst.operation {
                    Operation::Drop { owner } => Some((inst.id, EntityId::Value(owner))),
                    _ => None,
                })
                .collect();
            let (after, _) = drops
                .iter()
                .find(|(_, value)| *value == EntityId::Value(*owner))
                .expect("each physical callable retains one source-level owner retirement");
            assert!(
                result.id.index() < first.index()
                    && first.index() < second.index()
                    && second.index() < after.index()
            );
            assert_eq!(
                drops
                    .iter()
                    .filter(|(_, value)| *value == EntityId::Value(*owner))
                    .count(),
                1
            );
            assert_eq!(
                drops.iter().filter(|(_, value)| *value == operand).count(),
                usize::from(!concrete)
            );
            match &arm.terminator.as_ref().unwrap().kind {
                TerminatorKind::Branch(edge) => {
                    assert!(edge.arguments.is_empty(), "merges only Unit")
                }
                TerminatorKind::Return { values } => assert!(values.is_empty()),
                other => panic!("unexpected arm exit: {other:?}"),
            }
            layout
        };
        assert_ne!(inspect(when_true, true), inspect(when_false, false));
    }
}
