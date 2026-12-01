//! SPEC-0454: the new trigger changes routing, not scalar semantics or caller authority.
use super::*;
use crate::{ssa::model::FunctionId, test_support::diagnostics::assert_eq_diagnostic};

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
        let same = |candidate| super::routing::from_same_producer(f, candidate, *actual_owner);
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
                        super::routing::from_same_producer(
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

#[test]
fn conformance_shared_class_static_string_methods_keep_the_imported_loan() {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource,
        ssa::{
            model::{EntityId, EntityType, LoanKind, Operation, TerminatorKind},
            refine::observe_routing,
        },
    };
    use lang_frontend::name_resolution::SymbolKind;

    const BOUND: &str = include_str!("../../../../../conformance/probes/p11_interface_bound.ko");
    const STATIC: &str = include_str!("../../../../../conformance/probes/q16_interface_static.ko");
    const DELEGATED: &str =
        include_str!("../../../../../conformance/probes/z08_interface_delegation.ko");
    let effectful = STATIC.replace(r#"= "dog""#, r#"{ println("entered"); return "dog" }"#);
    assert_ne!(STATIC, effectful);
    for (file, source, method, stdout, refined) in [
        ("p11_interface_bound.ko", BOUND, ".Dog.name.", "dog", true),
        ("q16_interface_static.ko", STATIC, ".Dog.name.", "dog", true),
        (
            "z08_interface_delegation.ko",
            DELEGATED,
            ".BaseGreeter.label.",
            "delegated",
            true,
        ),
        (
            "q16_interface_static.ko",
            effectful.as_str(),
            ".Dog.name.",
            "dog",
            false,
        ),
    ] {
        let unit = UnitSource::analyze_rooted(file, source).unwrap();
        let main = unit.declaration("main", SymbolKind::Function);
        let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
        let (program, entry) = lowered.unwrap();
        let module = program.module(entry.module()).unwrap();
        let methods = module
            .functions
            .iter()
            .filter(|f| f.name.contains(method))
            .collect::<Vec<_>>();
        let [worker] = methods.as_slice() else {
            panic!("{file}: one actual receiver method");
        };
        assert_eq!(routes.contains(&worker.name), refined, "{routes:?}");
        // p11's callers have separate concrete-specialization proofs.
        if refined && file != "p11_interface_bound.ko" {
            assert!(
                routes.contains(&module.function(entry).unwrap().name),
                "{routes:?}"
            );
        }
        crate::ssa::verify::verify_program(&program).unwrap();
        if !refined {
            continue;
        }
        let [block] = worker.blocks.as_slice() else {
            panic!("pure static return is straight-line");
        };
        assert!(matches!(block.parameters.as_slice(), [EntityId::Loan(_)]));
        assert!(matches!(
            worker.receiver,
            Some(EntityType::Loan {
                kind: LoanKind::Shared,
                ..
            })
        ));
        let rows = block
            .instructions
            .iter()
            .map(|&id| worker.instruction(id).unwrap())
            .collect::<Vec<_>>();
        let [literal] = rows.as_slice() else {
            panic!("no reopen, read, or close of the imported loan");
        };
        assert!(
            matches!(&literal.operation, Operation::StringLiteral { bytes, .. } if bytes.as_slice() == stdout.as_bytes())
        );
        let [EntityId::Value(owned)] = literal.results.as_slice() else {
            panic!("one actual String owner");
        };
        assert!(
            matches!(&block.terminator.as_ref().unwrap().kind, TerminatorKind::Return { values }
            if values.as_slice() == [*owned])
        );
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        #[cfg(target_os = "macos")]
        {
            use std::process::Command;
            let dir = crate::native_tests::TestDirectory::create();
            let ir = dir.join("method.ll");
            let exe = dir.join("method");
            std::fs::write(&ir, llvm).unwrap();
            let link = Command::new(crate::test_support::ir_clang())
                .arg(&ir)
                .arg("-o")
                .arg(&exe)
                .output()
                .unwrap();
            assert!(link.status.success(), "{link:?}");
            let run = Command::new(exe).output().unwrap();
            crate::native_tests::boxed_enum_tests::assert_success(
                &run,
                format!("{stdout}\n").as_bytes(),
            );
        }
        #[cfg(not(target_os = "macos"))]
        assert!(!llvm.is_empty(), "{file}");
    }
}

#[test]
fn conformance_builtin_error_static_message_borrows_until_actual_abort() {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource,
        ssa::{
            model::{AbortReason, EntityId, LoanKind, Operation, TerminatorKind},
            refine::observe_routing,
        },
    };
    use lang_frontend::name_resolution::SymbolKind;
    const SOURCE: &str = include_str!("../../../../../conformance/probes/p45_abort_message.ko");
    let unit = UnitSource::analyze_rooted("p45_abort_message.ko", SOURCE).unwrap();
    let main = unit.declaration("main", SymbolKind::Function);
    let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
    let (program, entry) = lowered.unwrap();
    let function = program
        .module(entry.module())
        .unwrap()
        .function(entry)
        .unwrap();
    assert!(routes.contains(&function.name), "{routes:?}");

    let [block] = function.blocks.as_slice() else {
        panic!("message evaluated on one fatal edge");
    };
    let abort = block.terminator.as_ref().unwrap();
    assert!(matches!(abort.kind, TerminatorKind::Abort));
    let Some(AbortReason::Error { message }) = &abort.abort else {
        panic!("actual message loan");
    };
    let rows = block
        .instructions
        .iter()
        .map(|&id| function.instruction(id).unwrap())
        .collect::<Vec<_>>();
    let [literal, root, begin] = rows.as_slice() else {
        panic!("no early End, Drop, or synthetic dispatch: {rows:?}");
    };
    assert!(
        matches!(&literal.operation, Operation::StringLiteral { bytes, .. } if bytes.as_slice() == b"boom")
    );
    let [EntityId::Value(owner)] = literal.results.as_slice() else {
        panic!("real temporary owner");
    };
    assert_eq!(root.operation, Operation::RootPlace { owner: *owner });
    let [EntityId::Place(place)] = root.results.as_slice() else {
        panic!("real message storage");
    };
    assert_eq!(
        begin.operation,
        Operation::BorrowBegin {
            place: *place,
            kind: LoanKind::Shared
        }
    );
    assert_eq!(begin.results.as_slice(), [EntityId::Loan(*message)]);
    crate::ssa::verify::verify_program(&program).unwrap();
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    #[cfg(target_os = "macos")]
    {
        use std::{os::unix::process::ExitStatusExt, process::Command};
        let dir = crate::native_tests::TestDirectory::create();
        let ir = dir.join("abort.ll");
        let exe = dir.join("abort");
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
        assert_eq!(run.status.signal(), Some(6), "{run:?}");
        assert!(run.stdout.is_empty(), "{run:?}");
        assert_eq!(run.stderr, b"abort: boom\n");
    }
    #[cfg(not(target_os = "macos"))]
    assert!(!llvm.is_empty());

    let computed = format!(
        "fun message(): String = \"boom\"\n{}",
        SOURCE.replace(r#"error("boom")"#, "error(message())"),
    );
    let unit = UnitSource::analyze_rooted("p45_abort_message.ko", &computed).unwrap();
    let main = unit.declaration("main", SymbolKind::Function);
    let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
    assert!(
        !routes.iter().any(|name| name.contains(".main.d")),
        "{routes:?}"
    );
    crate::ssa::verify::verify_program(&lowered.expect("legal computed-message neighbor").0)
        .unwrap();
}

#[test]
fn conformance_value_class_call_arithmetic_forwards_the_imported_shared_receiver() {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource,
        ssa::{
            model::{
                AbortReason, CheckedArithmeticOperator, EntityId, EntityType, LoanKind, Operation,
                TerminatorKind,
            },
            refine::observe_routing,
        },
    };
    use lang_frontend::name_resolution::SymbolKind;

    const SOURCE: &str =
        include_str!("../../../../../conformance/probes/t09_vmethod_calls_method.ko");
    let overflow = SOURCE.replace("V(1).quad()", "V(600000000).quad()");
    let opaque = format!(
        "fun factor(): Int {{ println(\"factor\"); return 2 }}\n{}",
        SOURCE.replace("this.dbl() * 2", "this.dbl() * factor()")
    );
    assert_ne!(SOURCE, overflow);
    assert!(opaque.contains("this.dbl() * factor()"));
    for (source, refined, overflows) in [
        (SOURCE, true, false),
        (overflow.as_str(), true, true),
        (opaque.as_str(), false, false),
    ] {
        let unit = UnitSource::analyze_rooted("t09_vmethod_calls_method.ko", source).unwrap();
        let main = unit.declaration("main", SymbolKind::Function);
        let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
        let (program, entry) = lowered.unwrap();
        let module = program.module(entry.module()).unwrap();
        let find = |method: &str| {
            module
                .functions
                .iter()
                .find(|f| f.name.contains(method))
                .unwrap()
        };
        let (quad, dbl) = (find(".V.quad."), find(".V.dbl."));
        assert_eq!(routes.contains(&quad.name), refined, "{routes:?}");
        assert!(routes.contains(&dbl.name), "{routes:?}");
        crate::ssa::verify::verify_program(&program).unwrap();
        if !refined {
            continue;
        }
        assert!(
            routes.contains(&module.function(entry).unwrap().name),
            "{routes:?}"
        );
        let start = quad.block(quad.entry_block().unwrap()).unwrap();
        let [incoming @ EntityId::Loan(loan)] = start.parameters.as_slice() else {
            panic!("one actual incoming Shared receiver");
        };
        assert!(matches!(
            quad.entity(*incoming).unwrap().ty,
            EntityType::Loan {
                kind: LoanKind::Shared,
                ..
            }
        ));
        assert_eq!(quad.receiver, Some(quad.entity(*incoming).unwrap().ty));
        let calls = quad
            .instructions
            .iter()
            .filter(|r| matches!(r.operation, Operation::DirectCall { .. }))
            .collect::<Vec<_>>();
        let [call] = calls.as_slice() else {
            panic!("one actual forwarded call");
        };
        assert!(
            matches!(&call.operation, Operation::DirectCall { callee, receiver: Some(EntityId::Loan(actual)), arguments }
            if *callee == dbl.id && actual == loan && arguments.is_empty())
        );
        let [EntityId::Value(call_value)] = call.results.as_slice() else {
            panic!("actual scalar result");
        };
        let operations = quad
            .instructions
            .iter()
            .filter(|r| {
                matches!(r.operation,
            Operation::CheckedArithmetic { operator: CheckedArithmeticOperator::Multiply, left, .. }
            if left == *call_value)
            })
            .collect::<Vec<_>>();
        let [multiply] = operations.as_slice() else {
            panic!("actual call result feeds checked multiply");
        };
        let [EntityId::Value(product), EntityId::Value(failed)] = multiply.results.as_slice()
        else {
            panic!("real checked result and failure predicate");
        };
        let TerminatorKind::Conditional {
            condition,
            when_true,
            when_false,
        } = &quad
            .block(multiply.block)
            .unwrap()
            .terminator
            .as_ref()
            .unwrap()
            .kind
        else {
            panic!("checked multiply must branch");
        };
        assert_eq!(condition, failed);
        assert!(matches!(
            quad.block(when_true.target)
                .unwrap()
                .terminator
                .as_ref()
                .unwrap()
                .abort,
            Some(AbortReason::CheckedArithmetic {
                operator: CheckedArithmeticOperator::Multiply,
                ..
            })
        ));
        let mut cursor = when_false.target;
        let mut visited = std::collections::BTreeSet::new();
        loop {
            assert!(visited.insert(cursor));
            match &quad
                .block(cursor)
                .unwrap()
                .terminator
                .as_ref()
                .unwrap()
                .kind
            {
                TerminatorKind::Branch(edge) => cursor = edge.target,
                TerminatorKind::Return { values } => {
                    let [returned] = values.as_slice() else {
                        panic!("one actual scalar result");
                    };
                    assert!(super::routing::from_same_producer(
                        quad,
                        EntityId::Value(*returned),
                        EntityId::Value(*product)
                    ));
                    break;
                }
                other => panic!("never substitute an unrelated result: {other:?}"),
            }
        }
        assert!(quad.instructions.iter().all(|row| !matches!(
            row.operation,
            Operation::BorrowBegin { .. }
                | Operation::BorrowEnd { .. }
                | Operation::SharedReborrow { .. }
                | Operation::Drop { .. }
        )));
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        #[cfg(target_os = "macos")]
        {
            use std::{os::unix::process::ExitStatusExt, process::Command};
            let dir = crate::native_tests::TestDirectory::create();
            let ir = dir.join("vmethod.ll");
            let exe = dir.join("vmethod");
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
                crate::native_tests::boxed_enum_tests::assert_success(&run, b"vmethod-chain\n");
            }
        }
        #[cfg(not(target_os = "macos"))]
        assert!(!llvm.is_empty(), "overflows={overflows}");
    }
}

