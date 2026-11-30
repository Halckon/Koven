use super::*;
use crate::ssa::model::TerminatorKind;
use lang_frontend::{ownership_checking::UnitLoweringFacts, type_checking::UnitExpressionId};

const ORIGINAL: &str = "fun read(xs: List<Int>) {}\nfun invoke(f: () -> Unit, n: Int) { val used = f() }\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean, early: Boolean) { val used = invoke(if (flag) ({ read(xs) }) else ({ read(ys) }), if (early) return else 0) }";

#[test]
fn original_callback_prefix_lowers_in_both_unit_layouts() {
    for rooted in [false, true] {
        for early in [true, false] {
            let text = if early {
                ORIGINAL.to_owned()
            } else {
                ORIGINAL.replace("if (early) return else 0", "if (early) 1 else 0")
            };
            let unit = if rooted {
                UnitSource::analyze_rooted("callback-prefix.ko", &text)
            } else {
                UnitSource::analyze("callback-prefix.ko", &text)
            }
            .expect("strict Unit");
            unit.assert_frontend_clean();
            let source_unit = unit.names().names().index().source_units()[0].id();
            let call = unit
                .parsed()
                .ast()
                .expressions()
                .iter()
                .find_map(|(id, node)| {
                    unit.sources()
                        .slice(node.span())
                        .ok()?
                        .starts_with("invoke(if (flag)")
                        .then_some(UnitExpressionId::new(source_unit, id))
                })
                .unwrap();
            assert!(unit.ownership().callback_cleanup(call).is_some());
            let (program, entry) = unit
                .lower_entry(unit.declaration("run", SymbolKind::Function))
                .expect("ordinary Refine");
            crate::ssa::verify::verify_program(&program).unwrap();
            crate::llvm::render_verified_program(&program).unwrap();
            let module = program.module(entry.module()).unwrap();
            let run = module.function(entry).unwrap();
            let arms: Vec<_> = run
                .instructions
                .iter()
                .filter_map(|inst| {
                    if let Operation::ClosureConstruct { closure, thunk, .. } = inst.operation {
                        Some((closure, thunk))
                    } else {
                        None
                    }
                })
                .collect();
            assert_eq!(arms.len(), 2);
            assert_ne!(arms[0].0, arms[1].0);
            assert_ne!(arms[0].1, arms[1].1);
            assert_eq!(
                run.instructions
                    .iter()
                    .filter(|inst| matches!(inst.operation, Operation::CallableViewOf { .. }))
                    .count(),
                2
            );
            let receiver_calls = run
                .instructions
                .iter()
                .filter_map(|inst| {
                    let Operation::DirectCall {
                        callee,
                        receiver: None,
                        arguments,
                    } = &inst.operation
                    else {
                        return None;
                    };
                    assert!(matches!(
                        arguments.as_slice(),
                        [EntityId::Loan(_), EntityId::Loan(_)]
                    ));
                    Some((*callee, inst.block))
                })
                .collect::<Vec<_>>();
            let [(left, lblock), (right, rblock)] = receiver_calls.as_slice() else {
                panic!("exact two branch-local dispatches");
            };
            assert_eq!(left, right);
            assert_ne!(lblock, rblock);
            assert_eq!(
                run.blocks
                    .iter()
                    .filter(|block| matches!(
                        block.terminator.as_ref().unwrap().kind,
                        TerminatorKind::Return { .. }
                    ))
                    .count(),
                if early { 3 } else { 1 }
            );
            for block in [*lblock, *rblock] {
                let items: Vec<_> = run
                    .block(block)
                    .unwrap()
                    .instructions
                    .iter()
                    .map(|id| run.instruction(*id).unwrap())
                    .collect();
                let dispatch = items
                    .iter()
                    .position(|inst| matches!(inst.operation, Operation::DirectCall { .. }))
                    .unwrap();
                assert!(
                    matches!(&items[dispatch + 1..], [end_scalar, end_view, end_environment, drop_env, drop_source]
                    if [end_scalar, end_view, end_environment].iter().all(|inst| matches!(inst.operation, Operation::BorrowEnd { .. }))
                        && [drop_env, drop_source].iter().all(|inst| matches!(inst.operation, Operation::Drop { .. })))
                );
                let TerminatorKind::Branch(edge) =
                    &run.block(block).unwrap().terminator.as_ref().unwrap().kind
                else {
                    panic!("Unit-only common continuation");
                };
                assert!(edge.arguments.is_empty());
            }
        }
    }
}

#[test]
fn original_callback_prefix_native_dispatches_only_selected_normal_paths() {
    let visible = ORIGINAL.replace(
        "fun read(xs: List<Int>) {}",
        "fun read(xs: List<Int>) { if (xs[0] == 7) { println(\"left\") } else { println(\"right\") } }",
    );
    let both = visible
        .replace("fun run(", "fun runNormal(")
        .replace("if (early) return else 0", "if (early) 1 else 0");
    let normal = both
        .lines()
        .find(|line| line.starts_with("fun runNormal"))
        .unwrap();
    let text = format!(
        "{visible}\n{normal}\nfun entry(): Unit {{ run(listOf(7), listOf(9), true, false); run(listOf(7), listOf(9), false, false); run(listOf(7), listOf(9), true, true); run(listOf(7), listOf(9), false, true); runNormal(listOf(7), listOf(9), true, true); runNormal(listOf(7), listOf(9), false, false) }}"
    );
    let ir =
        crate::native_tests::boxed_enum_tests::lower_to_llvm("callback-prefix-native.ko", &text);
    let output = crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(
        &ir,
        &[1, 0, 2, 3, 5, 4, 6, 7, 9, 8, 10, 11],
    );
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"left\nright\nleft\nright\n");
}

#[test]
fn original_callback_prefix_wrong_root_has_no_scoped_admission() {
    let text = ORIGINAL.replace("read(ys)", "read(xs)");
    let unit = UnitSource::analyze("callback-wrong-root.ko", &text).unwrap();
    assert!(
        unit.lower_entry(unit.declaration("run", SymbolKind::Function))
            .is_err()
    );
}
