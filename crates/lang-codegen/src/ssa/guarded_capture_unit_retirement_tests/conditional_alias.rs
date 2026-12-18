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
fn original_conditional_alias_borrowed_lowers_per_arm_in_both_layouts() {
    assert_borrowed_lowering(&ORIGINAL.replace("val used = chosen()", "val used = invoke(chosen)"));
}

#[test]
fn direct_conditional_holder_borrowed_lowers_per_arm_in_both_layouts() {
    assert_borrowed_lowering(&ORIGINAL.replace(
        "val chosen = f\nval used = chosen()",
        "val used = invoke(f)",
    ));
}

fn assert_borrowed_lowering(text: &str) {
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("alias-view.ko", text)
        } else {
            UnitSource::analyze("alias-view.ko", text)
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

const NESTED: &str = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, own ys: List<Int>, own zs: List<Int>, outer: Boolean, inner: Boolean) { val f: () -> Unit = if (outer) (if (inner) ({ read(xs) }) else ({ read(ys) })) else ({ read(zs) })\nval used = f() }";

#[test]
fn exact_nested_callable_lowers_original_three_leaves_in_both_layouts() {
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("nested-callable.ko", NESTED)
        } else {
            UnitSource::analyze("nested-callable.ko", NESTED)
        }
        .expect("strict Unit");
        unit.assert_frontend_clean();
        let (program, entry) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .expect("ordinary SSA");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let run = program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap();
        let start = &run.blocks[0];
        let [left, right, other, EntityId::Loan(outer), inner] = *start.parameters.as_slice()
        else {
            panic!("three owners and two real selectors");
        };
        let TerminatorKind::Conditional {
            condition,
            when_true: inner_edge,
            when_false: other_edge,
        } = &start.terminator.as_ref().unwrap().kind
        else {
            panic!("outer control");
        };
        let read = |block: &crate::ssa::model::Block, flag, result| {
            assert_eq!(block.instructions.len(), 1, "one actual selector read");
            let inst = run.instruction(block.instructions[0]).unwrap();
            assert_eq!(
                inst.operation,
                Operation::Read {
                    source: PlaceAccess::Loan(flag)
                }
            );
            assert_eq!(inst.results, [EntityId::Value(result)]);
        };
        read(start, outer, *condition);
        let middle = run.block(inner_edge.target).unwrap();
        let EntityId::Loan(inner_flag) = middle.parameters[inner_edge
            .arguments
            .iter()
            .position(|arg| *arg == inner)
            .unwrap()]
        else {
            panic!("inner flag forwarded along only the outer true edge");
        };
        let TerminatorKind::Conditional {
            condition,
            when_true,
            when_false,
        } = &middle.terminator.as_ref().unwrap().kind
        else {
            panic!("inner control only reached by outer true");
        };
        read(middle, inner_flag, *condition);
        let position = |arguments: &[EntityId], actual| {
            arguments.iter().position(|arg| *arg == actual).unwrap()
        };
        let roots = [left, right, other];
        let inner_roots =
            roots.map(|root| middle.parameters[position(&inner_edge.arguments, root)]);
        let mut concrete = Vec::new();
        let mut join_target = None;
        for (selected, (edge, inputs)) in [
            (when_true, inner_roots),
            (when_false, inner_roots),
            (other_edge, roots),
        ]
        .into_iter()
        .enumerate()
        {
            let block = run.block(edge.target).unwrap();
            let owners = inputs.map(|root| {
                let EntityId::Value(value) = block.parameters[position(&edge.arguments, root)]
                else {
                    panic!("concrete backing owner");
                };
                value
            });
            let ops = block
                .instructions
                .iter()
                .map(|id| run.instruction(*id).unwrap())
                .collect::<Vec<_>>();
            let [
                place,
                loan,
                form,
                skipped_first,
                skipped_second,
                call,
                environment,
                backing,
            ] = ops.as_slice()
            else {
                panic!(
                    "no selector re-read, one leaf invocation and three ordered owner drops: {ops:?}"
                );
            };
            assert_eq!(
                place.operation,
                Operation::RootPlace {
                    owner: owners[selected]
                }
            );
            let [EntityId::Loan(capture)] = loan.results.as_slice() else {
                panic!("real captured loan");
            };
            let Operation::ClosureConstruct {
                closure,
                thunk,
                captures,
            } = &form.operation
            else {
                panic!("concrete selected closure");
            };
            assert_eq!(captures, &[ClosureCaptureOperand::Shared(*capture)]);
            let [EntityId::Value(owner)] = form.results.as_slice() else {
                panic!("one environment");
            };
            let skipped = (0..3)
                .rev()
                .filter(|idx| *idx != selected)
                .collect::<Vec<_>>();
            assert_eq!(
                skipped_first.operation,
                Operation::Drop {
                    owner: owners[skipped[0]]
                }
            );
            assert_eq!(
                skipped_second.operation,
                Operation::Drop {
                    owner: owners[skipped[1]]
                }
            );
            assert_eq!(
                call.operation,
                Operation::CallableInvoke {
                    callable: *owner,
                    arguments: vec![]
                }
            );
            assert_eq!(environment.operation, Operation::Drop { owner: *owner });
            assert_eq!(
                backing.operation,
                Operation::Drop {
                    owner: owners[selected]
                }
            );
            let TerminatorKind::Branch(join) = &block.terminator.as_ref().unwrap().kind else {
                panic!("only Unit joins");
            };
            assert!(join.arguments.is_empty());
            assert!(join_target.is_none_or(|target| target == join.target));
            join_target = Some(join.target);
            assert!(
                !concrete
                    .iter()
                    .any(|(ty, body)| *ty == *closure || *body == *thunk)
            );
            concrete.push((*closure, *thunk));
        }
    }
}

