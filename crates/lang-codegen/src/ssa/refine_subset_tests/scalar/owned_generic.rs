use super::lower_project;

#[test]
fn concrete_owned_generic_identity_refines_without_nullable_anchor() {
    use crate::ssa::model::{EntityId, Operation, TerminatorKind};

    let body = "class Node {}
fun <T> pass(own value: T): T = value";
    let anchored = "class Node {}
fun <T> pass(own value: T): T { val anchor: Int? = null; return value }";
    let caller = "fun main(): Unit { val result = pass<Node>(Node()); println(\"done\") }";
    for (source, reverse) in [(anchored, false), (body, false), (body, true)] {
        let (program, entry, routes) = lower_project(source, caller, reverse);
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        let pass = program.modules[0]
            .functions
            .iter()
            .find(|function| function.name.contains(".pass."))
            .expect("reachable concrete instance");
        assert!(routes.contains(&pass.name), "{source}: {routes:?}");
        let block = pass.block(pass.entry_block().unwrap()).unwrap();
        let [EntityId::Value(param)] = block.parameters.as_slice() else {
            panic!("one actual owned input");
        };
        assert!(pass.blocks.iter().any(|block| matches!(
            block.terminator.as_ref().map(|term| &term.kind),
            Some(TerminatorKind::Return { values }) if values.as_slice() == [*param]
        )));
        assert!(
            !pass
                .instructions
                .iter()
                .any(|instruction| matches!(instruction.operation, Operation::Drop { .. }))
        );
    }
    let source = format!("{body}\n{caller}");
    let output = crate::native_tests::emit_link_and_run("owned-generic-direct.ko", &source, "main");
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"done\n");
}

#[test]
fn ordinary_concrete_owner_return_preserves_actual_input_after_an_independent_entry_drop() {
    use crate::{
        native_tests::boxed_enum_tests::{assert_success, run_counted_allocations_in_order},
        ssa::{
            model::{EntityId, Operation, TerminatorKind},
            refine_subset_tests::{route, routing::from_same_producer},
        },
    };

    for (class, formals, setup, call, returned_index, retired_index, native_order) in [
        (
            "class Node(val n: Int)",
            "own value: Node",
            "val value = Node(7)",
            "keep(value)",
            0,
            None,
            &[0][..],
        ),
        (
            "class Node(val n: Int)",
            "own spare: Node, own value: Node",
            "val spare = Node(9); val value = Node(7)",
            "keep(spare, value)",
            1,
            Some(0),
            &[0, 1][..],
        ),
        (
            "class Node(val n: Int)",
            "own value: Node, own spare: Node",
            "val spare = Node(9); val value = Node(7)",
            "keep(value, spare)",
            0,
            Some(1),
            &[0, 1][..],
        ),
    ] {
        let callee = format!("{class}\nfun keep({formals}): Node = value");
        let caller = format!(
            r#"fun main(): Unit {{ {setup}; val result = {call}; if (result.n == 7) {{ println("kept") }} }}"#
        );
        for reverse in [false, true] {
            let (program, entry, routes) = lower_project(&callee, &caller, reverse);
            let module = program.module(entry.module()).unwrap();
            let keep = module
                .functions
                .iter()
                .find(|f| f.name.contains(".keep.d"))
                .unwrap();
            assert!(routes.contains(&keep.name), "{routes:?}");
            let [block] = keep.blocks.as_slice() else {
                panic!("straight-line owner transfer");
            };
            let EntityId::Value(returned) = block.parameters[returned_index] else {
                panic!("the real returned ABI parameter is owning");
            };
            assert!(matches!(&block.terminator.as_ref().unwrap().kind,
                TerminatorKind::Return { values } if values.as_slice() == [returned]));
            let retire = block
                .instructions
                .iter()
                .map(|id| &keep.instruction(*id).unwrap().operation)
                .collect::<Vec<_>>();
            if let Some(index) = retired_index {
                let EntityId::Value(retired) = block.parameters[index] else {
                    panic!("the real independent ABI parameter is owning");
                };
                assert_eq!(retire, [&Operation::Drop { owner: retired }]);
                assert_ne!(returned, retired);
            } else {
                assert!(retire.is_empty());
            }

            let main = module.function(entry).unwrap();
            let owners = main
                .instructions
                .iter()
                .filter(|row| matches!(row.operation, Operation::HeapAllocate { .. }))
                .map(|row| row.results[0])
                .collect::<Vec<_>>();
            assert_eq!(owners.len(), block.parameters.len());
            let calls = main
                .instructions
                .iter()
                .filter(|row| {
                    matches!(
                        row.operation, Operation::DirectCall { callee, .. } if callee == keep.id
                    )
                })
                .collect::<Vec<_>>();
            let [call] = calls.as_slice() else {
                panic!("one actual invocation of the owning ABI");
            };
            let Operation::DirectCall {
                receiver: None,
                arguments,
                ..
            } = &call.operation
            else {
                panic!("direct non-member owning invocation");
            };
            assert_eq!(arguments.len(), owners.len());
            assert!(from_same_producer(
                main,
                arguments[returned_index],
                *owners.last().unwrap()
            ));
            if let Some(index) = retired_index {
                assert!(from_same_producer(main, arguments[index], owners[0]));
            }
            crate::ssa::verify::verify_program(&program).unwrap();
            let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
            if !reverse {
                assert_success(
                    &run_counted_allocations_in_order(&llvm, native_order),
                    b"kept\n",
                );
            }
        }
    }

    let (result, routed) =
        route("class Node {}\nfun f(own a: Node, own b: Node, own value: Node): Node = value");
    assert!(
        routed,
        "two exact independent entry facts retain the original returned owning formal"
    );
    crate::ssa::verify::verify_program(
        &result.expect("ordinary Refine retains the two-entry case"),
    )
    .unwrap();
}

