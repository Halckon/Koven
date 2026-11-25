use super::*;
use crate::ssa::model::{PlaceAccess, TerminatorKind};

const ORIGINAL: &str = "fun read(xs: List<Int>) {}\nfun invoke(f: () -> Unit) { val used = f() }\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean) { val f: () -> Unit = if (flag) ({ read(xs) }) else ({ read(ys) })\nval chosen = f\nval used = chosen() }";

#[test]
fn original_conditional_alias_lowers_per_arm_in_both_unit_layouts() {
    assert_alias_lowering(ORIGINAL);
}

#[test]
fn original_conditional_alias_when_lowers_per_arm_in_both_layouts() {
    assert_alias_lowering(&original_when());
}

fn original_when() -> String {
    ORIGINAL.replace(
        "if (flag) ({ read(xs) }) else ({ read(ys) })",
        "when { flag -> ({ read(xs) })\nelse -> ({ read(ys) }) }",
    )
}

fn assert_alias_lowering(text: &str) {
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("conditional-alias.ko", text)
        } else {
            UnitSource::analyze("conditional-alias.ko", text)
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
        let block = &run.blocks[0];
        let [left, right, EntityId::Loan(flag)] = block.parameters.as_slice() else {
            panic!("original roots and flag")
        };
        let TerminatorKind::Conditional {
            condition,
            when_true,
            when_false,
        } = &block.terminator.as_ref().unwrap().kind
        else {
            panic!("one original selector")
        };
        assert_eq!(
            block
                .instructions
                .iter()
                .filter(|id| {
                    let inst = run.instruction(**id).unwrap();
                    inst.operation
                        == (Operation::Read {
                            source: PlaceAccess::Loan(*flag),
                        })
                        && inst.results == [EntityId::Value(*condition)]
                })
                .count(),
            1
        );
        let mut physical = Vec::new();
        let mut target = None;
        for (index, edge) in [when_true, when_false].into_iter().enumerate() {
            let body = run.block(edge.target).unwrap();
            let forwarded = |entity| {
                let index = edge
                    .arguments
                    .iter()
                    .position(|arg| *arg == entity)
                    .unwrap();
                let EntityId::Value(value) = body.parameters[index] else {
                    panic!("owned root")
                };
                value
            };
            let roots = [forwarded(*left), forwarded(*right)];
            let ops = body
                .instructions
                .iter()
                .map(|id| run.instruction(*id).unwrap())
                .collect::<Vec<_>>();
            let [place, loan, form, skipped, invoke, environment, backing] = ops.as_slice() else {
                panic!("original branch forms, invokes and ends exactly one closure: {ops:?}");
            };
            assert_eq!(
                place.operation,
                Operation::RootPlace {
                    owner: roots[index]
                }
            );
            let [EntityId::Loan(capture)] = loan.results.as_slice() else {
                panic!("actual shared loan")
            };
            let Operation::ClosureConstruct {
                closure,
                thunk,
                captures,
            } = &form.operation
            else {
                panic!("actual physical instance")
            };
            assert_eq!(captures, &[ClosureCaptureOperand::Shared(*capture)]);
            let [EntityId::Value(owner)] = form.results.as_slice() else {
                panic!("selected owner")
            };
            assert_eq!(
                skipped.operation,
                Operation::Drop {
                    owner: roots[1 - index]
                }
            );
            assert_eq!(
                invoke.operation,
                Operation::CallableInvoke {
                    callable: *owner,
                    arguments: Vec::new()
                }
            );
            assert_eq!(environment.operation, Operation::Drop { owner: *owner });
            assert_eq!(
                backing.operation,
                Operation::Drop {
                    owner: roots[index]
                }
            );
            let TerminatorKind::Branch(join) = &body.terminator.as_ref().unwrap().kind else {
                panic!("Unit join")
            };
            assert!(join.arguments.is_empty());
            assert!(target.is_none_or(|prior| prior == join.target));
            target = Some(join.target);
            physical.push((*closure, *thunk));
        }
        assert_ne!(physical[0].0, physical[1].0);
        assert_ne!(physical[0].1, physical[1].1);
    }
}

#[test]
fn original_conditional_alias_native_dispatches_once_and_releases_selected_last() {
    assert_alias_native(ORIGINAL);
}

#[test]
fn original_conditional_alias_when_native_dispatches_once_on_each_entry() {
    assert_alias_native(&original_when());
}

fn assert_alias_native(text: &str) {
    let source = text.replace("fun read(xs: List<Int>) {}",
        "fun read(xs: List<Int>) { if (xs[0] == 7) { println(\"left\") } else { println(\"right\") } }");
    let source = format!(
        "{source}\nfun entry(): Unit {{ run(listOf(7), listOf(9), true); run(listOf(7), listOf(9), false) }}"
    );
    let ir = crate::native_tests::boxed_enum_tests::lower_to_llvm(
        "conditional-alias-native.ko",
        &source,
    );
    let output =
        crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(&ir, &[1, 0, 2, 3]);
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"left\nright\n");
}

#[test]
fn original_conditional_alias_with_an_extra_use_stays_closed() {
    let source = ORIGINAL.replace(
        "val used = chosen()",
        "val used = chosen()\nval again = chosen()",
    );
    let unit = UnitSource::analyze("conditional-alias-extra-use.ko", &source).unwrap();
    assert!(
        unit.lower_entry(unit.declaration("run", SymbolKind::Function))
            .is_err()
    );
}