#[test]
fn exact_nested_callable_native_observes_only_the_selected_leaf() {
    let source = NESTED.replace("fun read(xs: List<Int>) {}", "fun read(xs: List<Int>) { if (xs[0] == 7) { println(\"left\") } else { if (xs[0] == 9) { println(\"right\") } else { println(\"outer-false\") } } }");
    let source = format!(
        "{source}\nfun entry(): Unit {{ run(listOf(7), listOf(9), listOf(11), true, true); run(listOf(7), listOf(9), listOf(11), true, false); run(listOf(7), listOf(9), listOf(11), false, true); run(listOf(7), listOf(9), listOf(11), false, false) }}"
    );
    let ir =
        crate::native_tests::boxed_enum_tests::lower_to_llvm("nested-callable-native.ko", &source);
    let output = crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(
        &ir,
        &[2, 1, 0, 5, 3, 4, 7, 6, 8, 10, 9, 11],
    );
    crate::native_tests::boxed_enum_tests::assert_success(
        &output,
        b"left\nright\nouter-false\nouter-false\n",
    );
}

const OWNED_ALIAS: &str = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean) { var f: move () -> Unit = if (flag) (move { read(xs) }) else (move { read(ys) })\nval g = f\nval used = g() }";

#[test]
fn exact_owned_move_alias_invokes_and_drops_the_same_environment_in_both_layouts() {
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("owned-move-alias.ko", OWNED_ALIAS)
        } else {
            UnitSource::analyze("owned-move-alias.ko", OWNED_ALIAS)
        }
        .expect("strict original FE");
        unit.assert_frontend_clean();
        let (program, entry) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .expect("ordinary SSA");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let run = module.function(entry).unwrap();
        let start = &run.blocks[0];
        let [left, right, EntityId::Loan(flag)] = *start.parameters.as_slice() else {
            panic!("real roots and flag");
        };
        let TerminatorKind::Conditional {
            condition,
            when_true,
            when_false,
        } = &start.terminator.as_ref().unwrap().kind
        else {
            panic!("one original selector");
        };
        let [read] = start.instructions.as_slice() else {
            panic!("only one selector read");
        };
        let read = run.instruction(*read).unwrap();
        assert_eq!(
            read.operation,
            Operation::Read {
                source: PlaceAccess::Loan(flag)
            }
        );
        assert_eq!(read.results, [EntityId::Value(*condition)]);

        let mut concrete = Vec::new();
        for (index, edge) in [when_true, when_false].into_iter().enumerate() {
            let body = run.block(edge.target).unwrap();
            let owners = [left, right].map(|param| {
                let index = edge.arguments.iter().position(|id| *id == param).unwrap();
                let EntityId::Value(owner) = body.parameters[index] else {
                    panic!("original backing owner");
                };
                owner
            });
            let ops = body
                .instructions
                .iter()
                .map(|id| run.instruction(*id).unwrap())
                .collect::<Vec<_>>();
            let [form, skipped, invoke, drop] = ops.as_slice() else {
                panic!("no standalone selected drop or caller BorrowEnd: {ops:?}");
            };
            let Operation::ClosureConstruct {
                closure,
                thunk,
                captures,
            } = &form.operation
            else {
                panic!("physical selected capture");
            };
            assert_eq!(captures, &[ClosureCaptureOperand::Owned(owners[index])]);
            let [EntityId::Value(dest)] = form.results.as_slice() else {
                panic!("actual destination environment");
            };
            assert_eq!(
                skipped.operation,
                Operation::Drop {
                    owner: owners[1 - index]
                }
            );
            assert_eq!(
                invoke.operation,
                Operation::CallableInvoke {
                    callable: *dest,
                    arguments: vec![]
                }
            );
            assert_eq!(drop.operation, Operation::Drop { owner: *dest });
            let TerminatorKind::Branch(join) = &body.terminator.as_ref().unwrap().kind else {
                panic!("Unit merge");
            };
            assert!(join.arguments.is_empty());
            concrete.push((*closure, *thunk, join.target));
        }
        assert_ne!(concrete[0].0, concrete[1].0);
        assert_ne!(concrete[0].1, concrete[1].1);
        assert_eq!(concrete[0].2, concrete[1].2);
    }
}

