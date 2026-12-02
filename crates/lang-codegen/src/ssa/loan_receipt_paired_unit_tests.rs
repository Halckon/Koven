//! Ordinary paired receiver admission must keep equal local call IDs in different sources separate.
use crate::ssa::loan_region_ssa_tests::*;
use lang_frontend::ownership_checking::{
    CompilationUnitOwnership, UnitDropPoint, UnitDropTarget, UnitReceiverOwnershipTarget,
};
use lang_frontend::type_checking::UnitExpressionId;

#[test]
fn paired_receiver_facts_stay_source_qualified_in_a_multi_source_unit() {
    const BODY: &str = "
class Node { fun touch(): Int = 1 }
fun run(own node: Node): Unit { node.touch(); node.touch() }
fun launch(): Unit { run(Node()) }";
    check_receiver_sequence::<2>(BODY);
}

#[test]
fn three_shared_receiver_calls_keep_three_loans_and_one_terminal_drop() {
    const BODY: &str = "
class Node { fun touch(): Int = 1; fun other(): Int = 2 }
fun run(own node: Node): Unit { node.touch(); node.other(); node.touch() }
fun launch(): Unit { run(Node()) }";
    check_receiver_sequence::<3>(BODY);
}

#[test]
fn grouped_shared_receivers_preserve_the_exact_source_qualified_owner() {
    const BODY: &str = "
class Node { fun touch(): Int = 1; fun other(): Int = 2 }
fun run(own node: Node): Unit { (node).touch(); ((node)).other(); node.touch() }
fun launch(): Unit { run(Node()) }";
    check_receiver_sequence::<3>(BODY);
}

#[test]
fn owned_shared_receiver_sequence_accepts_caller_neutral_value_abi() {
    const BODY: &str = r#"
class Node {
    fun touch(own marker: Int): Int {
        if (marker == 9) { println("nine") } else { println("wrong") }
        return marker
    }
    fun other(): Int { println("last"); return 2 }
}
fun run(own node: Node): Unit { node.touch(9); node.other() }
fun launch(): Unit { run(Node()) }"#;
    check_receiver_sequence_with_value::<2>(BODY, Some((0, 9)), b"nine\nlast\nnine\nlast\n");

    let computed = format!(
        "package p\nfun pick(): Int = 9\n{}",
        BODY.replace("node.touch(9)", "node.touch(pick())")
    );
    let mut sources = SourceMap::new();
    let (source, file) = unit_lower_test_support::parsed(&mut sources, "p/main.ko", &computed);
    let (environment, types) = standard_environments();
    for input in [
        SourceUnitInput::new("root", "p/main.ko", source, &file),
        SourceUnitInput::memory_document(source, &file),
    ] {
        let inputs = [input];
        let (names, typed, owned) =
            unit_lower_test_support::analyze(&sources, &inputs, &environment, &types);
        let entry = unit_lower_test_support::declaration(&names, "p", "launch");
        let (lowered, routes) = crate::ssa::refine::observe_routing(|| {
            crate::ssa::unit_lower::lower_scalar_unit_with_entry(
                &sources, &inputs, &names, &types, &typed, &owned, entry,
            )
        });
        let (program, entry) = lowered.expect("a computed Value operand remains legal");
        assert!(
            !routes.iter().any(|name| name.starts_with("koven.p.run.d")),
            "{routes:?}"
        );
        verify_program(&program).unwrap();
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    }
}

fn check_receiver_sequence<const N: usize>(body: &str) {
    check_receiver_sequence_with_value::<N>(body, None, b"");
}

