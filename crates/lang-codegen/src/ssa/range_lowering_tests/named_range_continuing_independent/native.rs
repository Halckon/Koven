//! Observe the original pointers and custody at the actual owning call boundary.
use super::*;
use crate::ssa::range_lowering_tests::nested_range_binding::native::{execute, monitored};

#[test]
fn named_range_continuing_native_distinguishes_caller_drop_and_callee_move() {
    let app = APP.replace("run(true) }", "run(true); run(false) }");
    assert_ne!(app, APP);
    let rooted = format!("package app\nimport koven.algorithms.take\n{app}");
    for (program, entry) in [memory_unit_with_entry(&app), unit_with_entry(&rooted)] {
        let module = program.module(entry.module()).unwrap();
        let targets = |id| {
            module
                .function(id)
                .unwrap()
                .instructions
                .iter()
                .filter_map(|row| match row.operation {
                    Operation::DirectCall { callee, .. } => Some(callee),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let calls = targets(entry);
        let [run, same] = calls.as_slice() else {
            panic!("two actual invocations")
        };
        assert_eq!(run, same);
        let calls = targets(*run);
        let targets = calls.iter().copied().collect::<BTreeSet<_>>();
        let mut observer = None;
        let mut consumer = None;
        for target in targets {
            let function = module.function(target).unwrap();
            let [formal] = function
                .block(function.entry_block().unwrap())
                .unwrap()
                .parameters
                .as_slice()
            else {
                panic!("one actual formal per target");
            };
            match function.entity(*formal).unwrap().ty {
                EntityType::Loan {
                    target: ty,
                    kind: LoanKind::Shared,
                } if matches!(module.type_kind(ty), Some(SsaTypeKind::RangeView { .. })) => {
                    assert!(observer.replace(target).is_none());
                }
                EntityType::Value(ty)
                    if matches!(
                        module.type_kind(ty),
                        Some(SsaTypeKind::SequentialContainer { .. })
                    ) =>
                {
                    assert!(consumer.replace(target).is_none());
                }
                _ => {}
            }
        }
        let (observer, consumer) = (observer.unwrap(), consumer.unwrap());
        assert_eq!(calls.iter().filter(|&&id| id == observer).count(), 1);
        assert_eq!(calls.iter().filter(|&&id| id == consumer).count(), 2);
        let symbol = |id: FunctionId| {
            assert_eq!(id.module(), entry.module());
            let name = &module.function(id).unwrap().name;
            assert!(!name.contains(['"', '\\']));
            format!("f{}.{}", id.index(), name)
        };
        let stages = [None, None, Some(symbol(observer)), Some(symbol(consumer))];
        let ir = crate::llvm::render_verified_program(&program).unwrap();
        let observed = monitored(&ir, &stages, &symbol(entry));
        execute(&observed, include_str!("native_hooks.c"),
            b"true: callee other, observed and consumed original Range backing\nfalse: caller other, observed and consumed original Range backing\n");
    }
}