#[test]
fn original_conditional_alias_borrowed_lowers_per_arm_in_both_layouts() {
    let text = ORIGINAL.replace("val used = chosen()", "val used = invoke(chosen)");
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("alias-view.ko", &text)
        } else {
            UnitSource::analyze("alias-view.ko", &text)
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
        let first = &run.blocks[0];
        let [left, right, _] = first.parameters.as_slice() else {
            panic!("source owners")
        };
        let TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } = &first.terminator.as_ref().unwrap().kind
        else {
            panic!("original condition")
        };
        let mut targets = Vec::new();
        let mut forms = Vec::new();
        let mut merges = Vec::new();
        for (index, edge) in [when_true, when_false].into_iter().enumerate() {
            let body = run.block(edge.target).unwrap();
            let forwarded = |entity| {
                let index = edge
                    .arguments
                    .iter()
                    .position(|arg| *arg == entity)
                    .unwrap();
                let EntityId::Value(value) = body.parameters[index] else {
                    panic!("physical owner")
                };
                value
            };
            let roots = [forwarded(*left), forwarded(*right)];
            let ops = body
                .instructions
                .iter()
                .map(|id| run.instruction(*id).unwrap())
                .collect::<Vec<_>>();
            let [
                place,
                captured,
                form,
                skipped,
                env_place,
                shared,
                view,
                dispatch,
                view_end,
                shared_end,
                env_drop,
                backing,
            ] = ops.as_slice()
            else {
                panic!("branch-local callable view and ordered actual teardown: {ops:?}");
            };
            assert_eq!(
                place.operation,
                Operation::RootPlace {
                    owner: roots[index]
                }
            );
            let Operation::ClosureConstruct {
                closure,
                thunk,
                captures,
            } = &form.operation
            else {
                panic!("selected formation");
            };
            let [EntityId::Loan(child)] = captured.results.as_slice() else {
                panic!("actual shared capture")
            };
            assert_eq!(captures, &[ClosureCaptureOperand::Shared(*child)]);
            let [EntityId::Value(owner)] = form.results.as_slice() else {
                panic!("physical chosen")
            };
            assert_eq!(
                skipped.operation,
                Operation::Drop {
                    owner: roots[1 - index]
                }
            );
            assert_eq!(env_place.operation, Operation::RootPlace { owner: *owner });
            let [EntityId::Loan(shared)] = shared.results.as_slice() else {
                panic!("lent selected environment")
            };
            let [EntityId::Loan(lent)] = view.results.as_slice() else {
                panic!("actual callable view")
            };
            assert_eq!(
                view.operation,
                Operation::CallableViewOf { source: *shared }
            );
            let Operation::DirectCall {
                callee,
                receiver: None,
                arguments,
            } = &dispatch.operation
            else {
                panic!("one original invoke target")
            };
            assert_eq!(arguments, &[EntityId::Loan(*lent)]);
            assert_eq!(view_end.operation, Operation::BorrowEnd { loan: *lent });
            assert_eq!(shared_end.operation, Operation::BorrowEnd { loan: *shared });
            assert_eq!(env_drop.operation, Operation::Drop { owner: *owner });
            assert_eq!(
                backing.operation,
                Operation::Drop {
                    owner: roots[index]
                }
            );
            let TerminatorKind::Branch(join) = &body.terminator.as_ref().unwrap().kind else {
                panic!("Unit merge")
            };
            assert!(join.arguments.is_empty());
            targets.push(*callee);
            forms.push((*closure, *thunk));
            merges.push(join.target);
        }
        assert_eq!(targets[0], targets[1]);
        assert_ne!(forms[0].0, forms[1].0);
        assert_ne!(forms[0].1, forms[1].1);
        assert_eq!(merges[0], merges[1]);
        assert!(
            module
                .function(targets[0])
                .unwrap()
                .instructions
                .iter()
                .any(|item| matches!(item.operation, Operation::CallableInvokeView { .. }))
        );
    }
}

#[test]
fn original_conditional_alias_borrowed_native_observes_selected_once() {
    let text = ORIGINAL.replace("val used = chosen()", "val used = invoke(chosen)").replace(
        "fun read(xs: List<Int>) {}",
        "fun read(xs: List<Int>) { if (xs[0] == 7) { println(\"left\") } else { println(\"right\") } }",
    );
    let text = format!(
        "{text}\nfun entry(): Unit {{ run(listOf(7), listOf(9), true); run(listOf(7), listOf(9), false) }}"
    );
    let llvm = crate::native_tests::boxed_enum_tests::lower_to_llvm("alias-view-native.ko", &text);
    let output = crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(
        &llvm,
        &[1, 0, 2, 3],
    );
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"left\nright\n");
}

#[test]
fn original_conditional_alias_borrowed_extra_use_is_not_admitted() {
    let text = ORIGINAL.replace(
        "val used = chosen()",
        "val used = invoke(chosen)\nval also = invoke(chosen)",
    );
    let unit = UnitSource::analyze("alias-view-extra.ko", &text).unwrap();
    assert!(
        unit.lower_entry(unit.declaration("run", SymbolKind::Function))
            .is_err()
    );
}