fn check_receiver_sequence_with_value<const N: usize>(
    body: &str,
    value_call: Option<(usize, i128)>,
    stdout: &[u8],
) {
    let mut sources = SourceMap::new();
    let (left, left_file) =
        unit_lower_test_support::parsed(&mut sources, "p/run.ko", &format!("package p{body}"));
    let (right, right_file) =
        unit_lower_test_support::parsed(&mut sources, "q/run.ko", &format!("package q{body}"));
    let (entry_source, entry_file) = unit_lower_test_support::parsed(
        &mut sources,
        "r/entry.ko",
        "package r\nimport p.launch as first\nimport q.launch as second\nfun entry(): Unit { first(); second() }",
    );
    let inputs = [
        SourceUnitInput::new("root", "p/run.ko", left, &left_file),
        SourceUnitInput::new("root", "q/run.ko", right, &right_file),
        SourceUnitInput::new("root", "r/entry.ko", entry_source, &entry_file),
    ];
    let (environment, types) = standard_environments();
    let mut first_output = None;
    for inputs in [inputs, [inputs[2], inputs[1], inputs[0]]] {
        let (names, typed, owned) =
            unit_lower_test_support::analyze(&sources, &inputs, &environment, &types);
        let entry = unit_lower_test_support::declaration(&names, "r", "entry");
        let facts = owned.ownership();
        let left_calls = receiver_calls::<N>(facts, left);
        let right_calls = receiver_calls::<N>(facts, right);
        for (a, b) in left_calls.into_iter().zip(right_calls) {
            assert_eq!(
                a.expression(),
                b.expression(),
                "fixtures must collide locally"
            );
            assert_ne!(a.source_unit(), b.source_unit());
        }
        let ((lowered, routes), receipts) = crate::ssa::refine::receiver_receipt::observe(|| {
            crate::ssa::refine::observe_routing(|| {
                crate::ssa::unit_lower::lower_scalar_unit_with_entry(
                    &sources, &inputs, &names, &types, &typed, &owned, entry,
                )
            })
        });
        let (program, entry) = lowered.expect("ordinary multi-source Unit lowering");
        let [module] = program.modules.as_slice() else {
            panic!("one Unit module");
        };
        for (source, calls) in [(left, left_calls), (right, right_calls)] {
            let mut callers = module.functions.iter().filter(|f| {
                let span = f.origin.span();
                span.source_id() == source && sources.slice(span).unwrap().starts_with("fun run(")
            });
            let caller = callers.next().expect("original run emitted");
            assert!(callers.next().is_none());
            assert!(routes.contains(&caller.name), "actual route: {routes:?}");
            assert!(receipts.iter().all(|receipt| receipt.caller != caller.id()));
            assert_lifecycle(&sources, facts, calls, caller, module, value_call);
        }
        verify_program(&program).unwrap();
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        let rendered = crate::ssa::render_program(&program);
        if let Some((first_ssa, first_llvm)) = &first_output {
            assert_eq!(
                first_ssa, &rendered,
                "input order must not change the emitted SSA"
            );
            assert_eq!(
                first_llvm, &llvm,
                "input order must not change the emitted LLVM"
            );
        } else {
            first_output = Some((rendered, llvm));
        }
    }
    let (_, llvm) = first_output.unwrap();
    let output =
        crate::native_tests::boxed_enum_tests::run_counted_allocations_in_order(&llvm, &[0, 1]);
    crate::native_tests::boxed_enum_tests::assert_success(&output, stdout);
}

fn receiver_calls<const N: usize>(
    owned: &CompilationUnitOwnership,
    source: SourceId,
) -> [UnitExpressionId; N] {
    let mut facts = owned
        .receiver_facts()
        .iter()
        .filter(|fact| fact.begin_span().source_id() == source)
        .collect::<Vec<_>>();
    facts.sort_by_key(|fact| fact.begin_span().start());
    let facts: [&_; N] = facts
        .try_into()
        .unwrap_or_else(|facts| panic!("expected {N} receiver facts in {source:?}, got {facts:?}"));
    let first = facts[0];
    let UnitReceiverOwnershipTarget::Place(place) = first.target() else {
        panic!("receiver sequence must use a place");
    };
    assert!(place.is_root());
    assert_eq!(place.root().source_unit(), first.call().source_unit());
    for fact in facts {
        assert_eq!(first.target(), fact.target());
        assert_eq!(first.call().source_unit(), fact.call().source_unit());
        assert_eq!(owned.receiver_fact(fact.call()), Some(fact));
        assert_eq!(
            owned
                .receiver_call_return_ends()
                .iter()
                .filter(|end| end.receiver() == fact
                    && end.point() == UnitDropPoint::CallReturn(fact.call()))
                .count(),
            1,
        );
    }
    let drops = owned
        .drops()
        .iter()
        .filter(|drop| drop.target() == UnitDropTarget::Named(place.root()))
        .collect::<Vec<_>>();
    let [drop] = drops.as_slice() else {
        panic!("one original, source-qualified owner drop");
    };
    assert_eq!(drop.point(), UnitDropPoint::CallReturn(facts[N - 1].call()));
    facts.map(|fact| fact.call())
}