#[test]
fn conformance_q16_receiver_and_produced_string_retire_as_distinct_owners() {
    use crate::{
        llvm::entry::NativeEntryPlan,
        native_tests::{TestDirectory, boxed_enum_tests::unit_source::UnitSource},
        ssa::{
            model::{EntityId, LoanKind, Operation},
            refine::observe_routing,
        },
    };
    use lang_frontend::{
        name_resolution::SymbolKind,
        ownership_checking::{UnitDropPoint, UnitDropTarget, UnitLoanTarget},
    };
    use std::process::Command;

    const SOURCE: &str = include_str!("../../../../../conformance/probes/q16_interface_static.ko");
    let unit = UnitSource::analyze_rooted("q16_interface_static.ko", SOURCE).unwrap();
    let owned = unit.ownership();
    let [outer] = owned.direct_call_loan_ends() else {
        panic!("one exact outer normal End");
    };
    let print_loan = outer.loan();
    let producer = print_loan.argument();
    assert_eq!(print_loan.target(), &UnitLoanTarget::Temporary(producer));
    assert_eq!(outer.point(), UnitDropPoint::CallReturn(print_loan.call()));
    let [inner] = owned.receiver_call_return_ends() else {
        panic!("one exact receiver End");
    };
    assert_eq!(inner.point(), UnitDropPoint::CallReturn(producer));
    let lang_frontend::ownership_checking::UnitReceiverOwnershipTarget::Place(place) =
        inner.receiver().target()
    else {
        panic!("actual named receiver");
    };
    let [class_drop, string_drop] = owned.drops() else {
        panic!("distinct receiver and result Drops");
    };
    assert_eq!(class_drop.target(), UnitDropTarget::Named(place.root()));
    assert_eq!(class_drop.point(), inner.point());
    assert_eq!(string_drop.target(), UnitDropTarget::Temporary(producer));
    assert_eq!(string_drop.point(), outer.point());

    let main = unit.declaration("main", SymbolKind::Function);
    let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
    let (program, entry) = lowered.expect("ordinary q16");
    let module = program.module(entry.module()).unwrap();
    let f = module.function(entry).unwrap();
    let method = module
        .functions
        .iter()
        .find(|f| f.name.contains(".Dog.name."))
        .unwrap();
    assert!(
        routes.contains(&f.name) && routes.contains(&method.name),
        "{routes:?}"
    );
    let call = f
        .instructions
        .iter()
        .find(|row| {
            matches!(row.operation,
        Operation::DirectCall { callee, .. } if callee == method.id)
        })
        .unwrap();
    let Operation::DirectCall {
        receiver: Some(EntityId::Loan(receiver)),
        ..
    } = call.operation
    else {
        panic!("actual existing Shared receiver ABI");
    };
    let [EntityId::Value(text)] = call.results.as_slice() else {
        panic!("actual returned String");
    };
    let rows = f
        .block(call.block)
        .unwrap()
        .instructions
        .iter()
        .map(|&id| f.instruction(id).unwrap())
        .collect::<Vec<_>>();
    let row = |pred: &dyn Fn(&Operation) -> bool| {
        rows.iter()
            .enumerate()
            .find(|(_, row)| pred(&row.operation))
            .unwrap()
    };
    let (_, receiver_begin) = rows
        .iter()
        .enumerate()
        .find(|(_, row)| row.results.as_slice() == [EntityId::Loan(receiver)])
        .unwrap();
    let Operation::BorrowBegin {
        place: recv,
        kind: LoanKind::Shared,
    } = receiver_begin.operation
    else {
        panic!("actual receiver ready before dispatch");
    };
    let recv_root = rows
        .iter()
        .find(|row| row.results.as_slice() == [EntityId::Place(recv)])
        .unwrap();
    let Operation::RootPlace { owner: dog } = recv_root.operation else {
        unreachable!()
    };
    assert_ne!(dog, *text);
    let inner_call = rows.iter().position(|row| row.id == call.id).unwrap();
    let (recv_end, _) = row(&|op| *op == Operation::BorrowEnd { loan: receiver });
    let (recv_drop, _) = row(&|op| *op == Operation::Drop { owner: dog });
    let (text_root, text_row) = row(&|op| *op == Operation::RootPlace { owner: *text });
    let [EntityId::Place(storage)] = text_row.results.as_slice() else {
        unreachable!()
    };
    let (text_begin, text_row) = row(&|op| {
        *op == Operation::BorrowBegin {
            place: *storage,
            kind: LoanKind::Shared,
        }
    });
    let [EntityId::Loan(text_loan)] = text_row.results.as_slice() else {
        unreachable!()
    };
    let (printed, _) = row(&|op| *op == Operation::PrintString { value: *text_loan });
    let (text_end, _) = row(&|op| *op == Operation::BorrowEnd { loan: *text_loan });
    let (text_drop, _) = row(&|op| *op == Operation::Drop { owner: *text });
    let order = [
        inner_call, recv_end, recv_drop, text_root, text_begin, printed, text_end, text_drop,
    ];
    assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{order:?}");
    crate::ssa::verify::verify_program(&program).unwrap();
    let dir = TestDirectory::create();
    let object = dir.join("q16.o");
    let exe = dir.join("q16");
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
    crate::native_tests::boxed_enum_tests::assert_success(&run, b"dog\n");

    let p11 = include_str!("../../../../../conformance/probes/p11_interface_bound.ko");
    let imported_concrete = p11.replace("fun <T : Named> greet(x: T)", "fun greet(x: Dog)");
    let unit = UnitSource::analyze_rooted("p11_interface_bound.ko", &imported_concrete).unwrap();
    assert!(
        unit.ownership().direct_call_loan_ends().iter().all(|end| {
            !matches!(end.loan().target(), UnitLoanTarget::Temporary(owner)
            if unit.parsed().ast().expressions().get(owner.expression()).is_ok_and(|e|
                unit.sources().slice(e.span()) == Ok("x.name()")))
        }),
        "a non-specialized imported receiver is not authorized by the named-local or concrete-generic contract"
    );
}

