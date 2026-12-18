//! A conditional holder consumes only the selected pre-existing environment.
use super::{ClosureCaptureOperand, EntityId, Operation, SymbolKind, UnitSource};
use crate::native_tests::boxed_enum_tests::{
    assert_success, lower_to_llvm, run_counted_allocations_in_order,
};
use crate::ssa::model::{LoanKind, TerminatorKind};

const SOURCE: &str = r#"
fun read(xs: List<Int>) { if (xs[0] == 7) { println("left") } else { println("right") } }
fun invoke(f: () -> Unit) { val once = f(); val twice = f() }
fun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean) {
    val one: () -> Unit = { read(xs) }
    val two: () -> Unit = { read(ys) }
    val selected = if (flag) one else two
    val used = invoke(selected)
}
"#;

#[test]
fn preformed_conditional_holder_never_reconstructs_an_environment_in_either_arm() {
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("preformed-view.ko", SOURCE)
        } else {
            UnitSource::analyze("preformed-view.ko", SOURCE)
        }
        .expect("strict Unit");
        unit.assert_frontend_clean();
        let (program, entry) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .expect("ordinary Unit");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let run = module.function(entry).unwrap();
        let prologue = &run.blocks[0];
        let [EntityId::Value(left), EntityId::Value(right), _] = prologue.parameters.as_slice()
        else {
            panic!("original owned roots and selector");
        };
        let roots = [*left, *right];
        let ops = |block: &crate::ssa::model::Block| {
            block
                .instructions
                .iter()
                .map(|id| run.instruction(*id).unwrap())
                .collect::<Vec<_>>()
        };
        let first = ops(prologue);
        let forms = first
            .iter()
            .filter(|inst| matches!(inst.operation, Operation::ClosureConstruct { .. }))
            .copied()
            .collect::<Vec<_>>();
        let [left, right] = forms.as_slice() else {
            panic!("exactly two prologue closures, one per original root");
        };
        let forms = [*left, *right].map(|inst| {
            let Operation::ClosureConstruct {
                thunk, captures, ..
            } = &inst.operation
            else {
                unreachable!();
            };
            let ([ClosureCaptureOperand::Shared(capture)], [EntityId::Value(env)]) =
                (captures.as_slice(), inst.results.as_slice())
            else {
                panic!("one physical owner and one Shared capture");
            };
            let capture_op = first
                .iter()
                .find(|inst| inst.results == [EntityId::Loan(*capture)])
                .unwrap();
            let Operation::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            } = &capture_op.operation
            else {
                panic!("preformed capture begins on its original root");
            };
            let place_op = first
                .iter()
                .find(|inst| inst.results == [EntityId::Place(*place)])
                .unwrap();
            (*env, *thunk, &place_op.operation)
        });
        assert_ne!(forms[0].0, forms[1].0);
        assert_ne!(forms[0].1, forms[1].1);
        for (index, (_, _, place)) in forms.iter().enumerate() {
            assert_eq!(
                **place,
                Operation::RootPlace {
                    owner: roots[index]
                }
            );
        }
        let TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } = &prologue.terminator.as_ref().unwrap().kind
        else {
            panic!("the original selector branches after the two formations");
        };
        assert_eq!(run.blocks.len(), 4);
        let mut target = None;
        let mut merge = None;
        for (index, edge) in [when_true, when_false].into_iter().enumerate() {
            let branch = run.block(edge.target).unwrap();
            let forwarded = |value| {
                let mut args = edge
                    .arguments
                    .iter()
                    .enumerate()
                    .filter(|(_, arg)| **arg == EntityId::Value(value));
                let (pos, _) = args.next().expect("actual prologue owner forwarded");
                assert!(args.next().is_none(), "owner is forwarded only once");
                let EntityId::Value(owner) = branch.parameters[pos] else {
                    panic!("owned branch argument");
                };
                owner
            };
            let selected = forwarded(forms[index].0);
            let skipped = forwarded(forms[1 - index].0);
            let instructions = ops(branch);
            let [
                skip_env,
                skip_root,
                place,
                parent,
                view,
                call,
                end_view,
                end_parent,
                drop_env,
                drop_root,
            ] = instructions.as_slice()
            else {
                panic!("one preformed view and exact ordered branch cleanup: {instructions:?}");
            };
            assert_eq!(skip_env.operation, Operation::Drop { owner: skipped });
            assert_eq!(
                skip_root.operation,
                Operation::Drop {
                    owner: forwarded(roots[1 - index])
                }
            );
            assert_eq!(place.operation, Operation::RootPlace { owner: selected });
            let (
                [EntityId::Place(env_place)],
                [EntityId::Loan(parent_loan)],
                [EntityId::Loan(view_loan)],
            ) = (
                place.results.as_slice(),
                parent.results.as_slice(),
                view.results.as_slice(),
            )
            else {
                panic!("original environment, parent loan, and child callable view");
            };
            assert_eq!(
                parent.operation,
                Operation::BorrowBegin {
                    place: *env_place,
                    kind: LoanKind::Shared
                }
            );
            assert_eq!(
                view.operation,
                Operation::CallableViewOf {
                    source: *parent_loan
                }
            );
            let Operation::DirectCall {
                callee,
                receiver: None,
                arguments,
            } = &call.operation
            else {
                panic!("the synchronous view is delivered once to the direct callee");
            };
            assert_eq!(arguments, &[EntityId::Loan(*view_loan)]);
            assert!(target.is_none_or(|prior| prior == *callee));
            target = Some(*callee);
            assert_eq!(
                end_view.operation,
                Operation::BorrowEnd { loan: *view_loan }
            );
            assert_eq!(
                end_parent.operation,
                Operation::BorrowEnd { loan: *parent_loan }
            );
            // Dropping the environment retires its original capture loan.
            assert_eq!(drop_env.operation, Operation::Drop { owner: selected });
            assert_eq!(
                drop_root.operation,
                Operation::Drop {
                    owner: forwarded(roots[index])
                }
            );
            let TerminatorKind::Branch(join) = &branch.terminator.as_ref().unwrap().kind else {
                panic!("Unit arm continues to the join");
            };
            assert!(join.arguments.is_empty());
            assert!(merge.is_none_or(|prior| prior == join.target));
            merge = Some(join.target);
        }
        let join = run.block(merge.unwrap()).unwrap();
        assert!(join.parameters.is_empty() && join.instructions.is_empty());
        assert!(matches!(
            &join.terminator.as_ref().unwrap().kind,
            TerminatorKind::Return { values } if values.is_empty()
        ));
        assert_eq!(
            module
                .function(target.unwrap())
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
fn preformed_conditional_holder_native_releases_skipped_before_selected_once() {
    let source = format!(
        "{SOURCE}\nfun entry(): Unit {{ run(listOf(7), listOf(9), true); run(listOf(7), listOf(9), false) }}"
    );
    let ir = lower_to_llvm("preformed-view-native.ko", &source);
    let output = run_counted_allocations_in_order(&ir, &[1, 0, 2, 3]);
    assert_success(&output, b"left\nleft\nright\nright\n");
}