fn assert_lifecycle<const N: usize>(
    sources: &SourceMap,
    owned: &CompilationUnitOwnership,
    calls: [UnitExpressionId; N],
    caller: &Function,
    module: &Module,
    value_call: Option<(usize, i128)>,
) {
    use crate::ssa::model::ScalarConstant;
    let [block] = caller.blocks.as_slice() else {
        panic!("one ordinary caller block");
    };
    let [EntityId::Value(owner)] = block.parameters.as_slice() else {
        panic!("one original owner");
    };
    let operations = block
        .instructions
        .iter()
        .map(|id| caller.instruction(*id).unwrap());
    let mut loans = Vec::new();
    let mut root = None;
    let mut next = 0;
    let mut closed = 0;
    let mut drops = 0;
    for instruction in operations {
        match instruction.operation {
            Operation::RootPlace { owner: actual } => {
                assert_eq!(actual, *owner);
                let [EntityId::Place(place)] = instruction.results.as_slice() else {
                    panic!("one owner place");
                };
                root = Some(*place);
            }
            Operation::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            } => {
                assert_eq!(root, Some(place));
                assert_eq!(next, closed);
                assert_eq!(loans.len(), next);
                assert_eq!(
                    instruction.origin.span(),
                    owned.receiver_fact(calls[next]).unwrap().begin_span(),
                    "the loan begins at the actual receiver occurrence, including any groups"
                );
                let [EntityId::Loan(loan)] = instruction.results.as_slice() else {
                    panic!("one receiver loan");
                };
                assert!(!loans.contains(loan));
                loans.push(*loan);
            }
            Operation::DirectCall {
                callee,
                receiver: Some(EntityId::Loan(loan)),
                ref arguments,
            } => {
                assert_eq!(loans.get(next), Some(&loan));
                if let Some((_, expected)) = value_call.filter(|(ordinal, _)| *ordinal == next) {
                    let [argument @ EntityId::Value(_)] = arguments.as_slice() else {
                        panic!("one actual Value operand independent from the receiver loan");
                    };
                    let [delivery] = block
                        .instructions
                        .iter()
                        .take_while(|&&id| id != instruction.id)
                        .filter_map(|&id| caller.instruction(id))
                        .filter(|row| row.results.as_slice() == [*argument])
                        .collect::<Vec<_>>()[..]
                    else {
                        panic!("one Value producer before actual method dispatch");
                    };
                    assert_eq!(
                        delivery.operation,
                        Operation::Constant(ScalarConstant::Integer(expected))
                    );
                    assert_eq!(
                        sources.slice(delivery.origin.span()).unwrap(),
                        expected.to_string()
                    );
                } else {
                    assert!(arguments.is_empty());
                }
                let fact = owned
                    .receiver_fact(calls[next])
                    .expect("this caller's real fact");
                assert_eq!(instruction.origin.span(), fact.end_span());
                let dispatched = module.function(callee).unwrap().origin.span();
                assert_eq!(dispatched.source_id(), fact.end_span().source_id());
                let member = sources
                    .slice(fact.end_span())
                    .unwrap()
                    .rsplit_once('.')
                    .unwrap()
                    .1
                    .split_once('(')
                    .unwrap()
                    .0;
                assert!(
                    sources
                        .slice(dispatched)
                        .unwrap()
                        .starts_with(&format!("fun {member}("))
                );
                next += 1;
            }
            Operation::BorrowEnd { loan } => {
                assert_eq!(next, closed + 1);
                assert_eq!(loans.get(closed), Some(&loan));
                closed += 1;
            }
            Operation::Drop { owner: actual } => {
                assert_eq!(actual, *owner);
                assert_eq!(closed, calls.len());
                drops += 1;
            }
            _ => {}
        }
    }
    assert_eq!((loans.len(), next, closed, drops), (N, N, N, 1));
}