#[test]
fn conformance_p44b_caller_retires_receiver_before_scalar_branch() {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
        },
        ssa::{
            model::{ComparisonOperator, EntityId, LoanKind, Operation, TerminatorKind},
            refine::observe_routing,
        },
    };
    use lang_frontend::{
        name_resolution::SymbolKind,
        ownership_checking::{UnitDropPoint, UnitDropTarget},
    };
    const SOURCE: &str = include_str!("../../../../../conformance/probes/p44b_method_on_class.ko");
    let false_case = SOURCE.replace("Meter(2)", "Meter(1)");
    assert_ne!(SOURCE, false_case);
    for (source, out) in [
        (SOURCE, b"cmethod\n".as_slice()),
        (false_case.as_str(), b""),
    ] {
        let unit = UnitSource::analyze_rooted("p44b_method_on_class.ko", source).unwrap();
        let main = unit.declaration("main", SymbolKind::Function);
        let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
        let (program, entry) = lowered.unwrap();
        let module = program.module(entry.module()).unwrap();
        let f = module.function(entry).unwrap();
        let worker = module
            .functions
            .iter()
            .find(|f| f.name.contains(".Meter.cm."))
            .unwrap();
        assert!(
            routes.contains(&f.name) && routes.contains(&worker.name),
            "{routes:?}"
        );
        let find = |predicate: &dyn Fn(&Operation) -> bool| {
            let rows = f
                .instructions
                .iter()
                .filter(|row| predicate(&row.operation))
                .collect::<Vec<_>>();
            let [row] = rows.as_slice() else {
                panic!("expected exactly one operation: {rows:?}");
            };
            *row
        };
        let alloc = find(&|op| matches!(op, Operation::HeapAllocate { .. }));
        let [EntityId::Value(created)] = alloc.results.as_slice() else {
            unreachable!()
        };
        let call =
            find(&|op| matches!(op, Operation::DirectCall { callee, .. } if *callee == worker.id));
        let Operation::DirectCall {
            receiver: Some(EntityId::Loan(loan)),
            ..
        } = call.operation
        else {
            panic!("existing shared ABI");
        };
        let [EntityId::Value(result)] = call.results.as_slice() else {
            panic!("one actual scalar result");
        };
        let begin = find(&|op| {
            matches!(
                op,
                Operation::BorrowBegin {
                    kind: LoanKind::Shared,
                    ..
                }
            ) && f
                .instructions
                .iter()
                .any(|row| &row.operation == op && row.results.as_slice() == [EntityId::Loan(loan)])
        });
        let Operation::BorrowBegin { place, .. } = begin.operation else {
            unreachable!()
        };
        let root = f
            .instructions
            .iter()
            .find(|row| row.results.as_slice() == [EntityId::Place(place)])
            .unwrap();
        let Operation::RootPlace { owner } = root.operation else {
            unreachable!()
        };
        assert!(super::routing::from_same_producer(
            f,
            EntityId::Value(owner),
            EntityId::Value(*created)
        ));
        let end = find(&|op| *op == Operation::BorrowEnd { loan });
        let drop = find(&|op| *op == Operation::Drop { owner });
        let compare = find(
            &|op| matches!(op, Operation::Compare { operator: ComparisonOperator::Equal, left, .. } if *left == *result),
        );
        let [EntityId::Value(predicate)] = compare.results.as_slice() else {
            unreachable!()
        };
        let block = f.block(call.block).unwrap();
        let order = [root, begin, call, end, drop, compare].map(|row| {
            block
                .instructions
                .iter()
                .position(|&id| id == row.id)
                .unwrap()
        });
        assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{order:?}");
        assert!(matches!(block.terminator.as_ref().unwrap().kind,
            TerminatorKind::Conditional { condition, .. } if condition == *predicate));
        crate::ssa::verify::verify_program(&program).unwrap();
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        #[cfg(target_os = "macos")]
        assert_success(&run_counted_allocations_in_order(&llvm, &[0]), out);
        #[cfg(not(target_os = "macos"))]
        assert!(!llvm.is_empty(), "{out:?}");
    }
    let retained = SOURCE.replace(
        r#"println("cmethod")"#,
        r#"if (m.cm() == 200) { println("cmethod") }"#,
    );
    assert_ne!(SOURCE, retained);
    let unit = UnitSource::analyze_rooted("p44b_method_on_class.ko", &retained).unwrap();
    let owned = unit.ownership();
    let mut ends = owned.receiver_call_return_ends().iter().collect::<Vec<_>>();
    ends.sort_by_key(|end| end.receiver().end_span().start());
    let [first, _later] = ends.as_slice() else {
        panic!("two actual receiver uses");
    };
    let first_point = UnitDropPoint::CallReturn(first.receiver().call());
    assert!(
        owned.drops().iter().all(|drop| drop.point() != first_point
            || !matches!(drop.target(), UnitDropTarget::Named(_)))
    );
    let main = unit.declaration("main", SymbolKind::Function);
    let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
    assert!(
        !routes.iter().any(|name| name.contains(".main.d")),
        "{routes:?}"
    );
    crate::ssa::verify::verify_program(&lowered.expect("legal later receiver reference").0)
        .unwrap();
}

