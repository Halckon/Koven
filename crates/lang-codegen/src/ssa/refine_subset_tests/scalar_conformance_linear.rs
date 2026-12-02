//! Conformance linear coverage, using the parent module fixtures.
use super::*;

#[test]
fn conformance_x03_caller_ends_only_taken_borrow_and_retires_one_owner_on_each_arm() {
    use crate::{
        llvm::entry::NativeEntryPlan,
        native_tests::{TestDirectory, boxed_enum_tests::unit_source::UnitSource},
        ssa::{
            model::{EntityId, LoanKind, Operation, TerminatorKind},
            refine::observe_routing,
        },
    };
    use lang_frontend::{
        name_resolution::SymbolKind,
        ownership_checking::{UnitDropPoint, UnitDropTarget, UnitLoanTarget},
    };
    use std::{collections::BTreeSet, process::Command};
    const SOURCE: &str =
        include_str!("../../../../../conformance/probes/x03_if_call_borrow_arg.ko");
    let skip = SOURCE.replace("val flag = true", "val flag = false");
    assert_ne!(SOURCE, skip);
    for (text, expected) in [
        (SOURCE, b"obs\ndone\n".as_slice()),
        (skip.as_str(), b"done\n"),
    ] {
        let unit = UnitSource::analyze_rooted("x03_if_call_borrow_arg.ko", text).unwrap();
        let main = unit.declaration("main", SymbolKind::Function);
        let observer = unit.declaration("observe", SymbolKind::Function);
        let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
        let (program, entry) = lowered.unwrap();
        let module = program.module(entry.module()).unwrap();
        let f = module.function(entry).unwrap();
        let observer = module
            .functions
            .iter()
            .find(|g| g.origin.span() == unit.declaration_span(observer))
            .unwrap();
        assert!(routes.contains(&f.name), "{routes:?}");
        let owned = unit.ownership();
        let [end] = owned.direct_call_loan_ends() else {
            panic!("one actual local Borrow End");
        };
        let UnitLoanTarget::Place(root) = end.loan().target() else {
            panic!("original local owner");
        };
        let drops = owned
            .drops()
            .iter()
            .filter(|row| row.target() == UnitDropTarget::Named(root.root()))
            .collect::<Vec<_>>();
        assert_eq!(drops.len(), 2);
        assert!(drops.iter().any(|row| row.point() == end.point()));
        assert!(
            drops
                .iter()
                .any(|row| matches!(row.point(), UnitDropPoint::BranchExit { branch: 1, .. }))
        );

        let source = f
            .instructions
            .iter()
            .find(|row| {
                matches!(&row.operation,
            Operation::StringLiteral { bytes, .. } if bytes.as_slice() == b"obs")
            })
            .unwrap();
        let [actual_owner @ EntityId::Value(_)] = source.results.as_slice() else {
            panic!("one actual established owner");
        };
        let same =
            |candidate| super::super::routing::from_same_producer(f, candidate, *actual_owner);
        let split = f
            .blocks
            .iter()
            .find_map(|block| match &block.terminator.as_ref()?.kind {
                TerminatorKind::Conditional {
                    when_true,
                    when_false,
                    ..
                } => Some((when_true.target, when_false.target)),
                _ => None,
            })
            .unwrap();
        let follow = |start| {
            let mut pending = BTreeSet::new();
            let mut current = start;
            while pending.insert(current) {
                match &f.block(current).unwrap().terminator.as_ref().unwrap().kind {
                    TerminatorKind::Branch(edge) => current = edge.target,
                    TerminatorKind::Return { .. } => return pending,
                    other => panic!("unexpected path: {other:?}"),
                }
            }
            panic!("plain conditional must not cycle");
        };
        let (taken, skipped) = (follow(split.0), follow(split.1));
        let calls = f
            .instructions
            .iter()
            .filter(|row| {
                matches!(row.operation,
            Operation::DirectCall { callee, .. } if callee == observer.id)
            })
            .collect::<Vec<_>>();
        let [call] = calls.as_slice() else {
            panic!("one actual conditional use");
        };
        assert!(taken.contains(&call.block) && !skipped.contains(&call.block));
        let Operation::DirectCall {
            arguments,
            receiver: None,
            ..
        } = &call.operation
        else {
            unreachable!()
        };
        let [EntityId::Loan(loan)] = arguments.as_slice() else {
            panic!("existing Borrow ABI");
        };
        let borrow = f
            .instructions
            .iter()
            .find(|row| row.results.as_slice() == [EntityId::Loan(*loan)])
            .unwrap();
        let Operation::BorrowBegin {
            place,
            kind: LoanKind::Shared,
        } = borrow.operation
        else {
            panic!("actual local loan");
        };
        let backing = f
            .instructions
            .iter()
            .find(|row| row.results.as_slice() == [EntityId::Place(place)])
            .unwrap();
        assert!(
            matches!(backing.operation, Operation::RootPlace { owner } if same(EntityId::Value(owner)))
        );
        let released = f
            .instructions
            .iter()
            .filter(|row| {
                matches!(row.operation,
            Operation::Drop { owner } if same(EntityId::Value(owner)))
            })
            .collect::<Vec<_>>();
        assert_eq!(released.len(), 2);
        assert_eq!(
            released
                .iter()
                .filter(|row| skipped.contains(&row.block))
                .count(),
            1
        );
        assert_eq!(
            released
                .iter()
                .filter(|row| taken.contains(&row.block))
                .count(),
            1
        );
        let closed = f
            .instructions
            .iter()
            .filter(|row| row.operation == Operation::BorrowEnd { loan: *loan })
            .collect::<Vec<_>>();
        let [close] = closed.as_slice() else {
            panic!("exact once after real call");
        };
        let used = f.block(call.block).unwrap();
        let order = [
            &borrow.id,
            &call.id,
            &close.id,
            &released
                .iter()
                .find(|i| taken.contains(&i.block))
                .unwrap()
                .id,
        ]
        .map(|id| {
            used.instructions
                .iter()
                .position(|other| id == other)
                .unwrap()
        });
        assert!(order.windows(2).all(|p| p[0] < p[1]), "{order:?}");
        assert!(!skipped.contains(&close.block));
        crate::ssa::verify::verify_program(&program).unwrap();
        let dir = TestDirectory::create();
        let object = dir.join("branch.o");
        let exe = dir.join("branch");
        crate::llvm::emit_verified_object(
            &program,
            unit.sources(),
            NativeEntryPlan::NoArguments { function: entry },
            &object,
        )
        .unwrap();
        let linked = Command::new(crate::test_support::clang())
            .arg(&object)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(linked.status.success(), "{linked:?}");
        let run = Command::new(exe).output().unwrap();
        crate::native_tests::boxed_enum_tests::assert_success(&run, expected);
    }

    let live = SOURCE.replace(r#"println("done")"#, r#"observe(s); println("done")"#);
    assert_ne!(SOURCE, live);
    let unit = UnitSource::analyze_rooted("x03_if_call_borrow_arg.ko", &live).unwrap();
    assert!(
        unit.ownership()
            .drops()
            .iter()
            .all(|row| !matches!(row.point(), UnitDropPoint::BranchExit { .. }))
    );
    let main = unit.declaration("main", SymbolKind::Function);
    let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
    assert!(
        !routes.iter().any(|name| name.contains(".main.d")),
        "{routes:?}"
    );
    crate::ssa::verify::verify_program(&lowered.expect("legal owner still used in continuation").0)
        .unwrap();
}

#[test]
fn linear_scalar_functions_refine_without_another_family_trigger() {
    let mut sources = vec![
        "fun f(): Int = 1".to_owned(),
        "fun f(own x: Int): Int = x + 1".to_owned(),
        "fun f(x: Long): Long = -x".to_owned(),
        "fun f(b: Boolean): Boolean = !b".to_owned(),
        "fun f(x: Int): Boolean = x >= 1".to_owned(),
        "fun f(): Unit {}".to_owned(),
        "fun f(): Unit { return }".to_owned(),
        "fun f(x: Int): Int { var total = x; val next = total + 1; total = next; return total }"
            .to_owned(),
    ];
    for ty in [
        "Byte", "Short", "Int", "Long", "UByte", "UShort", "UInt", "ULong",
    ] {
        let suffix = if ty.starts_with('U') { "u" } else { "" };
        sources.push(format!(
            "fun f(x: {ty}): {ty} {{ val one: {ty} = 1{suffix}; return (x + one) }}"
        ));
    }
    for source in sources {
        let (result, routed) = route(&source);
        let program = result.unwrap_or_else(|error| panic!("{source}: {error:?}"));
        assert!(
            routed,
            "a supported linear scalar body must refine: {source}"
        );
        crate::ssa::verify::verify_program(&program).expect("complete SSA/ownership verifier");
        crate::llvm::render_verified_program(&program).expect("scalar LLVM verifies");
    }
}

#[test]
fn scalar_calls_and_control_flow_refine_without_another_trigger() {
    for source in [
        "fun g(): Int = 1\nfun f(): Int = g()",
        "fun f(c: Boolean): Int = if (c) 1 else 0",
        "fun f(a: Boolean, b: Boolean): Boolean = a && b",
        "fun f(): Int { var i = 0; while (i < 2) { i = i + 1 }; return i }",
    ] {
        let (result, routed) = route(source);
        let program =
            result.unwrap_or_else(|error| panic!("scalar source failed: {source}: {error:?}"));
        assert!(routed, "scalar call/control must refine: {source}");
        crate::ssa::verify::verify_program(&program).expect("complete SSA/ownership verifier");
        crate::llvm::render_verified_program(&program).expect("scalar LLVM verifies");
    }
}

#[test]
fn conformance_checked_overflow_refines_with_certified_static_output() {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource,
        ssa::{
            model::{AbortReason, CheckedArithmeticOperator, EntityId, Operation, TerminatorKind},
            refine::observe_routing,
        },
    };
    use lang_frontend::name_resolution::SymbolKind;
    const SOURCE: &str = include_str!("../../../../../conformance/probes/p04_overflow.ko");
    let normal = SOURCE
        .replace("2147483647", "2147483646")
        .replace("no abort", "normal");
    assert_ne!(SOURCE, normal);
    for (text, overflow) in [(SOURCE, true), (normal.as_str(), false)] {
        let unit = UnitSource::analyze_rooted("p04_overflow.ko", text).unwrap();
        let main = unit.declaration("main", SymbolKind::Function);
        let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
        let (program, entry) = lowered.unwrap();
        let module = program.module(entry.module()).unwrap();
        let function = module
            .functions
            .iter()
            .find(|f| f.origin.span() == unit.declaration_span(main))
            .unwrap();
        assert!(routes.contains(&function.name), "{routes:?}");
        let adds = function
            .instructions
            .iter()
            .filter(|inst| {
                matches!(
                    inst.operation,
                    Operation::CheckedArithmetic {
                        operator: CheckedArithmeticOperator::Add,
                        ..
                    }
                )
            })
            .collect::<Vec<_>>();
        let [add] = adds.as_slice() else {
            panic!("one real checked addition: {adds:?}");
        };
        let [_, EntityId::Value(failure)] = add.results.as_slice() else {
            panic!("real checked-add failure result");
        };
        let split = function
            .block(add.block)
            .unwrap()
            .terminator
            .as_ref()
            .unwrap();
        let TerminatorKind::Conditional {
            condition,
            when_true,
            when_false,
        } = &split.kind
        else {
            panic!("overflow must split from ordinary continuation");
        };
        assert_eq!(condition, failure);
        assert_ne!(when_true.target, when_false.target);
        let trap = function.block(when_true.target).unwrap();
        assert!(trap.instructions.is_empty());
        let abort = trap.terminator.as_ref().unwrap();
        assert!(matches!(abort.kind, TerminatorKind::Abort));
        assert!(matches!(
            abort.abort,
            Some(AbortReason::CheckedArithmetic {
                operator: CheckedArithmeticOperator::Add,
                ..
            })
        ));
        let prints = function
            .instructions
            .iter()
            .filter(|inst| {
                matches!(
                    inst.operation,
                    Operation::PrintString { .. } | Operation::PrintLiteral { .. }
                )
            })
            .collect::<Vec<_>>();
        let [print] = prints.as_slice() else {
            panic!("one real static output: {prints:?}");
        };
        assert_eq!(print.block, when_false.target);
        crate::ssa::verify::verify_program(&program).unwrap();
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        #[cfg(target_os = "macos")]
        {
            use std::{os::unix::process::ExitStatusExt, process::Command};
            let directory = crate::native_tests::TestDirectory::create();
            let ir = directory.join("overflow.ll");
            let exe = directory.join("overflow");
            std::fs::write(&ir, llvm).unwrap();
            let linked = Command::new(crate::test_support::ir_clang())
                .arg(&ir)
                .arg("-o")
                .arg(&exe)
                .output()
                .unwrap();
            assert!(linked.status.success(), "{linked:?}");
            let run = Command::new(exe)
                .current_dir(directory.join("."))
                .output()
                .unwrap();
            if overflow {
                assert_eq!(run.status.signal(), Some(6), "{run:?}");
                assert!(run.stdout.is_empty(), "{run:?}");
                assert_eq!(run.stderr, b"abort: integer overflow in +\n");
            } else {
                crate::native_tests::boxed_enum_tests::assert_success(&run, b"normal\n");
            }
        }
        #[cfg(not(target_os = "macos"))]
        assert!(!llvm.is_empty(), "overflow={overflow}");
    }
}