#[test]
fn exact_owned_move_alias_native_recursively_releases_the_selected_field_once() {
    let text = OWNED_ALIAS.replace(
        "fun read(xs: List<Int>) {}",
        "fun read(xs: List<Int>) { if (xs[0] == 7) { println(\"left\") } else { println(\"right\") } }",
    );
    let text = format!(
        "{text}\nfun entry(): Unit {{ run(listOf(7), listOf(9), true); run(listOf(7), listOf(9), false) }}"
    );
    let ir =
        crate::native_tests::boxed_enum_tests::lower_to_llvm("owned-move-alias-native.ko", &text);
    let output =
        crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(&ir, &[1, 0, 2, 3]);
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"left\nright\n");
}

const REPLACEMENT_CHOICE: &str = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, own ys: List<Int>, own zs: List<Int>, flag: Boolean) { var f: () -> Unit = { read(xs) }\nf = if (flag) { val observed = f()\nval replacement: () -> Unit = { read(ys) }\nreplacement } else { val observed = f()\nval replacement: () -> Unit = { read(zs) }\nreplacement }\nval used = f() }";

#[test]
fn exact_replacement_choice_lowers_the_original_acquisition_before_old_destruction() {
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("replacement-choice.ko", REPLACEMENT_CHOICE)
        } else {
            UnitSource::analyze("replacement-choice.ko", REPLACEMENT_CHOICE)
        }
        .expect("strict Unit");
        unit.assert_frontend_clean();
        let (program, entry) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .expect("ordinary SSA");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let run = module.function(entry).unwrap();
        let start = &run.blocks[0];
        let [xs, ys, zs, EntityId::Loan(flag)] = *start.parameters.as_slice() else {
            panic!("actual inputs");
        };
        let TerminatorKind::Conditional {
            condition,
            when_true,
            when_false,
        } = &start.terminator.as_ref().unwrap().kind
        else {
            panic!("one conditional evaluating original flag");
        };
        let ops = start
            .instructions
            .iter()
            .map(|id| run.instruction(*id).unwrap())
            .collect::<Vec<_>>();
        let [place, loan, old, read] = ops.as_slice() else {
            panic!("old concrete environment formed before branch");
        };
        let EntityId::Value(x) = xs else {
            panic!("root owner");
        };
        assert_eq!(place.operation, Operation::RootPlace { owner: x });
        let [EntityId::Loan(old_loan)] = loan.results.as_slice() else {
            panic!("actual old capture");
        };
        let Operation::ClosureConstruct {
            closure: old_type,
            thunk: old_thunk,
            captures,
        } = &old.operation
        else {
            panic!("old closure");
        };
        assert_eq!(captures, &[ClosureCaptureOperand::Shared(*old_loan)]);
        let [old_owner] = old.results.as_slice() else {
            panic!("sole old env");
        };
        assert_eq!(
            read.operation,
            Operation::Read {
                source: PlaceAccess::Loan(flag)
            }
        );
        assert_eq!(read.results, [EntityId::Value(*condition)]);
        let mut physical = vec![(*old_type, *old_thunk)];
        let mut join_at = None;
        for (index, edge) in [when_true, when_false].into_iter().enumerate() {
            let body = run.block(edge.target).unwrap();
            let forwarded = |param| {
                let index = edge.arguments.iter().position(|id| *id == param).unwrap();
                let EntityId::Value(value) = body.parameters[index] else {
                    panic!("actual input");
                };
                value
            };
            let old = forwarded(*old_owner);
            let old_root = forwarded(xs);
            let roots = [ys, zs].map(forwarded);
            let ops = body
                .instructions
                .iter()
                .map(|id| run.instruction(*id).unwrap())
                .collect::<Vec<_>>();
            let [
                call_old,
                place,
                new_loan,
                formation,
                skipped,
                drop_old,
                drop_old_source,
                call_new,
                drop_new,
                drop_new_source,
            ] = ops.as_slice()
            else {
                panic!("precise acquisition, retirement, commit and final call order: {ops:?}");
            };
            assert_eq!(
                call_old.operation,
                Operation::CallableInvoke {
                    callable: old,
                    arguments: vec![]
                }
            );
            assert_eq!(
                place.operation,
                Operation::RootPlace {
                    owner: roots[index]
                }
            );
            let [EntityId::Loan(capture)] = new_loan.results.as_slice() else {
                panic!("actual replacement capture");
            };
            let Operation::ClosureConstruct {
                closure,
                thunk,
                captures,
            } = &formation.operation
            else {
                panic!("real new environment");
            };
            assert_eq!(captures, &[ClosureCaptureOperand::Shared(*capture)]);
            let [EntityId::Value(new)] = formation.results.as_slice() else {
                panic!("same acquired new owner");
            };
            assert_eq!(
                skipped.operation,
                Operation::Drop {
                    owner: roots[1 - index]
                }
            );
            assert_eq!(drop_old.operation, Operation::Drop { owner: old });
            assert_eq!(
                drop_old_source.operation,
                Operation::Drop { owner: old_root }
            );
            assert_eq!(
                call_new.operation,
                Operation::CallableInvoke {
                    callable: *new,
                    arguments: vec![]
                }
            );
            assert_eq!(drop_new.operation, Operation::Drop { owner: *new });
            assert_eq!(
                drop_new_source.operation,
                Operation::Drop {
                    owner: roots[index]
                }
            );
            assert!(
                physical
                    .iter()
                    .all(|(ty, body)| *ty != *closure && *body != *thunk)
            );
            physical.push((*closure, *thunk));
            let TerminatorKind::Branch(join) = &body.terminator.as_ref().unwrap().kind else {
                panic!("Unit join");
            };
            assert!(join.arguments.is_empty());
            assert!(join_at.is_none_or(|current| current == join.target));
            join_at = Some(join.target);
        }
    }
}