#[test]
fn conformance_p29_qualified_super_concat_uses_exact_static_targets_and_owner_order() {
    use crate::{
        llvm::entry::NativeEntryPlan,
        native_tests::{TestDirectory, boxed_enum_tests::unit_source::UnitSource},
        ssa::{
            model::{EntityId, EntityType, LoanKind, Operation, TerminatorKind},
            refine::observe_routing,
        },
    };
    use lang_frontend::{
        name_resolution::SymbolKind,
        ownership_checking::{UnitDropPoint, UnitDropTarget},
    };
    use std::process::Command;
    const SOURCE: &str = include_str!("../../../../../conformance/probes/p29_default_super.ko");
    let unit = UnitSource::analyze_rooted("p29_default_super.ko", SOURCE).unwrap();
    let main = unit.declaration("main", SymbolKind::Function);
    let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
    let (program, entry) = lowered.unwrap();
    let module = program.module(entry.module()).unwrap();
    let find = |stem: &str| {
        module
            .functions
            .iter()
            .find(|f| f.name.contains(stem))
            .unwrap()
    };
    let (worker, left, right) = (find(".C.hi."), find(".A.hi."), find(".B.hi."));
    for f in [worker, left, right, module.function(entry).unwrap()] {
        assert!(routes.contains(&f.name), "{routes:?}");
    }
    let owned = unit.ownership();
    let mut proofs = owned
        .receiver_call_return_ends()
        .iter()
        .filter(|row| {
            matches!(
                unit.sources().slice(row.receiver().end_span()),
                Ok("super<A>.hi()" | "super<B>.hi()")
            )
        })
        .collect::<Vec<_>>();
    proofs.sort_by_key(|end| end.receiver().end_span().start());
    let [a, b] = proofs.as_slice() else {
        panic!("both actual super receiver Ends");
    };
    let drops = owned
        .drops()
        .iter()
        .filter(|d| matches!(d.point(), UnitDropPoint::AfterBinaryOperands(_)))
        .map(|d| d.target())
        .collect::<Vec<_>>();
    assert_eq!(
        drops,
        [
            UnitDropTarget::Temporary(b.receiver().call()),
            UnitDropTarget::Temporary(a.receiver().call())
        ]
    );
    assert!(matches!(
        worker.receiver,
        Some(EntityType::Loan {
            kind: LoanKind::Shared,
            ..
        })
    ));
    let [block] = worker.blocks.as_slice() else {
        panic!("ordinary straight-line concat");
    };
    let [EntityId::Loan(imported)] = block.parameters.as_slice() else {
        panic!("actual imported receiver");
    };
    let rows = block
        .instructions
        .iter()
        .map(|&id| worker.instruction(id).unwrap())
        .collect::<Vec<_>>();
    let [first, second, concat, drop_right, drop_left] = rows.as_slice() else {
        panic!("no ABI wrappers or premature loan cleanup: {rows:?}");
    };
    let result = |row: &crate::ssa::model::Instruction| {
        let [EntityId::Value(owner)] = row.results.as_slice() else {
            panic!("one real owned result");
        };
        *owner
    };
    let (a, b, combined) = (result(first), result(second), result(concat));
    for (row, target) in [(first, left.id), (second, right.id)] {
        assert!(
            matches!(&row.operation, Operation::DirectCall { callee, receiver: Some(EntityId::Loan(loan)), arguments }
            if *callee == target && loan == imported && arguments.is_empty())
        );
    }
    assert_eq!(
        concat.operation,
        Operation::StringConcat {
            left: EntityId::Value(a),
            right: EntityId::Value(b)
        }
    );
    assert_eq!(drop_right.operation, Operation::Drop { owner: b });
    assert_eq!(drop_left.operation, Operation::Drop { owner: a });
    assert!(
        matches!(&block.terminator.as_ref().unwrap().kind, TerminatorKind::Return { values }
        if values.as_slice() == [combined])
    );
    crate::ssa::verify::verify_program(&program).unwrap();
    let dir = TestDirectory::create();
    let object = dir.join("super.o");
    let exe = dir.join("super");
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
    crate::native_tests::boxed_enum_tests::assert_success(&run, b"ab\n");

    let ordinary = SOURCE
        .replace(
            "C() : A, B {",
            r#"C() : A, B { fun normal(): String = "b";"#,
        )
        .replace("super<B>.hi()", "this.normal()");
    assert_ne!(SOURCE, ordinary);
    let unit = UnitSource::analyze_rooted("p29_default_super.ko", &ordinary).unwrap();
    let main = unit.declaration("main", SymbolKind::Function);
    let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
    assert!(
        !routes.iter().any(|name| name.contains(".C.hi.")),
        "{routes:?}"
    );
    crate::ssa::verify::verify_program(&lowered.expect("legal ordinary member neighbor").0)
        .unwrap();
}

#[test]
fn conformance_x01_explicit_return_reads_the_existing_imported_class_loan() {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
        },
        ssa::{
            model::{EntityId, EntityType, LoanKind, Operation, TerminatorKind},
            refine::observe_routing,
        },
    };
    use lang_frontend::name_resolution::SymbolKind;

    const SOURCE: &str =
        include_str!("../../../../../conformance/probes/x01_nullable_class_retest.ko");
    let unit = UnitSource::analyze_rooted("x01_nullable_class_retest.ko", SOURCE).unwrap();
    let main = unit.declaration("main", SymbolKind::Function);
    let worker = unit.declaration("use", SymbolKind::Function);
    let worker_span = unit.declaration_span(worker);
    let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
    let (program, entry) = lowered.unwrap();
    let module = program.module(entry.module()).unwrap();
    let worker = module
        .functions
        .iter()
        .find(|f| f.origin.span() == worker_span)
        .unwrap();
    assert!(routes.contains(&worker.name), "{routes:?}");
    assert!(
        routes.contains(&module.function(entry).unwrap().name),
        "nullable caller unchanged: {routes:?}"
    );
    let start = worker.block(worker.entry_block().unwrap()).unwrap();
    let [actual @ EntityId::Loan(imported)] = start.parameters.as_slice() else {
        panic!("actual shared Node borrowed parameter");
    };
    assert!(matches!(
        worker.entity(*actual).unwrap().ty,
        EntityType::Loan {
            kind: LoanKind::Shared,
            ..
        }
    ));
    let [read] = worker.instructions.as_slice() else {
        panic!("no local loan or Drop must be invented");
    };
    assert_eq!(
        read.operation,
        Operation::HeapFieldRead {
            receiver: *imported,
            field: 0
        }
    );
    let [field @ EntityId::Value(_)] = read.results.as_slice() else {
        panic!("actual copied field");
    };
    let returns = worker
        .blocks
        .iter()
        .filter_map(|b| match &b.terminator.as_ref()?.kind {
            TerminatorKind::Return { values } => Some(values.as_slice()),
            _ => None,
        })
        .collect::<Vec<_>>();
    let [returned] = returns.as_slice() else {
        panic!("one actual copied return");
    };
    let [value] = *returned else {
        panic!("one actual returned value");
    };
    assert!(super::routing::from_same_producer(
        worker,
        EntityId::Value(*value),
        *field
    ));
    crate::ssa::verify::verify_program(&program).unwrap();
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    #[cfg(target_os = "macos")]
    assert_success(&run_counted_allocations_in_order(&llvm, &[0]), b"retest\n");
    #[cfg(not(target_os = "macos"))]
    assert!(!llvm.is_empty());

    let computed = SOURCE.replace("return n.v", "return n.v + 1");
    assert_ne!(SOURCE, computed);
    let unit = UnitSource::analyze_rooted("x01_nullable_class_retest.ko", &computed).unwrap();
    let main = unit.declaration("main", SymbolKind::Function);
    let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
    assert!(
        !routes.iter().any(|name| name.contains(".use.d")),
        "{routes:?}"
    );
    crate::ssa::verify::verify_program(&lowered.expect("legal computed field result").0).unwrap();
}

#[test]
fn scalar_trigger_preserves_non_scalar_signature_boundaries() {
    for source in [
        "class Token()\nfun f(t: Token): Int = 1",
        "fun f(s: String): Int = 1",
    ] {
        let (result, routed) = route(source);
        let program =
            result.unwrap_or_else(|error| panic!("existing source failed: {source}: {error:?}"));
        assert!(
            !routed,
            "the scalar-only trigger must not widen non-scalar signatures: {source}"
        );
        crate::llvm::render_verified_program(&program).expect("existing path still verifies");
    }
}

