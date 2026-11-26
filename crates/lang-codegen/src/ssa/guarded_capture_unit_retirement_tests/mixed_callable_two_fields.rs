//! Source-level identity and lifetime of two separate readonly callable fields.
use super::{ClosureCaptureOperand, EntityId, Operation, SymbolKind, TerminatorKind, UnitSource};

#[test]
fn readonly_two_thin_parent_loans_survive_provider_until_native_child_drop() {
    exercise_idle_provider(&["a", "b"], true);
}

#[test]
fn readonly_single_thin_parent_slot_survives_the_same_provider() {
    exercise_idle_provider(&["a"], true);
    exercise_idle_provider(&["a", "b"], false);
}

fn exercise_idle_provider(fields_expected: &[&str], native: bool) {
    const SOURCE: &str = r#"
fun run() {
    val a: move () -> Unit = move { println("a") }
    val b: move () -> Unit = move { println("b") }
    val outer: move () -> Unit = move {
        val f = { println("f"); val x = a(); val y = b() }
        for (_ in listOf(1)) {}
        val used = f()
    }
    val used = outer()
}
fun entry(): Unit { run(); run() }
"#;
    let single = SOURCE
        .replace(
            concat!(
                r#"    val b: move () -> Unit = move { println("b") }"#,
                "\n"
            ),
            "",
        )
        .replace("; val y = b()", "");
    let source = if fields_expected.len() == 1 {
        single.as_str()
    } else {
        SOURCE
    };
    let mut failures = Vec::new();
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("two-thin-fields.ko", source)
        } else {
            UnitSource::analyze("two-thin-fields.ko", source)
        };
        let unit = match unit {
            Ok(unit) => unit,
            Err(rejection) => {
                failures.push(format!("{rooted}: frontend {rejection:?}"));
                continue;
            }
        };
        unit.assert_frontend_clean();
        let ownership = unit.ownership();
        let captures = ownership.captures();
        assert_eq!(captures.len(), fields_expected.len() * 2);
        let mut fields = Vec::new();
        for &name in fields_expected {
            let matching: Vec<_> = captures
                .iter()
                .filter(|capture| unit.sources().slice(capture.reference_span()) == Ok(name))
                .collect();
            let [parent, child] = matching.as_slice() else {
                panic!("exact parent and child capture for {name}");
            };
            assert_eq!(parent.mode(), super::super::ClosureCaptureMode::Owned);
            assert_eq!(parent.effect(), super::super::ClosureCaptureEffect::Move);
            assert_eq!(child.mode(), super::super::ClosureCaptureMode::Shared);
            assert_eq!(child.effect(), super::super::ClosureCaptureEffect::Borrow);
            assert_eq!(parent.source(), child.source());
            assert_eq!(parent.ty(), child.ty());
            assert_ne!(parent.lambda(), child.lambda());
            fields.push((parent.lambda(), child.lambda(), parent.source()));
        }
        if let [first, second] = fields.as_slice() {
            assert_eq!(first.0, second.0);
            assert_eq!(first.1, second.1);
            assert_ne!(first.2, second.2);
        }
        let lowered = unit.lower_entry(unit.declaration("entry", SymbolKind::Function));
        let thick = source
            .replace("fun run() {", "fun run() { val captured = 7;")
            .replacen(
                r#"move { println("a") }"#,
                r#"move { val used = captured; println("a") }"#,
                1,
            );
        let negative = if rooted {
            UnitSource::analyze_rooted("two-thin-fields-negative.ko", &thick)
        } else {
            UnitSource::analyze("two-thin-fields-negative.ko", &thick)
        }
        .expect("actual thick producer is legal in the checker");
        assert!(negative.ownership().captures().len() > captures.len());
        assert_eq!(
            negative
                .lower_entry(negative.declaration("entry", SymbolKind::Function))
                .err()
                .expect("a real thick value cannot satisfy its enclosing field proof")
                .kind,
            crate::ssa::lowering_support::LoweringErrorKind::UnsupportedNode
        );
        match lowered {
            Ok((program, entry)) => {
                let module = program.module(entry.module()).unwrap();
                let run = module
                    .function(entry)
                    .unwrap()
                    .instructions
                    .iter()
                    .find_map(|inst| match inst.operation {
                        Operation::DirectCall { callee, .. } => module.function(callee),
                        _ => None,
                    })
                    .unwrap();
                let (outer, captures) = run
                    .instructions
                    .iter()
                    .find_map(|inst| match &inst.operation {
                        Operation::ClosureConstruct {
                            thunk, captures, ..
                        } => Some((module.function(*thunk).unwrap(), captures)),
                        _ => None,
                    })
                    .unwrap();
                assert_eq!(captures.len(), fields_expected.len());
                let mut actual_functions = std::collections::BTreeSet::new();
                for (capture, name) in captures.iter().zip(fields_expected) {
                    let ClosureCaptureOperand::Owned(pointer) = capture else {
                        panic!("real owned thin parent field");
                    };
                    let target = run
                        .instructions
                        .iter()
                        .find_map(|inst| match inst.operation {
                            Operation::FunctionAddress { target }
                                if inst.results == [EntityId::Value(*pointer)] =>
                            {
                                Some(target)
                            }
                            _ => None,
                        })
                        .expect(
                            "physical original leaf value forms the corresponding parent field",
                        );
                    assert!(actual_functions.insert(target));
                    let crate::ssa::model::Origin::Source(span) =
                        module.function(target).unwrap().origin
                    else {
                        panic!("original named source leaf, not a synthetic thunk");
                    };
                    assert!(
                        unit.sources()
                            .slice(span)
                            .unwrap()
                            .contains(&format!(r#"println("{name}")"#))
                    );
                }
                assert_field_provider_lifetime(outer, fields_expected.len());
                let child = outer
                    .instructions
                    .iter()
                    .find_map(|inst| match inst.operation {
                        Operation::ClosureConstruct { thunk, .. } => module.function(thunk),
                        _ => None,
                    })
                    .unwrap();
                for (index, name) in fields_expected.iter().copied().enumerate() {
                    let invoked = child
                        .instructions
                        .iter()
                        .find_map(|inst| match (&inst.operation, &inst.origin) {
                            (
                                Operation::CallableInvokeView { view, .. },
                                crate::ssa::model::Origin::Source(span),
                            ) if unit.sources().slice(*span)
                                == Ok(if name == "a" { "a()" } else { "b()" }) =>
                            {
                                Some(*view)
                            }
                            _ => None,
                        })
                        .unwrap();
                    let def = |loan| {
                        child
                            .instructions
                            .iter()
                            .find(|inst| inst.results == [EntityId::Loan(loan)])
                            .unwrap()
                    };
                    let Operation::CallableViewOf { source } = def(invoked).operation else {
                        panic!("real view");
                    };
                    let Operation::SharedReferenceFollow { source } = def(source).operation else {
                        panic!("actual captured field");
                    };
                    assert!(
                        matches!(def(source).operation, Operation::SharedFieldLoan { field, .. } if field == index)
                    );
                }
                eprintln!(
                    "{rooted}: verified distinct callable invocations through child field 0 and 1"
                );

                crate::ssa::verify::verify_program(&program).unwrap();
                let ir = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
                if !native {
                    continue;
                }
                let directory = crate::native_tests::TestDirectory::create();
                let input = directory.join("two-parent-loans.ll");
                let output = directory.join("two-parent-loans");
                std::fs::write(&input, ir).unwrap();
                let linked = std::process::Command::new(crate::test_support::ir_clang())
                    .arg(input)
                    .arg("-o")
                    .arg(&output)
                    .output()
                    .unwrap();
                assert!(linked.status.success(), "{linked:?}");
                crate::native_tests::boxed_enum_tests::assert_success(
                    &std::process::Command::new(output).output().unwrap(),
                    if fields_expected.len() == 1 {
                        b"f\na\nf\na\n"
                    } else {
                        b"f\na\nb\nf\na\nb\n"
                    },
                );
            }
            Err(error) => failures.push(format!(
                "{rooted}: {:?} {:?} {:?}",
                error.kind,
                error.span,
                error.span.map(|span| unit.sources().slice(span))
            )),
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

fn assert_field_provider_lifetime(outer: &crate::ssa::model::Function, width: usize) {
    use crate::ssa::model::{Edge, Function};
    fn follows(function: &Function, actual: EntityId, expected: EntityId) -> bool {
        let mut todo = vec![actual];
        let mut visited = std::collections::BTreeSet::new();
        let mut found = false;
        while let Some(id) = todo.pop() {
            if id == expected {
                found = true;
                continue;
            }
            if !visited.insert(id) {
                continue;
            }
            let Some((target, index)) = function.blocks.iter().find_map(|b| {
                b.parameters
                    .iter()
                    .position(|param| *param == id)
                    .map(|i| (b.id, i))
            }) else {
                return false;
            };
            let mut incoming = 0;
            for b in &function.blocks {
                let edges: [Option<&Edge>; 2] = match b.terminator.as_ref().map(|t| &t.kind) {
                    Some(TerminatorKind::Branch(edge)) => [Some(edge), None],
                    Some(TerminatorKind::Conditional {
                        when_true,
                        when_false,
                        ..
                    }) => [Some(when_true), Some(when_false)],
                    _ => [None, None],
                };
                for edge in edges
                    .into_iter()
                    .flatten()
                    .filter(|edge| edge.target == target)
                {
                    incoming += 1;
                    todo.push(edge.arguments[index]);
                }
            }
            if incoming == 0 {
                return false;
            }
        }
        found
    }
    let unique = |select: &dyn Fn(&crate::ssa::model::Instruction) -> bool| {
        let matches: Vec<_> = outer.instructions.iter().filter(|i| select(i)).collect();
        let [inst] = matches.as_slice() else {
            panic!("unique requested instruction, found {matches:?}");
        };
        *inst
    };
    let make = unique(&|i| matches!(i.operation, Operation::ClosureConstruct { .. }));
    let Operation::ClosureConstruct { captures, .. } = &make.operation else {
        unreachable!();
    };
    assert_eq!(captures.len(), width);
    let loans = captures
        .iter()
        .map(|capture| match capture {
            ClosureCaptureOperand::Shared(loan) => *loan,
            _ => panic!("only shared child captures"),
        })
        .collect::<Vec<_>>();
    if let [a, b] = loans.as_slice() {
        assert_ne!(a, b);
    }
    let child = make.results[0];
    let start = unique(&|i| matches!(i.operation, Operation::ContainerLength { .. }));
    let call = unique(&|i| {
        matches!(i.operation, Operation::CallableInvoke { callable, .. }
        if follows(outer, EntityId::Value(callable), child))
    });
    let drop = unique(&|i| {
        matches!(i.operation, Operation::Drop { owner }
        if follows(outer, EntityId::Value(owner), child))
    });
    assert!(
        make.id.index() < start.id.index()
            && start.id.index() < call.id.index()
            && call.id.index() < drop.id.index()
    );
    let parent = |field| {
        unique(&|i| {
            matches!(i.operation, Operation::SharedFieldLoan { base, field: index }
        if index == field && outer.blocks[0].parameters == [EntityId::Loan(base)])
        })
    };
    let fields = (0..width).map(parent).collect::<Vec<_>>();
    for (index, loan) in loans.into_iter().enumerate() {
        let parent = fields[index];
        let reborrow = unique(&|i| i.results == [EntityId::Loan(loan)]);
        let Operation::SharedReborrow { source } = reborrow.operation else {
            panic!("actual child reborrow");
        };
        assert_eq!(parent.results, [EntityId::Loan(source)]);
        assert!(parent.id.index() < reborrow.id.index() && reborrow.id.index() < make.id.index());
        let end = unique(&|i| {
            matches!(i.operation, Operation::BorrowEnd { loan }
            if follows(outer, EntityId::Loan(loan), EntityId::Loan(source)))
        });
        if width == 2 {
            assert!(!matches!(end.operation, Operation::BorrowEnd { loan }
                if follows(outer, EntityId::Loan(loan), fields[1 - index].results[0])));
        }
        assert_eq!(end.block, drop.block);
        assert!(drop.id.index() < end.id.index());
    }
}

#[test]
fn selected_thin_idle_provider_calls_the_original_choice_natively() {
    const SOURCE: &str = r#"fun run(flag: Boolean) {
val base: move () -> Unit = if (flag) (move { println("left") }) else (move { println("right") })
val outer: move () -> Unit = move { val f = { base() }
for (_ in listOf(1)) {}
val used = f() }
val used = outer() }
fun entry(): Unit { run(true); run(false) }
"#;
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("selected-idle.ko", SOURCE)
        } else {
            UnitSource::analyze("selected-idle.ko", SOURCE)
        }
        .expect("lawful readonly sibling");
        unit.assert_frontend_clean();
        let (program, entry) = unit
            .lower_entry(unit.declaration("entry", SymbolKind::Function))
            .unwrap();
        crate::ssa::verify::verify_program(&program).unwrap();
        let ir = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        let module = program.module(entry.module()).unwrap();
        let run = module
            .function(entry)
            .unwrap()
            .instructions
            .iter()
            .find_map(|inst| match inst.operation {
                Operation::DirectCall { callee, .. } => module.function(callee),
                _ => None,
            })
            .unwrap();
        let forks: Vec<_> = run
            .blocks
            .iter()
            .filter_map(|block| match &block.terminator.as_ref()?.kind {
                TerminatorKind::Conditional {
                    condition,
                    when_true,
                    when_false,
                } => Some((*condition, when_true, when_false)),
                _ => None,
            })
            .collect();
        let [(condition, yes, no)] = forks.as_slice() else {
            panic!("one original conditional");
        };
        let [flag] = run.blocks[0].parameters.as_slice() else {
            panic!("original flag");
        };
        assert!(EntityId::Value(*condition) == *flag || run.instructions.iter().any(|inst| matches!(
            inst.operation, Operation::Read { source: crate::ssa::model::PlaceAccess::Loan(loan) }
            if *flag == EntityId::Loan(loan) && inst.results == [EntityId::Value(*condition)]
        )));
        let form = run
            .instructions
            .iter()
            .find(|inst| matches!(inst.operation, Operation::ClosureConstruct { .. }))
            .unwrap();
        let Operation::ClosureConstruct {
            thunk, captures, ..
        } = &form.operation
        else {
            unreachable!();
        };
        let [ClosureCaptureOperand::Owned(pointer)] = captures.as_slice() else {
            panic!("same one parent field, no flag capture");
        };
        for (start, expected) in [(*yes, "left"), (*no, "right")] {
            let mut path = Vec::new();
            let mut edge = start;
            loop {
                assert!(
                    !path
                        .iter()
                        .any(|prior: &&crate::ssa::model::Edge| prior.target == edge.target)
                );
                path.push(edge);
                let block = run.block(edge.target).unwrap();
                if block.instructions.contains(&form.id) {
                    break;
                }
                let TerminatorKind::Branch(next) = &block.terminator.as_ref().unwrap().kind else {
                    panic!("no additional dispatch in the formation path");
                };
                edge = next;
            }
            let mut original = EntityId::Value(*pointer);
            let target = path
                .into_iter()
                .rev()
                .find_map(|edge| {
                    let block = run.block(edge.target).unwrap();
                    for id in &block.instructions {
                        let inst = run.instruction(*id).unwrap();
                        if let Operation::FunctionAddress { target } = inst.operation
                            && inst.results == [original]
                        {
                            return Some(target);
                        }
                    }
                    if let Some(index) = block.parameters.iter().position(|p| *p == original) {
                        original = edge.arguments[index];
                    }
                    None
                })
                .expect("account for the genuine branch value that fills the parent field");
            let crate::ssa::model::Origin::Source(span) = module.function(target).unwrap().origin
            else {
                panic!("real source leaf");
            };
            assert!(
                unit.sources()
                    .slice(span)
                    .unwrap()
                    .contains(&format!(r#"println("{expected}")"#))
            );
        }
        let outer = module.function(*thunk).unwrap();
        assert_field_provider_lifetime(outer, 1);
        let child = outer
            .instructions
            .iter()
            .find_map(|inst| match inst.operation {
                Operation::ClosureConstruct { thunk, .. } => module.function(thunk),
                _ => None,
            })
            .unwrap();
        assert_eq!(child.blocks[0].parameters.len(), 1);
        assert!(!child.blocks.iter().any(|block| {
            block
                .terminator
                .as_ref()
                .is_some_and(|t| matches!(t.kind, TerminatorKind::Conditional { .. }))
        }));
        assert!(
            child
                .instructions
                .iter()
                .any(|i| matches!(i.operation, Operation::CallableInvokeView { .. }))
        );
        let directory = crate::native_tests::TestDirectory::create();
        let input = directory.join("selected-thin-idle.ll");
        let output = directory.join("selected-thin-idle");
        std::fs::write(&input, ir).unwrap();
        let linked = std::process::Command::new(crate::test_support::ir_clang())
            .arg(input)
            .arg("-o")
            .arg(&output)
            .output()
            .unwrap();
        assert!(linked.status.success(), "{linked:?}");
        crate::native_tests::boxed_enum_tests::assert_success(
            &std::process::Command::new(output).output().unwrap(),
            b"left\nright\n",
        );
    }
}
