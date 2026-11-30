use super::*;
use crate::ssa::model::{PlaceAccess, TerminatorKind};
use lang_frontend::{ownership_checking::UnitLoweringFacts, type_checking::UnitExpressionId};

const ORIGINAL: &str = "fun read(xs: List<Int>) {}\nfun invoke(f: () -> Unit, n: Int) { val used = f() }\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean, early: Boolean) { val first: (Int) -> Unit = { n -> read(xs) }\nval second: (Int) -> Unit = { n -> read(ys) }\nval used = (if (flag) first else second)(if (early) return else 0) }";

#[test]
fn original_named_callable_argument_return_lowers_in_both_unit_layouts() {
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("named-callable.ko", ORIGINAL)
        } else {
            UnitSource::analyze("named-callable.ko", ORIGINAL)
        }
        .expect("exact original enters strict Unit");
        unit.assert_frontend_clean();
        let source_unit = unit.names().names().index().source_units()[0].id();
        let call = unit
            .parsed()
            .ast()
            .expressions()
            .iter()
            .find_map(|(id, node)| {
                (unit.sources().slice(node.span())
                    == Ok("(if (flag) first else second)(if (early) return else 0)"))
                .then_some(UnitExpressionId::new(source_unit, id))
            })
            .unwrap();
        assert!(unit.ownership().named_callable_cleanup(call).is_some());
        let (program, entry) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .expect("ordinary Unit lower with selected argument exit");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let run = program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap();
        let instructions = |block: &crate::ssa::model::Block| {
            block
                .instructions
                .iter()
                .map(|id| run.instruction(*id).unwrap())
                .collect::<Vec<_>>()
        };
        let first = &run.blocks[0];
        let forms = instructions(first)
            .into_iter()
            .filter_map(|inst| {
                let Operation::ClosureConstruct {
                    closure, captures, ..
                } = &inst.operation
                else {
                    return None;
                };
                let [ClosureCaptureOperand::Shared(child)] = captures.as_slice() else {
                    panic!("real shared capture")
                };
                let [EntityId::Value(owner)] = inst.results.as_slice() else {
                    panic!("real environment")
                };
                Some((*closure, *child, *owner))
            })
            .collect::<Vec<_>>();
        assert_eq!(forms.len(), 2);
        assert_ne!(forms[0].0, forms[1].0);
        assert_ne!(forms[0].1, forms[1].1);
        let TerminatorKind::Conditional {
            condition,
            when_true,
            when_false,
        } = &first.terminator.as_ref().unwrap().kind
        else {
            panic!("select callee once")
        };
        let [xs, ys, flag, early] = first.parameters.as_slice() else {
            panic!("original ABI")
        };
        let roots = [*xs, *ys];
        let reads = |block: &crate::ssa::model::Block, source: EntityId, result| {
            instructions(block)
                .iter()
                .filter(|inst| {
                    matches!(inst.operation, Operation::Read { source: PlaceAccess::Loan(input) } if EntityId::Loan(input) == source)
                        && inst.results == [EntityId::Value(result)]
                })
                .count()
        };
        assert_eq!(reads(first, *flag, *condition), 1);
        let forward = |edge: &crate::ssa::model::Edge, incoming: EntityId| {
            let block = run.block(edge.target).unwrap();
            edge.arguments
                .iter()
                .position(|value| *value == incoming)
                .map(|index| block.parameters[index])
                .expect("physical identity transported on edge")
        };
        let mut join = None;
        for (index, selecting) in [when_true, when_false].into_iter().enumerate() {
            let branch = run.block(selecting.target).unwrap();
            let TerminatorKind::Conditional {
                condition,
                when_true: transfer,
                when_false: dispatch,
            } = &branch.terminator.as_ref().unwrap().kind
            else {
                panic!("evaluate early once on this selected arm")
            };
            assert_eq!(reads(branch, forward(selecting, *early), *condition), 1);
            let owner = forward(selecting, EntityId::Value(forms[index].2));
            let backing = forward(selecting, roots[index]);
            let skipped = forward(selecting, EntityId::Value(forms[1 - index].2));
            let skipped_backing = forward(selecting, roots[1 - index]);
            let retired = |inst: &&crate::ssa::model::Instruction| match inst.operation {
                Operation::Drop { owner } => Some(EntityId::Value(owner)),
                _ => None,
            };
            let before = instructions(branch)
                .iter()
                .filter_map(retired)
                .collect::<Vec<_>>();
            assert_eq!(before, [skipped, skipped_backing]);
            let early = run.block(transfer.target).unwrap();
            assert!(matches!(
                early.terminator.as_ref().unwrap().kind,
                TerminatorKind::Return { .. }
            ));
            let ops = instructions(early);
            assert!(
                !ops.iter()
                    .any(|inst| matches!(inst.operation, Operation::CallableInvoke { .. }))
            );
            let early_drops = ops.iter().filter_map(retired).collect::<Vec<_>>();
            assert_eq!(
                early_drops,
                [forward(transfer, owner), forward(transfer, backing)]
            );
            let normal = run.block(dispatch.target).unwrap();
            let ops = instructions(normal);
            let [literal, place, begin, invoke, end, ..] = ops.as_slice() else {
                panic!("actual scalar operand and shared ABI");
            };
            let [EntityId::Value(scalar)] = literal.results.as_slice() else {
                panic!("scalar value")
            };
            let [EntityId::Place(root)] = place.results.as_slice() else {
                panic!("scalar place")
            };
            let [EntityId::Loan(loan)] = begin.results.as_slice() else {
                panic!("scalar loan")
            };
            assert_eq!(
                literal.operation,
                Operation::Constant(crate::ssa::model::ScalarConstant::Integer(0))
            );
            assert_eq!(place.operation, Operation::RootPlace { owner: *scalar });
            assert!(
                matches!(begin.operation, Operation::BorrowBegin { place, .. } if place == *root)
            );
            assert!(
                matches!(&invoke.operation, Operation::CallableInvoke { callable, arguments }
                if EntityId::Value(*callable) == forward(dispatch, owner) && arguments == &[EntityId::Loan(*loan)])
            );
            assert_eq!(end.operation, Operation::BorrowEnd { loan: *loan });
            assert_eq!(
                ops.iter().filter_map(retired).collect::<Vec<_>>(),
                [forward(dispatch, owner), forward(dispatch, backing)]
            );
            let TerminatorKind::Branch(edge) = &normal.terminator.as_ref().unwrap().kind else {
                panic!("Unit merge")
            };
            assert!(edge.arguments.is_empty());
            assert!(join.is_none_or(|target| target == edge.target));
            join = Some(edge.target);
        }
    }
}