#[test]
fn non_scalar_signatures_project_routing_and_native_output_are_stable() {
    let helper = "class Token(val id: Int)\n\
                  fun borrow_token(t: Token): Int = 1\n\
                  fun borrow_str(s: String): Int = 2\n\
                  fun own_str(own s: String): Int = 3";
    let consumer = "fun main(): Unit { if (borrow_token(Token(1)) + borrow_str(\"a\") + own_str(\"b\".clone()) == 6) { println(\"non-scalar-sig-ok\") } }";
    let mut expected = None;
    for reverse in [false, true] {
        let (program, _, routed) = lower_project(helper, consumer, reverse);
        for name in ["koven.p.borrow_token.d", "koven.p.borrow_str.d"] {
            assert!(
                !routed.iter().any(|r| r.starts_with(name)),
                "{name}: {routed:?}"
            );
        }
        assert!(
            routed.iter().any(|r| r.starts_with("koven.p.own_str.d")),
            "only the owned String has a checked entry retirement: {routed:?}"
        );
        crate::ssa::verify::verify_program(&program).expect("complete SSA/ownership verifier");
        let llvm = crate::llvm::render_verified_program(&program).expect("non-scalar project LLVM");
        let actual = (render_program(&program), llvm);
        if let Some(expected) = &expected {
            assert_eq_diagnostic!(expected, &actual, "input order must not change output");
        }
        expected = Some(actual);
    }
    let source = format!("{helper}\n{consumer}");
    let run = crate::native_tests::emit_link_and_run("non_scalar_sig.ko", &source, "main");
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, b"non-scalar-sig-ok\n");
}

/// Keeps the real validated Unit boundary and ordinary routing for two source files.
fn lower_project(
    helper: &str,
    consumer: &str,
    reverse: bool,
) -> (Program, FunctionId, Vec<String>) {
    let mut sources = SourceMap::new();
    let (helper_id, helper_file) =
        parsed(&mut sources, "p/helper.ko", &format!("package p\n{helper}"));
    let (main_id, main_file) = parsed(&mut sources, "p/main.ko", &format!("package p\n{consumer}"));
    let mut inputs = [
        SourceUnitInput::new("root", "p/helper.ko", helper_id, &helper_file),
        SourceUnitInput::new("root", "p/main.ko", main_id, &main_file),
    ];
    if reverse {
        inputs.reverse();
    }
    let (name_environment, type_environment) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &type_environment);
    let entry = declaration(&names, "p", "main");
    let (result, routed) = observe_routing(|| {
        lower_scalar_unit_with_entry(
            &sources,
            &inputs,
            &names,
            &type_environment,
            &typed,
            &owned,
            entry,
        )
    });
    let (program, root) = result.expect("original project must lower through the normal Unit gate");
    (program, root, routed)
}

#[test]
fn generic_scalar_instance_and_caller_refine_without_another_trigger() {
    for sibling in [
        "",
        "\nfun uncalled(own x: Int?): Int = if (x == null) 0 else 1",
    ] {
        let mut expected = None;
        for reverse in [false, true] {
            let (program, _, routed) = lower_project(
                &format!("fun <T> identity(own x: T): T = x{sibling}"),
                "fun main(): Int = identity<Int>(1)",
                reverse,
            );
            assert!(
                routed.iter().any(|name| name.contains(".identity.")),
                "generic scalar instance must refine: {routed:?}"
            );
            assert!(
                routed.iter().any(|name| name.starts_with("koven.p.main.d")),
                "generic scalar caller must refine: {routed:?}"
            );
            assert!(
                !routed
                    .iter()
                    .any(|name| name.starts_with("koven.p.uncalled.d"))
            );
            crate::ssa::verify::verify_program(&program).expect("complete SSA/ownership verifier");
            let llvm = crate::llvm::render_verified_program(&program)
                .expect("generic scalar LLVM verifies");
            let actual = (render_program(&program), llvm);
            if let Some(expected) = &expected {
                assert_eq_diagnostic!(
                    expected,
                    &actual,
                    "input order must not change generic scalar output"
                );
            }
            expected = Some(actual);
        }
    }
}

#[test]
fn scalar_calls_control_and_generic_execute_through_the_native_entry() {
    let source = "fun <T> identity(own x: T): T = x\n                  fun step(n: Int): Int = if (n > 0 && n < 10) identity<Int>(n + 1) else 0\n                  fun sum_to(limit: Int): Int { var i = 0; var total = 0; while (i < limit) { i = i + 1; total = total + step(i) }; return total }\n                  fun main(): Unit { if (sum_to(3) == 9) { println(\"scalar-control-generic-ok\") } }";
    let (run, routed) = observe_routing(|| {
        crate::native_tests::emit_link_and_run("scalar_control_generic.ko", source, "main")
    });
    for name in [".identity.", ".step.d", ".sum_to.d"] {
        assert!(
            routed.iter().any(|entry| entry.contains(name)),
            "expected {name} in routed: {routed:?}"
        );
    }
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, b"scalar-control-generic-ok\n");
    assert!(run.stderr.is_empty(), "{run:?}");
}

#[test]
fn scalar_project_routing_native_output_and_sibling_isolation_are_stable() {
    use std::process::Command;

    let helper = "fun f(x: Int): Int { var total = x; val next = total + 1; total = next; return total }\n\
                  fun flipped(b: Boolean): Boolean = !b";
    let consumer = "fun main(): Unit { if (f(40) == 41 && flipped(false)) { println(\"linear-project-ok\") } }";
    for sibling in [
        "",
        "\nfun uncalled(own x: Int?): Int = if (x == null) 0 else 1",
    ] {
        // Adding a declaration may renumber main's source symbol. Compare full IR for
        // identical source bytes; sibling isolation requires the same route and native result.
        let mut expected = None;
        for reverse in [false, true] {
            let (program, root, routed) =
                lower_project(&format!("{helper}{sibling}"), consumer, reverse);
            for name in ["koven.p.f.d", "koven.p.flipped.d"] {
                assert!(
                    routed.iter().any(|routed| routed.starts_with(name)),
                    "{name}: {routed:?}"
                );
            }
            assert!(
                !routed
                    .iter()
                    .any(|name| name.starts_with("koven.p.uncalled.d"))
            );
            let rendered = render_program(&program);
            let llvm = crate::llvm::render_verified_program_with_entry(&program, root)
                .expect("project SSA/ownership and LLVM verify");
            let actual = (rendered, llvm.clone());
            if let Some(expected) = &expected {
                assert_eq_diagnostic!(
                    expected,
                    &actual,
                    "input order must not change output for identical source bytes"
                );
            }
            expected = Some(actual);

            let directory = crate::native_tests::TestDirectory::create();
            let ir = directory.join("program.ll");
            let executable = directory.join("program");
            std::fs::write(&ir, llvm).expect("write verified LLVM");
            let linked = Command::new(crate::test_support::clang())
                .arg(&ir)
                .arg("-o")
                .arg(&executable)
                .output()
                .expect("clang launches");
            assert!(linked.status.success(), "{linked:?}");
            let run = Command::new(&executable)
                .output()
                .expect("project executable launches");
            assert!(run.status.success(), "{run:?}");
            assert_eq!(run.stdout, b"linear-project-ok\n");
            assert!(run.stderr.is_empty(), "{run:?}");
        }
    }
}

#[test]
fn scalar_widths_and_boolean_results_execute_through_the_native_entry() {
    let mut source = "fun flipped(b: Boolean): Boolean = !b\n".to_owned();
    let mut conditions = Vec::new();
    let mut arguments = String::new();
    for ty in [
        "Byte", "Short", "Int", "Long", "UByte", "UShort", "UInt", "ULong",
    ] {
        let suffix = if ty.starts_with('U') { "u" } else { "" };
        source.push_str(&format!(
            "fun step_{ty}(x: {ty}): {ty} {{ val one: {ty} = 1{suffix}; return x + one }}\n"
        ));
        arguments.push_str(&format!(
            "val input_{ty}: {ty} = 40{suffix}; val expected_{ty}: {ty} = 41{suffix}\n"
        ));
        conditions.push(format!("step_{ty}(input_{ty}) == expected_{ty}"));
    }
    source.push_str(&format!(
        "fun main(): Unit {{ {arguments}if ({} && flipped(false)) {{ println(\"linear-scalars-ok\") }} }}",
        conditions.join(" && "),
    ));
    let run = crate::native_tests::emit_link_and_run("linear_scalars.ko", &source, "main");
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, b"linear-scalars-ok\n");
    assert!(run.stderr.is_empty(), "{run:?}");
}