#[test]
fn conformance_float_and_char_locals_use_verified_scalar_ops_without_abi_widening() {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource,
        ssa::{
            model::{
                ComparisonOperator, EntityId, EntityType, FloatOperator, Operation, SsaTypeKind,
            },
            refine::observe_routing,
        },
    };
    use lang_frontend::name_resolution::SymbolKind;

    for (file, source, expected, stdout) in [
        (
            "p05_double.ko",
            include_str!("../../../../../conformance/probes/p05_double.ko"),
            SsaTypeKind::Float64,
            "double\n",
        ),
        (
            "p06_char.ko",
            include_str!("../../../../../conformance/probes/p06_char.ko"),
            SsaTypeKind::Char,
            "char\n",
        ),
    ] {
        let unit = UnitSource::analyze_rooted(file, source).unwrap();
        let main = unit.declaration("main", SymbolKind::Function);
        let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
        let (program, entry) = lowered.unwrap();
        let module = program.module(entry.module()).unwrap();
        let span = unit.declaration_span(main);
        let main = module
            .functions
            .iter()
            .find(|f| f.origin.span() == span)
            .unwrap();
        assert!(routes.contains(&main.name), "{file}: {routes:?}");
        let expected_comparison = if expected == SsaTypeKind::Float64 {
            ComparisonOperator::Equal
        } else {
            ComparisonOperator::LessThan
        };
        let comparisons = main
            .instructions
            .iter()
            .filter_map(|row| match row.operation {
                Operation::Compare {
                    operator,
                    left,
                    right,
                } if operator == expected_comparison => Some((left, right)),
                _ => None,
            })
            .collect::<Vec<_>>();
        let [(left, right)] = comparisons.as_slice() else {
            panic!("{file}: exactly one typed comparison");
        };
        for operand in [*left, *right] {
            let EntityType::Value(ty) = main.entity(EntityId::Value(operand)).unwrap().ty else {
                panic!("{file}: primitive operand is an SSA Value");
            };
            assert_eq!(module.types.get(ty.index()), Some(&expected));
        }
        if expected == SsaTypeKind::Float64 {
            assert!(main.instructions.iter().any(|row| {
                matches!(
                    row.operation,
                    Operation::FloatArithmetic {
                        operator: FloatOperator::Multiply,
                        ..
                    }
                ) && row.results.as_slice() == [EntityId::Value(*left)]
            }));
        }
        crate::ssa::verify::verify_program(&program).unwrap();
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        #[cfg(target_os = "macos")]
        {
            use std::process::Command;
            let directory = crate::native_tests::TestDirectory::create();
            let ir = directory.join("scalar.ll");
            let exe = directory.join("scalar");
            std::fs::write(&ir, llvm).unwrap();
            let linked = Command::new(crate::test_support::ir_clang())
                .arg(&ir)
                .arg("-o")
                .arg(&exe)
                .output()
                .unwrap();
            assert!(linked.status.success(), "{linked:?}");
            let run = Command::new(exe)
                .current_dir(directory.join("."))
                .output()
                .unwrap();
            crate::native_tests::boxed_enum_tests::assert_success(&run, stdout.as_bytes());
        }
        #[cfg(not(target_os = "macos"))]
        assert!(!llvm.is_empty(), "{stdout}");
    }
    // This trigger only extends primitive local value islands. Do not silently
    // admit the matching callable parameter or return representation here.
    let (lowered, refined) = route("fun f(x: Double): Double = x");
    assert!(!refined, "the Double signature is outside this local route");
    crate::ssa::verify::verify_program(&lowered.expect("legal existing Double ABI")).unwrap();
}

