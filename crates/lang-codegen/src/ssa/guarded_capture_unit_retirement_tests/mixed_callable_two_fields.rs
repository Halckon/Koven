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
    exercise_selected_thin_provider("", true);
}

#[test]
fn selected_thin_jumps_release_their_actual_provider_before_native_child() {
    let results = ["continue", "break"]
        .map(|jump| std::panic::catch_unwind(|| exercise_selected_thin_provider(jump, true)));
    assert!(
        results.iter().all(Result::is_ok),
        "see the actual per-jump gate above"
    );
}

#[test]
fn exact_standalone_jumps_transport_the_selected_thin_field_to_the_terminal_child() {
    for jump in ["continue", "break"] {
        exercise_selected_thin_provider(jump, false);
    }
}

fn exercise_selected_thin_provider(jump: &str, native: bool) {
    const SOURCE: &str = r#"fun run(flag: Boolean) {
val base: move () -> Unit = if (flag) (move { println("left") }) else (move { println("right") })
val outer: move () -> Unit = move { val f = { base() }
for (_ in listOf(1)) {}
val used = f() }
val used = outer() }
fun entry(): Unit { run(true); run(false) }
"#;
    let list = if native {
        "listOf(1, 2, 3)"
    } else {
        "listOf(1)"
    };
    let text = SOURCE.replace(
        "for (_ in listOf(1)) {}",
        &format!("for (_ in {list}) {{ {jump} }}"),
    );
    let source = if jump.is_empty() {
        SOURCE
    } else {
        text.as_str()
    };
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("selected-idle.ko", source)
        } else {
            UnitSource::analyze("selected-idle.ko", source)
        }
        .expect("lawful readonly sibling");
        unit.assert_frontend_clean();
        if !jump.is_empty() {
            use lang_frontend::ownership_checking::UnitIterationExitKind as Exit;
            let [plan] = unit.ownership().iterations() else {
                panic!("{jump}: actual sole provider plan");
            };
            assert!(plan.exits().iter().any(|edge| {
                matches!(
                    (jump, edge.kind()),
                    ("continue", Exit::Continue(_)) | ("break", Exit::Break(_))
                )
            }));
            eprintln!(
                "{jump} rooted={rooted}: actual provider exits {:?}",
                plan.exits()
            );
        }
        let (program, entry) = unit
            .lower_entry(unit.declaration("entry", SymbolKind::Function))
            .unwrap_or_else(|error| panic!("{jump}/{rooted}: {error:?}"));
        if !jump.is_empty() {
            let extra = source.replace(
                &format!("{{ {jump} }}"),
                &format!(r#"{{ println("extra"); {jump} }}"#),
            );
            let near = if rooted {
                UnitSource::analyze_rooted("selected-jump-extra.ko", &extra)
            } else {
                UnitSource::analyze("selected-jump-extra.ko", &extra)
            }
            .expect("extra statement is legal syntax and ownership");
            assert_eq!(
                near.lower_entry(near.declaration("entry", SymbolKind::Function))
                    .err()
                    .expect("a jump with other work must not use the exact route")
                    .kind,
                crate::ssa::lowering_support::LoweringErrorKind::UnsupportedNode,
            );
        }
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
        if !jump.is_empty() {
            use crate::ssa::model::Origin;
            let headers: Vec<_> = outer
                .blocks
                .iter()
                .filter(|block| {
                    matches!(
                        block.terminator.as_ref().map(|t| &t.kind),
                        Some(TerminatorKind::Conditional { .. })
                    )
                })
                .collect();
            let [header] = headers.as_slice() else {
                panic!("{jump}: actual provider header");
            };
            let (jump_block, target) = outer
                .blocks
                .iter()
                .find_map(|block| {
                    let term = block.terminator.as_ref()?;
                    let (TerminatorKind::Branch(edge), Origin::Source(span)) =
                        (&term.kind, &term.origin)
                    else {
                        return None;
                    };
                    (unit.sources().slice(*span) == Ok(jump)).then_some((block, edge.target))
                })
                .expect("the genuine source jump edge");
            let provider = outer
                .instructions
                .iter()
                .find_map(|i| match i.operation {
                    Operation::ContainerLength { owner } => Some(owner),
                    _ => None,
                })
                .unwrap();
            let EntityId::Loan(_) = provider else {
                panic!("actual provider loan");
            };
            let provider_place = outer
                .instructions
                .iter()
                .find_map(|i| match i.operation {
                    Operation::BorrowBegin { place, .. } if i.results == [provider] => Some(place),
                    _ => None,
                })
                .expect("originating borrow of the actual temporary List");
            let provider_root = outer
                .instructions
                .iter()
                .find_map(|i| match i.operation {
                    Operation::RootPlace { owner }
                        if i.results == [EntityId::Place(provider_place)] =>
                    {
                        Some(EntityId::Value(owner))
                    }
                    _ => None,
                })
                .expect("original physical temporary owner");
            let release_order = |block: &crate::ssa::model::Block| {
                let mut ends = Vec::new();
                let mut drops = Vec::new();
                for (index, id) in block.instructions.iter().enumerate() {
                    match outer.instruction(*id).unwrap().operation {
                        Operation::BorrowEnd { loan }
                            if follows(outer, EntityId::Loan(loan), provider) =>
                        {
                            ends.push(index)
                        }
                        Operation::Drop { owner }
                            if follows(outer, EntityId::Value(owner), provider_root) =>
                        {
                            drops.push(index)
                        }
                        _ => {}
                    }
                }
                match (ends.as_slice(), drops.as_slice()) {
                    ([], []) => false,
                    ([end], [drop]) if end < drop => true,
                    _ => panic!(
                        "physical provider loan and temporary retirement must be paired and ordered"
                    ),
                }
            };
            let TerminatorKind::Conditional { when_false, .. } =
                &header.terminator.as_ref().unwrap().kind
            else {
                unreachable!();
            };
            assert!(
                release_order(outer.block(when_false.target).unwrap()),
                "separate exhaustion must retire exactly its own temporary provider"
            );
            let operations: Vec<_> = jump_block
                .instructions
                .iter()
                .map(|id| outer.instruction(*id).unwrap())
                .collect();
            let element_place = operations
                .iter()
                .find_map(|i| match i.operation {
                    Operation::ContainerElementPlace { owner, .. }
                        if follows(outer, owner, provider) =>
                    {
                        Some(i.results[0])
                    }
                    _ => None,
                })
                .expect("current actual provider element");
            let element = operations
                .iter()
                .find_map(|i| match i.operation {
                    Operation::BorrowBegin { place, .. }
                        if EntityId::Place(place) == element_place =>
                    {
                        Some(i.results[0])
                    }
                    _ => None,
                })
                .expect("current element loan");
            let ending = |expected| {
                operations.iter().position(|i| {
                    matches!(i.operation, Operation::BorrowEnd { loan }
                if follows(outer, EntityId::Loan(loan), expected))
                })
            };
            let end_element = ending(element).expect("either jump ends its actual element loan");
            let end_provider = ending(provider);
            if jump == "continue" {
                assert_eq!(target, header.id);
                assert!(!release_order(jump_block));
                assert!(
                    end_provider.is_none(),
                    "Continue keeps the provider, not just its value type"
                );
            } else {
                assert_ne!(target, header.id);
                assert!(release_order(jump_block));
                assert!(end_provider.is_some_and(|end| end_element < end));
                let mut cursor = target;
                let mut seen = std::collections::BTreeSet::new();
                loop {
                    assert!(seen.insert(cursor) && cursor != header.id);
                    let b = outer.block(cursor).unwrap();
                    if b.instructions.iter().any(|id| {
                        matches!(
                            outer.instruction(*id).unwrap().operation,
                            Operation::CallableInvoke { .. }
                        )
                    }) {
                        break;
                    }
                    let TerminatorKind::Branch(edge) = &b.terminator.as_ref().unwrap().kind else {
                        panic!("Break should reach the original terminal child");
                    };
                    cursor = edge.target;
                }
            }
        }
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
        if !native {
            continue;
        }
        let directory = crate::native_tests::TestDirectory::create();
        let input = directory.join("selected-thin-idle.ll");
        let output = directory.join("selected-thin-idle");
        let mut command = std::process::Command::new(crate::test_support::ir_clang());
        command.arg(&input);
        if jump.is_empty() {
            std::fs::write(&input, ir).unwrap();
        } else {
            use std::io::Write;
            let counter = directory.join("selected-thin-jump-counter.c");
            crate::native_tests::boxed_enum_tests::write_counted_allocations(
                &crate::test_support::hook_writes(&ir, "counted_write"),
                2,
                Some(&[0, 1]),
                &input,
                &counter,
            );
            std::fs::OpenOptions::new()
                .append(true)
                .open(&counter)
                .unwrap()
                .write_all(
                    br#"
#include <unistd.h>
#include <string.h>
static int observed;
ssize_t counted_write(int fd, const void *bytes, size_t size) {
    if (fd == STDOUT_FILENO &&
        ((size == 4 && !memcmp(bytes, "left", size)) ||
         (size == 5 && !memcmp(bytes, "right", size)))) {
        assert(allocations == observed + 1);
        assert(releases == observed + 1);
        assert(!live[observed]);
        ++observed;
    }
    return write(fd, bytes, size);
}
__attribute__((destructor)) static void verify_selected_calls(void) {
    assert(observed == 2);
}
"#,
                )
                .unwrap();
            command.arg(&counter);
        }
        let linked = command.arg("-o").arg(&output).output().unwrap();
        assert!(linked.status.success(), "{linked:?}");
        crate::native_tests::boxed_enum_tests::assert_success(
            &std::process::Command::new(output).output().unwrap(),
            b"left\nright\n",
        );
    }
}