#[test]
#[cfg(unix)]
fn scalar_checked_arithmetic_still_aborts_instead_of_wrapping_or_dividing_by_zero() {
    use std::os::unix::process::ExitStatusExt;

    for (expression, argument) in [
        ("x + 1", "2147483647"),
        ("1 / x", "0"),
        ("x / -1", "-2147483648"),
    ] {
        let source = format!(
            "fun f(x: Int): Int = {expression}\n\
             fun main(): Unit {{ val result = f({argument}); println(\"unexpected-normal-exit\") }}"
        );
        let (result, routed) = route(&source);
        result.expect("checked scalar source verifies");
        assert!(routed, "the test must exercise refined checked arithmetic");
        let run = crate::native_tests::emit_link_and_run("linear_abort.ko", &source, "main");
        assert_eq!(
            run.status.signal(),
            Some(6),
            "checked arithmetic must SIGABRT: {run:?}"
        );
        assert!(
            run.stdout.is_empty(),
            "normal successor must not execute: {run:?}"
        );
    }
}

#[test]
fn refined_linear_and_legacy_branch_helpers_coexist_in_the_native_program() {
    let source = "fun linear(x: Int): Int = x + 1\n\
                  fun compat_tag(s: String): Int = 1\n\
                  fun main(): Unit {\n\
                      var marker: Int = 0\n\
                      val previous = replace(&marker, 1)\n\
                      if (previous == 0 && marker == 1 && linear(40) == 41 && compat_tag(\"ok\") == 1) { println(\"mixed-linear-ok\") }\n\
                  }";
    let (run, routed) = observe_routing(|| {
        crate::native_tests::emit_link_and_run("mixed_linear.ko", source, "main")
    });
    assert!(
        routed.iter().any(|name| name.contains(".linear.d")),
        "{routed:?}"
    );
    assert!(
        !routed.iter().any(|name| name.contains(".compat_tag.d")),
        "{routed:?}"
    );
    assert!(
        routed.iter().any(|name| name.contains(".main.d")),
        "main must refine to cover refined-to-compatibility calls: {routed:?}"
    );
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, b"mixed-linear-ok\n");
    assert!(run.stderr.is_empty(), "{run:?}");
}

#[test]
fn uncalled_sibling_locals_do_not_pollute_linear_scalar_type_demands() {
    let source = "fun f(): Int = 1";
    let (baseline, routed) = route(source);
    assert!(routed);
    let baseline = baseline.expect("baseline scalar source lowers");
    let expected = render_program(&baseline);
    for sibling in [
        "fun dead(): Unit { val text = \"unused\" }",
        "fun dead(): Unit { val wide: Long = 1 }",
    ] {
        let (program, routed) = route(&format!("{source}\n{sibling}"));
        assert!(routed);
        let program = program.expect("unused local cannot affect the reachable scalar body");
        assert_eq!(program.modules[0].functions.len(), 1);
        assert_eq_diagnostic!(
            expected,
            render_program(&program),
            "unused String/Long locals must not register runtime types in the reachable program"
        );
        crate::llvm::render_verified_program(&program).expect("unpolluted scalar LLVM verifies");
    }
}

#[test]
fn test_only_forced_per_family_control_is_preserved() {
    let source = "fun f(x: Int): Int = x + 1";
    let (result, routed) = crate::ssa::refine::with_per_family_lowering(|| route(source));
    assert!(
        !routed,
        "test-only override still selects the legacy control"
    );
    let program = result.expect("the scalar legacy control remains executable");
    crate::llvm::render_verified_program(&program).expect("forced control LLVM verifies");
}

#[test]
fn nested_primitive_range_view_consumption_routes_and_verifies_in_refine() {
    let source = r#"
    fun head_view(xs: List<Int>, n: Int): View<Int> from xs = rangeView(xs, 0, n)
    fun nested_slice(parent: View<Int>): View<Int> from parent = rangeView(parent, 0, 2)
    fun sum_view(v: View<Int>): Int {
        var total = 0
        for (x in v) { total = total + x }
        return total
    }
    fun main(): Int {
        val xs = listOf(10, 20, 30, 40, 50)
        borrow val a = rangeView(rangeView(xs, 1, 4), 0, 2)
        borrow val b = rangeView(head_view(xs, 4), 1, 3)
        var acc = sum_view(a) + sum_view(b)
        for (x in rangeView(rangeView(xs, 1, 5), 1, 3)) {
            acc = acc + x
        }
        acc = acc + sum_view(rangeView(rangeView(xs, 0, 4), 1, 3))
        borrow val c = nested_slice(a)
        acc = acc + sum_view(c)
        return acc
    }"#;
    let mut sources = SourceMap::new();
    let text = format!(
        "package p\n{source}\nfun native_entry(): Unit {{ if (main() == 270) {{ println(\"270\") }} else {{ println(\"wrong range value\") }} }}"
    );
    let (id, file) = parsed(&mut sources, "p/main.ko", &text);
    let inputs = [SourceUnitInput::new("root", "p/main.ko", id, &file)];
    let (name_environment, mut type_environment) = standard_environments();
    type_environment
        .authorize_range_source(&sources, id)
        .unwrap();
    type_environment
        .authorize_range_extension_source(&sources, id)
        .unwrap();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &type_environment);
    let entry = declaration(&names, "p", "main");
    let (res, routed) = observe_routing(|| {
        lower_scalar_unit_with_entry(
            &sources,
            &inputs,
            &names,
            &type_environment,
            &typed,
            &owned,
            entry,
        )
    });
    let (program, _) = res.expect("nested primitive rangeView must lower and verify");
    for name in [
        "koven.p.main.d",
        "koven.p.nested_slice.d",
        "koven.p.head_view.d",
    ] {
        assert!(
            routed.iter().any(|r| r.starts_with(name)),
            "{name} must route to refine: {routed:?}"
        );
    }
    let llvm = crate::llvm::render_verified_program(&program)
        .expect("verified LLVM for nested primitive rangeView");
    assert!(!llvm.is_empty());

    // Half-open slices: a=20+30, b=20+30, loop=30+40,
    // direct argument=20+30, c=20+30; total=270, not a truncated exit code.
    let native_entry = declaration(&names, "p", "native_entry");
    let (native_program, root) = lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &type_environment,
        &typed,
        &owned,
        native_entry,
    )
    .expect("the unchanged range computation reaches a value-checking entry");
    let native_llvm = crate::llvm::render_verified_program_with_entry(&native_program, root)
        .expect("native range result SSA and LLVM verify");
    let directory = crate::native_tests::TestDirectory::create();
    let ir = directory.join("program.ll");
    let executable = directory.join("program");
    std::fs::write(&ir, native_llvm).expect("write verified LLVM");
    let linked = std::process::Command::new(crate::test_support::clang())
        .arg(&ir)
        .arg("-o")
        .arg(&executable)
        .output()
        .expect("clang launches");
    assert!(linked.status.success(), "{linked:?}");
    let run = std::process::Command::new(&executable)
        .output()
        .expect("nested range executable launches");
    crate::native_tests::boxed_enum_tests::assert_success(&run, b"270\n");
}

#[test]
fn borrowed_map_alias_routes_without_local_map_operations() {
    // Keep the Map family trigger in readSize, not in f. The route helper
    // specifically checks the real caller f, never a sibling's route.
    assert_refines_map_route(
        "fun readSize(m: Map<String, Int>): Int = m.size\nfun f(m: Map<String, Int>): Int { borrow val alias = m; return readSize(alias) }",
    );
}