#[test]
fn ordinary_owned_class_entry_drop_precedes_checked_scalar_body_without_abort_cleanup() {
    use crate::{
        native_tests::boxed_enum_tests::{assert_success, run_counted_allocations_in_order},
        ssa::{
            model::{CheckedArithmeticOperator, EntityId, Operation, TerminatorKind},
            refine_subset_tests::{route, routing::from_same_producer},
        },
    };

    let helper = "class Node(val n: Int)\nfun f(own unused: Node, own x: Int): Int = x + 1";
    let consumer = r#"fun main(): Unit { val n = Node(7); if (f(n, 4) == 5) { println("ok") } }"#;
    for reverse in [false, true] {
        let (program, entry, routes) = lower_project(helper, consumer, reverse);
        let module = program.module(entry.module()).unwrap();
        let f = module
            .functions
            .iter()
            .find(|f| f.name.contains(".f.d"))
            .unwrap();
        assert!(routes.contains(&f.name), "{routes:?}");
        let block = f.block(f.entry_block().unwrap()).unwrap();
        let [EntityId::Value(owner), EntityId::Value(operand)] = block.parameters.as_slice() else {
            panic!("actual owning class and by-value scalar ABI");
        };
        let rows = block
            .instructions
            .iter()
            .map(|id| f.instruction(*id).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(rows[0].operation, Operation::Drop { owner: *owner });
        let arithmetic = rows
            .iter()
            .copied()
            .filter(|row| {
                matches!(row.operation,
            Operation::CheckedArithmetic { operator: CheckedArithmeticOperator::Add, left, .. }
                if left == *operand)
            })
            .collect::<Vec<_>>();
        let [add] = arithmetic.as_slice() else {
            panic!("one actual checked Add of the ABI scalar");
        };
        let [_, EntityId::Value(failure)] = add.results.as_slice() else {
            panic!("actual checked Add failure value");
        };
        let TerminatorKind::Conditional {
            condition,
            when_true,
            ..
        } = &block.terminator.as_ref().unwrap().kind
        else {
            panic!("overflow must split from the normal entry");
        };
        assert_eq!(condition, failure);
        let abort = f.block(when_true.target).unwrap();
        assert!(abort.instructions.is_empty());
        assert!(matches!(
            &abort.terminator.as_ref().unwrap().kind,
            TerminatorKind::Abort
        ));
        assert_eq!(
            f.instructions
                .iter()
                .filter(|row| matches!(row.operation, Operation::Drop { .. }))
                .count(),
            1
        );
        let main = module.function(entry).unwrap();
        let allocations = main
            .instructions
            .iter()
            .filter_map(|row| match (&row.operation, row.results.as_slice()) {
                (Operation::HeapAllocate { .. }, [allocated @ EntityId::Value(_)]) => {
                    Some(*allocated)
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        let [actual] = allocations.as_slice() else {
            panic!("exactly one caller class allocation");
        };
        assert!(main.instructions.iter().any(|row| matches!(&row.operation,
            Operation::DirectCall { callee, receiver: None, arguments }
                if *callee == f.id && matches!(arguments.as_slice(), [value, EntityId::Value(_)]
                    if from_same_producer(main, *value, *actual)))));
        crate::ssa::verify::verify_program(&program).unwrap();
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        if !reverse {
            assert_success(&run_counted_allocations_in_order(&llvm, &[0]), b"ok\n");
        }
    }

    for source in [
        "class Node(val n: Int)\nfun f(unused: Node, own x: Int): Int = x + 1",
        r#"class Leaf { deinit() { println("observable") } }
class Node(val leaf: Leaf)
fun f(own unused: Node, own x: Int): Int = x + 1"#,
    ] {
        let (result, routed) = route(source);
        // The concrete unused Borrow class now has its own nonretiring
        // scalar proof; the transitive observable owned class remains outside it.
        assert_eq!(routed, source.starts_with("class Node("));
        crate::ssa::verify::verify_program(&result.expect("legal ordinary control")).unwrap();
    }
}

#[test]
fn conformance_generic_owned_string_identity_uses_the_existing_scalar_abi() {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource,
        ssa::{
            model::{EntityId, EntityType, Operation, SsaTypeKind, TerminatorKind},
            refine::observe_routing,
        },
    };
    use lang_frontend::name_resolution::SymbolKind;

    const SOURCE: &str = include_str!("../../../../../../conformance/probes/p10_generic_fn.ko");
    let dynamic = SOURCE.replace(r#"identity("generic")"#, r#"identity("generic".clone())"#);
    assert_ne!(SOURCE, dynamic);
    let block = SOURCE.replace(": T = v", r#": T { println("entry"); return v }"#);
    assert_ne!(SOURCE, block);
    for (source, expected_route, dynamic) in [
        (SOURCE, true, false),
        (dynamic.as_str(), true, true),
        (block.as_str(), false, false),
    ] {
        let unit = UnitSource::analyze_rooted("p10_generic_fn.ko", source).unwrap();
        let identity = unit.declaration("identity", SymbolKind::Function);
        let main = unit.declaration("main", SymbolKind::Function);
        let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
        let (program, entry) = lowered.unwrap();
        let module = program.module(entry.module()).unwrap();
        let worker = module
            .functions
            .iter()
            .find(|f| {
                f.origin.span() == unit.declaration_span(identity)
                    && matches!(f.return_types.as_slice(), [ty]
                    if module.types.get(ty.index()) == Some(&SsaTypeKind::StringOwner))
            })
            .expect("actual String specialization, not the independently refined Int");
        assert_eq!(routes.contains(&worker.name), expected_route, "{routes:?}");
        crate::ssa::verify::verify_program(&program).unwrap();
        if !expected_route {
            continue;
        }
        let [entry_block] = worker.blocks.as_slice() else {
            panic!("transparent identity uses straight-line return");
        };
        let [owner @ EntityId::Value(value)] = entry_block.parameters.as_slice() else {
            panic!("real Value ABI parameter");
        };
        assert_eq!(
            worker.entity(*owner).unwrap().ty,
            EntityType::Value(worker.return_types[0])
        );
        assert!(matches!(&entry_block.terminator.as_ref().unwrap().kind,
            TerminatorKind::Return { values } if values.as_slice() == [*value]));
        assert!(worker.instructions.iter().all(|i| {
            !matches!(
                i.operation,
                Operation::Drop { .. } | Operation::StringClone { .. }
            )
        }));
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        #[cfg(target_os = "macos")]
        {
            use crate::native_tests::boxed_enum_tests::{
                assert_success, run_counted_allocations_in_order,
            };
            if dynamic {
                assert_success(
                    &run_counted_allocations_in_order(&llvm, &[0]),
                    b"generic\nint\n",
                );
            } else {
                use std::process::Command;
                let directory = crate::native_tests::TestDirectory::create();
                let ir = directory.join("identity.ll");
                let exe = directory.join("identity");
                std::fs::write(&ir, llvm).unwrap();
                let linked = Command::new(crate::test_support::ir_clang())
                    .arg(&ir)
                    .arg("-o")
                    .arg(&exe)
                    .output()
                    .unwrap();
                assert!(linked.status.success(), "{linked:?}");
                let run = Command::new(exe).output().unwrap();
                assert_success(&run, b"generic\nint\n");
            }
        }
        #[cfg(not(target_os = "macos"))]
        assert!(!llvm.is_empty(), "dynamic={dynamic}");
    }
}