#[test]
fn conformance_shared_class_receiver_arithmetic_uses_the_real_imported_loan() {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource,
        ssa::{
            model::{
                AbortReason, CheckedArithmeticOperator, EntityId, EntityType, LoanKind, Operation,
                SsaTypeKind, TerminatorKind,
            },
            refine::observe_routing,
        },
    };
    use lang_frontend::name_resolution::SymbolKind;

    const SOURCE: &str = include_str!("../../../../../conformance/probes/p44b_method_on_class.ko");
    let overflow = SOURCE.replace("Meter(2)", "Meter(2147483647)");
    assert_ne!(SOURCE, overflow);
    let effectful = SOURCE.replace(
        "= this.v * 100",
        r#"{ println("entered"); return this.v * 100 }"#,
    );
    assert_ne!(SOURCE, effectful);
    for (source, overflows, refined) in [
        (SOURCE, false, true),
        (overflow.as_str(), true, true),
        (effectful.as_str(), false, false),
    ] {
        let unit = UnitSource::analyze_rooted("p44b_method_on_class.ko", source).unwrap();
        let cm = unit.declaration("Meter", SymbolKind::Classifier);
        let main = unit.declaration("main", SymbolKind::Function);
        let class_span = unit.declaration_span(cm);
        let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
        let (program, entry) = lowered.unwrap();
        let module = program.module(entry.module()).unwrap();
        let worker = module
            .functions
            .iter()
            .find(|f| {
                let span = f.origin.span();
                f.name.contains(".Meter.cm.")
                    && span.source_id() == class_span.source_id()
                    && class_span.start() <= span.start()
                    && span.end() <= class_span.end()
            })
            .expect("real Meter.cm specialization");
        assert_eq!(routes.contains(&worker.name), refined, "{routes:?}");
        let outer = module.function(entry).unwrap();
        assert!(
            outer
                .instructions
                .iter()
                .any(|inst| matches!(inst.operation,
            Operation::DirectCall { callee, receiver: Some(EntityId::Loan(_)), .. }
                if callee == worker.id))
        );
        crate::ssa::verify::verify_program(&program).unwrap();
        if !refined {
            continue;
        }
        assert!(matches!(
            worker.receiver,
            Some(EntityType::Loan {
                kind: LoanKind::Shared,
                ..
            })
        ));
        let start = worker.block(worker.entry_block().unwrap()).unwrap();
        let [EntityId::Loan(imported)] = start.parameters.as_slice() else {
            panic!("actual receiver loan");
        };
        let reads = worker.instructions.iter().filter(|row| {
            matches!(row.operation, Operation::HeapFieldRead { receiver, field: 0 } if receiver == *imported)
        }).collect::<Vec<_>>();
        let [read] = reads.as_slice() else {
            panic!("one field read through the actual receiver");
        };
        let [EntityId::Value(field)] = read.results.as_slice() else {
            panic!("actual field");
        };
        let EntityType::Value(ty) = worker.entity(EntityId::Value(*field)).unwrap().ty else {
            unreachable!()
        };
        assert_eq!(
            module.types.get(ty.index()),
            Some(&SsaTypeKind::Integer {
                bits: 32,
                signed: true
            })
        );
        let multiplies = worker
            .instructions
            .iter()
            .filter(|row| {
                matches!(row.operation,
            Operation::CheckedArithmetic { operator: CheckedArithmeticOperator::Multiply, left, .. }
                if left == *field)
            })
            .collect::<Vec<_>>();
        let [multiply] = multiplies.as_slice() else {
            panic!("one checked multiply of that field");
        };
        let [EntityId::Value(product), EntityId::Value(failed)] = multiply.results.as_slice()
        else {
            panic!("checked result and actual overflow predicate");
        };
        let block = worker.block(multiply.block).unwrap();
        let TerminatorKind::Conditional {
            condition,
            when_true,
            when_false,
        } = &block.terminator.as_ref().unwrap().kind
        else {
            panic!("checked multiply must branch");
        };
        assert_eq!(condition, failed);
        let abort = worker
            .block(when_true.target)
            .unwrap()
            .terminator
            .as_ref()
            .unwrap();
        assert!(matches!(
            abort.abort,
            Some(AbortReason::CheckedArithmetic {
                operator: CheckedArithmeticOperator::Multiply,
                ..
            })
        ));
        // The checked result may be transported through SSA block parameters
        // and a shared return block. Follow only the actual success edge and
        // prove that the returned value has the checked product as its sole
        // producer, rather than treating an arbitrary successful return as OK.
        let mut cursor = when_false.target;
        let mut visited = std::collections::BTreeSet::new();
        loop {
            assert!(visited.insert(cursor), "success must not cycle");
            let next = worker.block(cursor).unwrap().terminator.as_ref().unwrap();
            match &next.kind {
                TerminatorKind::Branch(edge) => cursor = edge.target,
                TerminatorKind::Return { values } => {
                    let [returned] = values.as_slice() else {
                        panic!("one actual normal result");
                    };
                    assert!(
                        super::super::routing::from_same_producer(
                            worker,
                            EntityId::Value(*returned),
                            EntityId::Value(*product),
                        ),
                        "only the actual checked result may feed the normal return"
                    );
                    break;
                }
                unexpected => panic!("success must reach the normal return: {unexpected:?}"),
            }
        }
        assert!(worker.instructions.iter().all(|i| !matches!(
            i.operation,
            Operation::Drop { .. } | Operation::BorrowBegin { .. } | Operation::BorrowEnd { .. }
        )));
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        #[cfg(target_os = "macos")]
        {
            use std::{os::unix::process::ExitStatusExt, process::Command};
            let dir = crate::native_tests::TestDirectory::create();
            let ir = dir.join("meter.ll");
            let exe = dir.join("meter");
            std::fs::write(&ir, llvm).unwrap();
            let link = Command::new(crate::test_support::ir_clang())
                .arg(&ir)
                .arg("-o")
                .arg(&exe)
                .output()
                .unwrap();
            assert!(link.status.success(), "{link:?}");
            let run = Command::new(exe)
                .current_dir(dir.join("."))
                .output()
                .unwrap();
            if overflows {
                assert_eq!(run.status.signal(), Some(6), "{run:?}");
                assert!(run.stdout.is_empty(), "{run:?}");
                assert_eq!(run.stderr, b"abort: integer overflow in *\n");
            } else {
                crate::native_tests::boxed_enum_tests::assert_success(&run, b"cmethod\n");
            }
        }
        #[cfg(not(target_os = "macos"))]
        assert!(!llvm.is_empty(), "overflows={overflows}");
    }
}