#[test]
fn reassigned_nullable_map_loop_routes_without_construction_or_size() {
    // A Boolean loop avoids an integer arithmetic trigger. The outer null
    // proof is invalidated by assigning null; verify the post-loop comparison
    // rather than triggering refine through a new Map or its size.
    let source = r#"fun f(own xs: MutableMap<String, Int>?, run: Boolean): Boolean {
            var cur: MutableMap<String, Int>? = xs
            var repeat = run
            if (cur != null) {
                while (repeat) {
                    cur = null
                    repeat = false
                }
            }
            return cur == null
        }"#;
    assert_refines_map_route(source);

    // Keep construction in the entry, not in f, so it cannot mask a
    // regression in the standalone routing assertion above.
    let source = format!(
        "{source}\n{}",
        r#"fun main(): Unit {
            if (f(mutableMapOf<String, Int>(), true)) { println("cleared") }
            else { println("stale non-null state") }
            if (!f(mutableMapOf<String, Int>(), false)) { println("preserved") }
            else { println("unexpected null") }
            if (f(null, true)) { println("absent") }
            else { println("unexpected map") }
        }"#
    );
    let run = crate::native_tests::emit_link_and_run("nullable_map_loop.ko", &source, "main");
    crate::native_tests::boxed_enum_tests::assert_success(&run, b"cleared\npreserved\nabsent\n");
}

#[test]
fn reassigned_nullable_map_loop_reads_size_after_fresh_null_check() {
    let source = r#"fun f(own xs: MutableMap<String, Int>?): Int {
            var cur: MutableMap<String, Int>? = xs
            if (cur != null) {
                var i = 0
                while (i < 1) {
                    cur = mutableMapOf<String, Int>()
                    i = i + 1
                }
            }
            return if (cur != null) cur.size else 0
        }"#;
    assert_refines_map_route(source);
}

fn assert_refines_map_route(source: &str) {
    let (res, routed) = route(source);
    let program = res.unwrap_or_else(|e| panic!("{source}: {e:?}"));
    assert!(routed, "expected refine routing for:\n{source}");
    crate::ssa::verify::verify_program(&program)
        .unwrap_or_else(|e| panic!("SSA verify failed for {source}: {e:?}"));
    crate::llvm::render_verified_program(&program)
        .unwrap_or_else(|e| panic!("verified LLVM failed for {source}: {e:?}"));
}

#[test]
fn default_map_operations_route_to_refine() {
    for source in [
        "fun f(): Int { val m = mapOf<String, Int>(); return m.size }",
        "fun f(): Boolean { val m = mutableMapOf<Int, Int>(); return m.contains(1) }",
        "fun f(): Int { var m = mutableMapOf<Int, Int>(); m[1] = 42; return m.size }",
    ] {
        let (res, routed) = route(source);
        assert!(routed, "expected refine routing for:\n{source}");
        let program = res.unwrap_or_else(|e| panic!("{source}: {e:?}"));
        crate::ssa::verify::verify_program(&program)
            .unwrap_or_else(|e| panic!("SSA verify failed for {source}: {e:?}"));
        let llvm = crate::llvm::render_verified_program(&program)
            .unwrap_or_else(|e| panic!("verified LLVM failed for {source}: {e:?}"));
        assert!(!llvm.is_empty());
    }
}

#[test]
fn default_rc_construction_and_container_size_route_to_refine() {
    for source in [
        "fun f(): Int { val r = Rc(7); return r.value }",
        "fun f(xs: List<Int>): Int = xs.size",
        "fun f(): Int { val xs = arrayOf(1, 2, 3); return xs.size }",
    ] {
        let (res, routed) = route(source);
        assert!(routed, "expected refine routing for:\n{source}");
        let program = res.unwrap_or_else(|e| panic!("{source}: {e:?}"));
        crate::ssa::verify::verify_program(&program)
            .unwrap_or_else(|e| panic!("SSA verify failed for {source}: {e:?}"));
        let llvm = crate::llvm::render_verified_program(&program)
            .unwrap_or_else(|e| panic!("verified LLVM failed for {source}: {e:?}"));
        assert!(!llvm.is_empty());
    }
}

const MIXED_NULLABLE_REPLACEMENT_SOURCE: &str = r#"
class Node {}
fun observe(value: Node): Unit { println("node") }
fun observeSize(own size: Int): Unit { if (size == 0) { println("map-empty") }; if (size == 2) { println("list-two") } }
fun f(own input: Node?, own replacement: Node?): Unit {
    val map = mapOf<String, Int>()
    val list = listOf(1, 2)
    val retained = Rc(7)
    val mapSize = map.size
    val listSize = list.size
    observeSize(mapSize)
    observeSize(listSize)
    var x = input
    when (x) {
        null -> {}
        else -> {
            x = replacement
            if (((x) != null)) { observe((x)) }
        }
    }
}
fun main(): Unit { f(Node(), Node()); f(Node(), null); f(null, Node()) }
"#;

#[test]
fn mixed_nullable_replacement_refines_with_map_rc_and_size() {
    let source = MIXED_NULLABLE_REPLACEMENT_SOURCE;
    let (result, routed) = super::routing::routes_from_entry(source, "main");
    let program = result.expect("ordinary mixed source lowers");
    let function = program.modules[0]
        .functions
        .iter()
        .find(|f| f.name.starts_with("koven.p.f.d"))
        .expect("the mixed caller is really emitted");
    assert!(routed.contains(&function.name), "{routed:?}");
    assert_mixed_container_operations(function);
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let output = crate::native_tests::emit_link_and_run("mixed-families.ko", source, "main");
    crate::native_tests::boxed_enum_tests::assert_success(
        &output,
        b"map-empty\nlist-two\nnode\nmap-empty\nlist-two\nmap-empty\nlist-two\n",
    );
}

fn assert_mixed_container_operations(function: &crate::ssa::model::Function) {
    use crate::ssa::model::Operation;

    let ops = &function.instructions;
    for (operation, matches) in [
        (
            "MapConstruct",
            (|op| matches!(op, Operation::MapConstruct { .. })) as fn(&Operation) -> bool,
        ),
        ("MapSize", |op| matches!(op, Operation::MapSize { .. })),
        ("ContainerLength", |op| {
            matches!(op, Operation::ContainerLength { .. })
        }),
        ("SharedAllocate", |op| {
            matches!(op, Operation::SharedAllocate { .. })
        }),
    ] {
        assert_eq!(
            ops.iter().filter(|i| matches(&i.operation)).count(),
            1,
            "the mixed function emits exactly one {operation}"
        );
    }
}

#[path = "scalar/constructor_overwrite.rs"]
mod constructor_overwrite;

#[test]
fn mixed_nullable_null_literal_overwrite_refines_with_map_rc_and_size() {
    let source = MIXED_NULLABLE_REPLACEMENT_SOURCE.replace("x = replacement", "x = null");
    assert_ne!(source, MIXED_NULLABLE_REPLACEMENT_SOURCE);
    let (result, routes) = super::routing::routes_from_entry(&source, "main");
    let program = result.expect("ordinary mixed source lowers");
    let function = program.modules[0]
        .functions
        .iter()
        .find(|f| f.name.starts_with("koven.p.f.d"))
        .unwrap();
    assert!(routes.contains(&function.name), "{routes:?}");
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let output = crate::native_tests::emit_link_and_run("mixed-null-literal.ko", &source, "main");
    crate::native_tests::boxed_enum_tests::assert_success(
        &output,
        b"map-empty\nlist-two\nmap-empty\nlist-two\nmap-empty\nlist-two\n",
    );
}

#[path = "scalar/read_then_clear.rs"]
mod read_then_clear;

#[test]
fn nullable_literal_overwrite_keeps_old_owner_drop_and_actual_null_edge() {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
        },
        ssa::model::Operation,
    };
    use lang_frontend::name_resolution::SymbolKind;
    let source = r#"
