//! The original immediate conditional application uses concrete arms, not callable erasure.
use super::*;
use crate::ssa::model::TerminatorKind;
use lang_frontend::ownership_checking::UnitLoweringFacts;

const ORIGINAL: &str = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean) { val used = (if (flag) ({ read(xs) }) else ({ read(ys) }))() }";

#[test]
fn original_computed_callee_lowers_two_real_arms_in_both_unit_layouts() {
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("computed.ko", ORIGINAL)
        } else {
            UnitSource::analyze("computed.ko", ORIGINAL)
        }
        .expect("original source through strict Unit");
        unit.assert_frontend_clean();
        let source_id = unit.parsed().source_id();
        let source_unit = unit.names().names().index().source_units()[0].id();
        let call = unit
            .parsed()
            .ast()
            .expressions()
            .iter()
            .find_map(|(id, node)| {
                (unit.sources().slice(node.span())
                    == Ok("(if (flag) ({ read(xs) }) else ({ read(ys) }))()"))
                .then_some(lang_frontend::type_checking::UnitExpressionId::new(
                    source_unit,
                    id,
                ))
            })
            .unwrap();
        assert!(unit.ownership().computed_callee_cleanup(call).is_some());
        let (program, entry) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .expect("verified ordinary Refine for the original call");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let run = module.function(entry).unwrap();
        let splits: Vec<_> = run
            .blocks
            .iter()
            .filter_map(|block| {
                let TerminatorKind::Conditional {
                    when_true,
                    when_false,
                    ..
                } = &block.terminator.as_ref()?.kind
                else {
                    return None;
                };
                Some([when_true, when_false])
            })
            .collect();
        let [arms] = splits.as_slice() else {
            panic!("one original conditional")
        };
        let mut concrete = Vec::new();
        let mut join = None;
        for (index, edge) in arms.iter().enumerate() {
            let branch = run.block(edge.target).unwrap();
            let ops: Vec<_> = branch
                .instructions
                .iter()
                .map(|id| run.instruction(*id).unwrap())
                .collect();
            let form = ops
                .iter()
                .position(|inst| matches!(inst.operation, Operation::ClosureConstruct { .. }))
                .unwrap();
            let Operation::ClosureConstruct {
                closure,
                thunk,
                captures,
            } = &ops[form].operation
            else {
                unreachable!()
            };
            let [ClosureCaptureOperand::Shared(child)] = captures.as_slice() else {
                panic!("one actual shared loan")
            };
            let [EntityId::Value(owner)] = ops[form].results.as_slice() else {
                panic!("formed owner")
            };
            assert!(
                matches!(ops[form+1].operation, Operation::CallableInvoke { callable, .. } if callable == *owner)
            );
            assert!(
                matches!(ops[form+2].operation, Operation::Drop { owner: retired } if retired == *owner)
            );
            assert!(
                ops[form + 3..]
                    .iter()
                    .filter(|inst| matches!(inst.operation, Operation::Drop { .. }))
                    .count()
                    == 2
            );
            let TerminatorKind::Branch(exit) = &branch.terminator.as_ref().unwrap().kind else {
                panic!("Unit join")
            };
            assert!(!exit.arguments.contains(&EntityId::Loan(*child)));
            assert!(!exit.arguments.contains(&EntityId::Value(*owner)));
            assert!(join.is_none_or(|target| target == exit.target));
            join = Some(exit.target);
            let origin = &module.function(*thunk).unwrap().origin;
            let crate::ssa::model::Origin::Source(origin) = origin else {
                panic!("real child thunk")
            };
            assert_eq!(origin.source_id(), source_id);
            assert_eq!(
                unit.sources().slice(*origin),
                Ok(["{ read(xs) }", "{ read(ys) }"][index])
            );
            concrete.push((*closure, *thunk));
        }
        assert_ne!(concrete[0].0, concrete[1].0);
        assert_ne!(concrete[0].1, concrete[1].1);
    }
}

#[test]
fn original_computed_callee_native_selects_the_actual_owned_source() {
    let visible = ORIGINAL.replace(
        "fun read(xs: List<Int>) {}",
        "fun read(xs: List<Int>) { if (xs[0] == 7) { println(\"left\") } else { println(\"right\") } }",
    );
    let text = format!(
        "{visible}\nfun entry(): Unit {{ run(listOf(7), listOf(9), true); run(listOf(7), listOf(9), false) }}"
    );
    let ir =
        crate::native_tests::boxed_enum_tests::lower_to_llvm("computed-callee-native.ko", &text);
    let output =
        crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(&ir, &[1, 0, 3, 2]);
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"left\nright\n");
}

#[test]
fn original_computed_callee_without_distinct_root_receipt_stays_closed() {
    for src in [
        ORIGINAL.replace("read(ys)", "read(xs)"),
        ORIGINAL.replace("if (flag)", "if (true)"),
    ] {
        let unit = UnitSource::analyze("unadmitted-computed.ko", &src).expect("valid source");
        assert!(
            unit.lower_entry(unit.declaration("run", SymbolKind::Function))
                .is_err()
        );
    }
}