#[test]
fn exact_replacement_choice_native_calls_old_then_selected_and_releases_each_once() {
    let source=REPLACEMENT_CHOICE.replace("fun read(xs: List<Int>) {}",
        "fun read(xs: List<Int>) { if (xs[0] == 7) { println(\"old\") } else { if (xs[0] == 9) { println(\"left\") } else { println(\"right\") } } }");
    let source = format!(
        "{source}\nfun entry(): Unit {{ run(listOf(7), listOf(9), listOf(11), true); run(listOf(7), listOf(9), listOf(11), false) }}"
    );
    let ir = crate::native_tests::boxed_enum_tests::lower_to_llvm(
        "replacement-choice-native.ko",
        &source,
    );
    let output = crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(
        &ir,
        &[2, 0, 1, 4, 3, 5],
    );
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"old\nleft\nold\nright\n");
}

// Supersedes the original one-call limit: the same source with one extra
// direct invocation is now covered positively; the third remains a negative.
#[test]
fn conditional_alias_reuses_each_selected_capture_until_its_second_call() {
    use crate::ssa::model::TerminatorKind;
    let source = ORIGINAL.replace(
        "val used = chosen()",
        "val first = chosen()
val used = chosen()",
    );
    for rooted in [false, true] {
        let analyze = |text| {
            match rooted {
                true => UnitSource::analyze_rooted("twice-selected-alias.ko", text),
                false => UnitSource::analyze("twice-selected-alias.ko", text),
            }
            .unwrap()
        };
        let unit = analyze(&source);
        unit.assert_frontend_clean();
        let (program, entry) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .expect("the two-call guarded receipt must be consumed by ordinary Refine");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let function = program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap();
        let start = function.block(function.entry_block().unwrap()).unwrap();
        let [EntityId::Value(left), EntityId::Value(right), _] = start.parameters.as_slice() else {
            panic!("two originals and one condition");
        };
        let TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } = &start.terminator.as_ref().unwrap().kind
        else {
            panic!("one source condition chooses the two concrete arms");
        };
        for (edge, selected, unselected) in
            [(when_true, *left, *right), (when_false, *right, *left)]
        {
            let arm = function.block(edge.target).unwrap();
            let actual = |value| {
                let i = edge
                    .arguments
                    .iter()
                    .position(|&argument| argument == EntityId::Value(value))
                    .unwrap();
                let EntityId::Value(value) = arm.parameters[i] else {
                    unreachable!()
                };
                value
            };
            let (selected, unselected) = (actual(selected), actual(unselected));
            let mut form = None;
            let mut events = Vec::new();
            for id in &arm.instructions {
                let inst = &function.instructions[id.index()];
                match inst.operation {
                    Operation::ClosureConstruct { .. } => {
                        let [EntityId::Value(value)] = inst.results.as_slice() else {
                            unreachable!()
                        };
                        assert!(form.replace(*value).is_none());
                        events.push("form");
                    }
                    Operation::CallableInvoke { callable, .. } => {
                        assert_eq!(Some(callable), form);
                        events.push("invoke");
                    }
                    Operation::Drop { owner } if Some(owner) == form => events.push("end-env"),
                    Operation::Drop { owner } if owner == selected => events.push("end-selected"),
                    Operation::Drop { owner } if owner == unselected => {
                        events.push("drop-unselected")
                    }
                    _ => {}
                }
            }
            assert_eq!(
                events,
                [
                    "form",
                    "drop-unselected",
                    "invoke",
                    "invoke",
                    "end-env",
                    "end-selected"
                ]
            );
        }

        // Another ordinary use is not silently collapsed into the terminal one.
        let third = source.replace(
            "val used = chosen()",
            "val middle = chosen()
val used = chosen()",
        );
        let unit = analyze(&third);
        unit.assert_frontend_clean();
        assert!(
            unit.lower_entry(unit.declaration("run", SymbolKind::Function))
                .is_err()
        );
    }
}

#[path = "conditional_alias_twice_native.rs"]
mod twice_native;

#[path = "conditional_alias_for.rs"]
mod retained_for;

#[path = "same_root_owned.rs"]
mod same_root_owned;

#[path = "preformed_view.rs"]
mod preformed_view;