fn follows(function: &crate::ssa::model::Function, actual: EntityId, expected: EntityId) -> bool {
    use crate::ssa::model::Edge;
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

#[test]
fn exact_thin_factory_choice_retains_selected_pointer_through_idle_provider() {
    use crate::ssa::model::{EntityType, SsaTypeKind};
    const SOURCE: &str = r#"fun make(): move () -> Unit = move {}
fun run(flag: Boolean) {
val base: move () -> Unit = if (flag) (move {}) else (make())
val outer: move () -> Unit = move { val f = { base() }
for (_ in listOf(1)) {}
val used = f() }
val used = outer() }"#;
    for rooted in [false, true] {
        let analyze = |source| {
            if rooted {
                UnitSource::analyze_rooted("thin-factory-idle.ko", source)
            } else {
                UnitSource::analyze("thin-factory-idle.ko", source)
            }
        };
        let unit = analyze(SOURCE).unwrap();
        unit.assert_frontend_clean();
        let (program, entry) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .unwrap_or_else(|error| {
                panic!(
                    "{rooted}: {error:?} at {:?}",
                    error.span.map(|span| unit.sources().slice(span))
                )
            });
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let run = module.function(entry).unwrap();
        let forks = run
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
            .collect::<Vec<_>>();
        let [(condition, yes, no)] = forks.as_slice() else {
            panic!("only the original selector");
        };
        let [flag] = run.blocks[0].parameters.as_slice() else {
            panic!("actual flag");
        };
        assert!(
            EntityId::Value(*condition) == *flag
                || run.instructions.iter().any(|inst| matches!(
            inst.operation, Operation::Read { source: crate::ssa::model::PlaceAccess::Loan(loan) }
                if *flag == EntityId::Loan(loan) && inst.results == [EntityId::Value(*condition)]))
        );
        let form = run
            .instructions
            .iter()
            .find(|inst| matches!(inst.operation, Operation::ClosureConstruct { .. }))
            .unwrap();
        let Operation::ClosureConstruct {
            thunk, captures, ..
        } = &form.operation
        else {
            unreachable!()
        };
        let [ClosureCaptureOperand::Owned(pointer)] = captures.as_slice() else {
            panic!("only selected pointer, no flag capture");
        };
        let EntityType::Value(pointer_ty) = run.entity(EntityId::Value(*pointer)).unwrap().ty
        else {
            unreachable!()
        };
        assert!(matches!(
            module.type_kind(pointer_ty),
            Some(SsaTypeKind::FunctionPointer { .. })
        ));
        for (mut edge, factory_arm) in [(*yes, false), (*no, true)] {
            let mut path = Vec::new();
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
                    panic!("no further dispatch before parent");
                };
                edge = next;
            }
            let mut sent = EntityId::Value(*pointer);
            let producer = path
                .into_iter()
                .rev()
                .find_map(|edge| {
                    let block = run.block(edge.target).unwrap();
                    for &id in block.instructions.iter().rev() {
                        if id == form.id {
                            continue;
                        }
                        let op = run.instruction(id).unwrap();
                        if op.results.as_slice() == [sent] {
                            return Some(op);
                        }
                    }
                    if let Some(col) = block.parameters.iter().position(|p| *p == sent) {
                        sent = edge.arguments[col];
                    }
                    None
                })
                .expect("real selected branch value");
            assert_eq!(
                run.entity(producer.results[0]).unwrap().ty,
                EntityType::Value(pointer_ty)
            );
            if factory_arm {
                let Operation::DirectCall { callee, .. } = producer.operation else {
                    panic!("real factory call, not substitute address");
                };
                assert_eq!(unit.sources().slice(producer.origin.span()), Ok("make()"));
                let make = module.function(callee).unwrap();
                let actual = make
                    .instructions
                    .iter()
                    .find(|op| matches!(op.operation, Operation::FunctionAddress { .. }))
                    .unwrap();
                assert_eq!(
                    actual.origin.span().start(),
                    SOURCE.find("move {}").unwrap()
                );
                let [EntityId::Value(returned)] = actual.results.as_slice() else {
                    panic!("one physical pointer");
                };
                assert!(make.blocks.iter().any(
                    |block| matches!(block.terminator.as_ref().map(|term| &term.kind),
                    Some(TerminatorKind::Return { values }) if values.as_slice() == [*returned])
                ));
            } else {
                let Operation::FunctionAddress { .. } = producer.operation else {
                    panic!("literal supplies its own thin address");
                };
                assert_eq!(
                    producer.origin.span().start(),
                    SOURCE.rfind("move {}").unwrap()
                );
            }
        }
        assert_field_provider_lifetime(module.function(*thunk).unwrap(), 1);
        let thick = SOURCE.replace(
            "fun make(): move () -> Unit = move {}",
            "fun make(): move () -> Unit { val xs = listOf(1)
return move { val read = xs[0] } }",
        );
        let thick = analyze(&thick).expect("well-typed capturing factory near-control");
        thick.assert_frontend_clean();
        assert_eq!(
            thick
                .lower_entry(thick.declaration("run", SymbolKind::Function))
                .err()
                .expect("capturing result does not have pointer authority")
                .kind,
            crate::ssa::lowering_support::LoweringErrorKind::UnsupportedNode
        );
    }
}