class Node {}
fun observe(value: Node): Unit { println("unexpected node") }
fun f(own input: Node?): Unit {
    var x = input
    when (x) {
        null -> { println("skip") }
        else -> {
            x = null
            if (x != null) { observe(x) }
            println("clear")
        }
    }
}
fun main(): Unit { f(Node()); f(null) }
"#;
    let (root, root_routes) = super::routing::routes_from_entry(source, "main");
    let unit = UnitSource::analyze("nullable-literal-overwrite.ko", source).unwrap();
    let (memory, memory_routes) =
        observe_routing(|| unit.lower_entry(unit.declaration("main", SymbolKind::Function)));
    let (memory, entry) = memory.unwrap();
    let root = root.unwrap();
    for (program, routes) in [(&root, root_routes), (&memory, memory_routes)] {
        let function = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(".f.d"))
            .unwrap();
        assert!(routes.contains(&function.name), "{routes:?}");
        assert_eq!(
            function
                .instructions
                .iter()
                .filter(|op| matches!(op.operation, Operation::NullableIsNull { .. }))
                .count(),
            1,
            "original subject is a presence test"
        );
        assert_eq!(
            function
                .instructions
                .iter()
                .filter(|op| matches!(op.operation, Operation::NullableNull { .. }))
                .count(),
            1,
            "the replacement instantiates its own null"
        );
        crate::ssa::verify::verify_program(program).unwrap();
        crate::llvm::render_verified_program(program).unwrap();
    }
    let llvm = crate::llvm::render_verified_program_with_entry(&memory, entry).unwrap();
    assert_success(
        &run_counted_allocations_in_order(&llvm, &[0]),
        b"clear\nskip\n",
    );

    // A payload read of the old subject before replacement is not a presence-only write.
    let payload_first = source.replace(
        "            x = null",
        "            observe(x)\n            x = null",
    );
    read_then_clear::check_read_then_clear_frontend_facts(&payload_first);
}

#[test]
fn nullable_rebinding_refines_with_or_without_container_families() {
    let input = MIXED_NULLABLE_REPLACEMENT_SOURCE;
    let start = input.find("    val map = ").unwrap();
    let replacement = input.find("    var x = input").unwrap();
    let closing = input.find("\n}\nfun main").unwrap();
    let variant = |prefix: &str, body: &str| {
        format!("{}{}{}{}", &input[..start], prefix, body, &input[closing..])
    };
    let branches = &input[replacement..closing];
    for (name, source, expected_route, expected_stdout) in [
        (
            "replacement without families",
            variant("", branches),
            true,
            b"node\n".as_slice(),
        ),
        (
            "families without nullable control",
            variant(&input[start..replacement], ""),
            true,
            b"map-empty\nlist-two\nmap-empty\nlist-two\nmap-empty\nlist-two\n".as_slice(),
        ),
    ] {
        let (result, routes) = super::routing::routes_from_entry(&source, "main");
        let program = result.unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let function = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.starts_with("koven.p.f.d"))
            .unwrap();
        assert_eq!(routes.contains(&function.name), expected_route, "{name}");
        crate::ssa::verify::verify_program(&program).unwrap();
        let output =
            crate::native_tests::emit_link_and_run("mixed-route-control.ko", &source, "main");
        crate::native_tests::boxed_enum_tests::assert_success(&output, expected_stdout);
    }
}

#[test]
fn nullable_subject_rebinding_keeps_replacement_and_fresh_guard_separate() {
    let source = r#"
class Node {}
fun observe(value: Node): Unit { println("node") }
fun f(own input: Node?, own replacement: Node?): Unit {
    var x = input
    when (x) {
        null -> {}
        else -> {
            x = replacement
            if (x != null) { observe(x) }
        }
    }
}
fun main(): Unit { f(Node(), Node()); f(Node(), null); f(null, Node()) }
"#;
    let guard = "            if (x != null) { observe(x) }";
    let inside_write =
        "    when (x) {\n        null -> {}\n        else -> {\n            x = replacement";
    let outside_write =
        "    x = replacement\n    when (x) {\n        null -> {}\n        else -> {";
    for (candidate, expected_refine) in [
        (source.replace(guard, ""), true),
        (source.to_owned(), true),
        (
            source
                .replace(inside_write, outside_write)
                .replace(guard, "            observe(x)"),
            true,
        ),
    ] {
        let (result, routes) = super::routing::routes_from_entry(&candidate, "main");
        let program = result.unwrap();
        let function = program.modules[0]
            .functions
            .iter()
            .find(|function| function.name.starts_with("koven.p.f.d"))
            .unwrap();
        assert_eq!(routes.contains(&function.name), expected_refine);
        crate::ssa::verify::verify_program(&program).unwrap();
    }
}

#[test]
fn nullable_subject_replacement_drops_old_and_new_owners_once_on_real_edges() {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
        },
        ssa::model::Operation,
    };
    use lang_frontend::name_resolution::SymbolKind;

    let source = r#"
class Node(val label: String) {}
fun observe(value: Node): Unit { println(value.label) }
fun f(own input: Node?, own replacement: Node?): Unit {
    var x = input
    when (x) {
        null -> {}
        else -> {
            x = replacement
            if (x != null) { observe(x) }
        }
    }
}
fun main(): Unit {
    f(Node("old-present"), Node("new-present"))
    f(Node("old-null-rhs"), null)
    f(null, Node("unused-rhs"))
}
"#;
    let (rooted, routes) = super::routing::routes_from_entry(source, "main");
    let unit = UnitSource::analyze("nullable-replace-owners.ko", source).unwrap();
    let (memory, memory_routes) =
        observe_routing(|| unit.lower_entry(unit.declaration("main", SymbolKind::Function)));
    for (program, routes) in [
        (rooted.unwrap(), routes),
        (memory.unwrap().0, memory_routes),
    ] {
        let function = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(".f.d"))
            .unwrap();
        assert!(routes.contains(&function.name), "{routes:?}");
        assert_eq!(
            function
                .instructions
                .iter()
                .filter(|i| matches!(i.operation, Operation::NullableIsNull { .. }))
                .count(),
            1,
            "only the original subject uses a pure presence test; the new payload needs its own proof"
        );
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
    }
    let (program, entry) = unit
        .lower_entry(unit.declaration("main", SymbolKind::Function))
        .unwrap();
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let output = run_counted_allocations_in_order(&llvm, &[0, 1, 2, 3]);
    assert_success(&output, b"new-present\n");
}

mod owned_generic;

mod bare_loop;

mod local_compound;

mod owned_string_return;

mod string_concat_return;

mod string_borrow_binary;

#[test]
fn ordinary_borrowed_class_scalar_field_uses_the_entry_loan_without_an_anchor() {
    use crate::ssa::model::{EntityId, Operation};

    for body in ["{ val anchor: Int? = null; return tag.n }", "= tag.n"] {
        let source = format!("class Tag(val n: Int)\nfun f(tag: Tag): Int {body}");
        let (result, routed) = super::route(&source);
        let program = result.expect("ordinary Unit field read lowers");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        assert!(routed, "borrowed scalar field should refine: {source}");
        let function = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(".f.d"))
            .unwrap();
        let [EntityId::Loan(input)] = function
            .block(function.entry_block().unwrap())
            .unwrap()
            .parameters
            .as_slice()
        else {
            panic!("original borrowed parameter")
        };
        let operations: Vec<_> = function
            .instructions
            .iter()
            .filter_map(|instruction| match instruction.operation {
                Operation::HeapFieldRead { receiver, field } => Some((receiver, field)),
                Operation::BorrowBegin { .. }
                | Operation::BorrowEnd { .. }
                | Operation::Drop { .. } => panic!("local lifetime action on borrowed parameter"),
                _ => None,
            })
            .collect();
        assert_eq!(operations, [(*input, 0)]);
    }
}

#[test]
fn empty_owned_packet_sink_refines_and_drops_the_entry_owner_once() {
    use crate::ssa::model::{EntityId, Operation};

    for body in ["{ val anchor: Int? = null }", "{}"] {
        let source =
            format!("class Packet(val text: String)\nfun f(own item: Packet): Unit {body}");
        let (result, routed) = super::route(&source);
        let program = result.expect("ordinary Unit empty sink lowers");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        assert!(routed, "actual owned sink should refine: {source}");
        let f = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(".f.d"))
            .unwrap();
        let block = f.block(f.entry_block().unwrap()).unwrap();
        let [EntityId::Value(owner)] = block.parameters.as_slice() else {
            panic!("one original owner")
        };
        let drops: Vec<_> = f
            .instructions
            .iter()
            .filter(|i| matches!(i.operation, Operation::Drop { .. }))
            .collect();
        let [drop] = drops.as_slice() else {
            panic!("one actual Drop")
        };
        assert_eq!(drop.operation, Operation::Drop { owner: *owner });
        assert_eq!(
            drop.block, block.id,
            "the frontend entry obligation is applied at entry"
        );
    }
}