#[test]
fn original_named_callable_argument_return_native_executes_four_paths() {
    let visible = ORIGINAL.replace(
        "fun read(xs: List<Int>) {}",
        "fun read(xs: List<Int>) { if (xs[0] == 7) { println(\"left\") } else { println(\"right\") } }",
    );
    let text = format!(
        "{visible}\nfun entry(): Unit {{ run(listOf(7), listOf(9), true, false); run(listOf(7), listOf(9), false, false); run(listOf(7), listOf(9), true, true); run(listOf(7), listOf(9), false, true) }}"
    );
    let ir =
        crate::native_tests::boxed_enum_tests::lower_to_llvm("named-callable-native.ko", &text);
    let output = crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(
        &ir,
        &[1, 0, 2, 3, 5, 4, 6, 7],
    );
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"left\nright\n");
}

#[test]
fn original_named_callable_argument_without_receipt_is_not_admitted() {
    for text in [
        ORIGINAL.replace("read(ys)", "read(xs)"),
        ORIGINAL.replace("if (early)", "if (flag)"),
    ] {
        let unit = UnitSource::analyze("no-named-callable.ko", &text).unwrap();
        assert!(
            unit.lower_entry(unit.declaration("run", SymbolKind::Function))
                .is_err()
        );
    }
}

#[test]
fn original_named_callable_scalar_argument_lowers_in_both_unit_layouts() {
    let original = ORIGINAL.replace("if (early) return else 0", "if (early) 1 else 0");
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("named-scalar.ko", &original)
        } else {
            UnitSource::analyze("named-scalar.ko", &original)
        }
        .expect("original strict Unit");
        unit.assert_frontend_clean();
        let source_unit = unit.names().names().index().source_units()[0].id();
        let call = unit
            .parsed()
            .ast()
            .expressions()
            .iter()
            .find_map(|(id, node)| {
                (unit.sources().slice(node.span())
                    == Ok("(if (flag) first else second)(if (early) 1 else 0)"))
                .then_some(UnitExpressionId::new(source_unit, id))
            })
            .unwrap();
        let proof = unit.ownership().named_callable_cleanup(call).unwrap();
        assert!(proof.points().3.is_none());
        assert!(proof.arms().iter().all(|arm| arm.actions().1.is_none()));
        let (program, entry) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .expect("ordinary Unit");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let function = program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap();
        assert_eq!(
            function
                .blocks
                .iter()
                .filter(|block| matches!(
                    block.terminator.as_ref().unwrap().kind,
                    TerminatorKind::Return { .. }
                ))
                .count(),
            1
        );
        for n in [0, 1] {
            assert_eq!(
                function
                    .instructions
                    .iter()
                    .filter(|inst| {
                        inst.operation
                            == Operation::Constant(crate::ssa::model::ScalarConstant::Integer(n))
                    })
                    .count(),
                2,
                "both continuations evaluate the actual scalar branches"
            );
        }
        let invokes: Vec<_> = function
            .instructions
            .iter()
            .filter_map(|inst| {
                let Operation::CallableInvoke {
                    callable,
                    arguments,
                } = &inst.operation
                else {
                    return None;
                };
                assert!(matches!(arguments.as_slice(), [EntityId::Loan(_)]));
                Some(*callable)
            })
            .collect();
        assert_eq!(invokes.len(), 2);
        assert_ne!(invokes[0], invokes[1]);
    }
}

#[test]
fn original_named_callable_scalar_argument_native_observes_both_values_and_selected_root() {
    let original = ORIGINAL.replace("if (early) return else 0", "if (early) 1 else 0");
    let visible = original.replace(
        "fun read(xs: List<Int>) {}",
        "fun read(xs: List<Int>, n: Int) { if (xs[0] == 7) { println(\"left\") } else { println(\"right\") }; if (n == 1) { println(\"one\") } else { println(\"zero\") } }",
    ).replace("read(xs) }", "read(xs, n) }").replace("read(ys) }", "read(ys, n) }");
    let text = format!(
        "{visible}\nfun entry(): Unit {{ run(listOf(7), listOf(9), true, true); run(listOf(7), listOf(9), true, false); run(listOf(7), listOf(9), false, true); run(listOf(7), listOf(9), false, false) }}"
    );
    let llvm =
        crate::native_tests::boxed_enum_tests::lower_to_llvm("named-scalar-native.ko", &text);
    let output = crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(
        &llvm,
        &[1, 0, 3, 2, 4, 5, 6, 7],
    );
    crate::native_tests::boxed_enum_tests::assert_success(
        &output,
        b"left\none\nleft\nzero\nright\none\nright\nzero\n",
    );
}
