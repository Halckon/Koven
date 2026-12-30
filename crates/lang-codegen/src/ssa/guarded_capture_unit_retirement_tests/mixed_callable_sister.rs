//! Same mixed operands in a legal scope, without a second move from a thunk.
use super::{ClosureCaptureOperand, EntityId, Operation, SymbolKind, UnitSource};
use crate::ssa::model::{EntityType, PlaceAccess, SsaTypeKind, TerminatorKind};

const SOURCE: &str = r#"fun make(): move () -> Unit = move {}
fun read(xs: List<Int>) {}
fun run(flag: Boolean, own xs: List<Int>): Unit {
    if (flag) {
        val concrete: move () -> Unit = (move { read(xs) })
        val first = concrete()
        val second = concrete()
    } else {
        val pointer: move () -> Unit = (make())
        val first = pointer()
        val second = pointer()
    }
}"#;

#[test]
fn mixed_arms_keep_separate_readonly_callable_owners_through_two_calls() {
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("mixed-callable-sister.ko", SOURCE)
        } else {
            UnitSource::analyze("mixed-callable-sister.ko", SOURCE)
        }
        .unwrap();
        let (program, entry) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .unwrap_or_else(|error| {
                panic!(
                    "legal arm-local layout, rooted={rooted}: {error:?} {:?}",
                    error.span.and_then(|span| unit.sources().slice(span).ok())
                )
            });
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let run = module.function(entry).unwrap();
        let [flag, EntityId::Value(xs)] = run.blocks[0].parameters.as_slice() else {
            panic!("original Boolean selector and owned List parameter");
        };
        let TerminatorKind::Conditional {
            condition,
            when_true,
            when_false,
        } = &run.blocks[0].terminator.as_ref().unwrap().kind
        else {
            panic!("the original selector must choose the arms");
        };
        assert!(
            match flag {
                EntityId::Value(flag) => condition == flag,
                EntityId::Loan(flag) => run.instructions.iter().any(|inst| {
                    inst.operation
                        == Operation::Read {
                            source: PlaceAccess::Loan(*flag),
                        }
                        && inst.results == [EntityId::Value(*condition)]
                }),
                EntityId::Place(_) => false,
            },
            "the arm split must read the real flag"
        );
        assert_ne!(when_true.target, when_false.target);
        let inspect = |edge: &crate::ssa::model::Edge, concrete: bool| {
            let arm = run.block(edge.target).unwrap();
            let operand = edge
                .arguments
                .iter()
                .position(|entity| *entity == EntityId::Value(*xs))
                .map_or(EntityId::Value(*xs), |position| arm.parameters[position]);
            let operations: Vec<_> = arm
                .instructions
                .iter()
                .map(|id| run.instruction(*id).unwrap())
                .collect();
            let constructors: Vec<_> = operations
                .iter()
                .filter(|inst| matches!(inst.operation, Operation::ClosureConstruct { .. }))
                .collect();
            let factories: Vec<_> = operations
                .iter()
                .filter(|inst| {
                    matches!(inst.operation, Operation::DirectCall { callee, .. }
                        if module.function(callee).unwrap().name.contains("make"))
                })
                .collect();
            let result = if concrete {
                let [formation] = constructors.as_slice() else {
                    panic!("one concrete environment on true, got {constructors:?}");
                };
                let Operation::ClosureConstruct { captures, .. } = &formation.operation else {
                    unreachable!();
                };
                let EntityId::Value(xs) = operand else {
                    panic!("concrete capture must receive the actual owner");
                };
                assert_eq!(captures.as_slice(), [ClosureCaptureOperand::Owned(xs)]);
                assert!(factories.is_empty(), "must not evaluate the false producer");
                *formation
            } else {
                let [formation] = factories.as_slice() else {
                    panic!("one real factory call on false, got {factories:?}");
                };
                assert!(constructors.is_empty(), "no true environment on false");
                *formation
            };
            let [EntityId::Value(owner)] = result.results.as_slice() else {
                panic!("actual arm-local callable value");
            };
            let EntityType::Value(layout) = run.entity(EntityId::Value(*owner)).unwrap().ty else {
                panic!("the owner is a value");
            };
            assert!(if concrete {
                matches!(
                    module.types[layout.index()],
                    SsaTypeKind::ConcreteClosure { .. }
                )
            } else {
                matches!(
                    module.types[layout.index()],
                    SsaTypeKind::FunctionPointer { .. }
                )
            });
            let calls: Vec<_> = operations
                .iter()
                .filter_map(|inst| match inst.operation {
                    Operation::CallableInvoke { callable, .. } => Some((inst.id, callable)),
                    _ => None,
                })
                .collect();
            let [(first, first_owner), (second, second_owner)] = calls.as_slice() else {
                panic!("two ordinary invocations of that arm's callable: {calls:?}");
            };
            assert_eq!([*first_owner, *second_owner], [*owner; 2]);
            let drops: Vec<_> = operations
                .iter()
                .filter_map(|inst| match inst.operation {
                    Operation::Drop { owner } => Some((inst.id, EntityId::Value(owner))),
                    _ => None,
                })
                .collect();
            let (after, _) = drops
                .iter()
                .find(|(_, value)| *value == EntityId::Value(*owner))
                .expect("each physical callable retains one source-level owner retirement");
            assert!(
                result.id.index() < first.index()
                    && first.index() < second.index()
                    && second.index() < after.index()
            );
            assert_eq!(
                drops
                    .iter()
                    .filter(|(_, value)| *value == EntityId::Value(*owner))
                    .count(),
                1
            );
            assert_eq!(
                drops.iter().filter(|(_, value)| *value == operand).count(),
                usize::from(!concrete)
            );
            match &arm.terminator.as_ref().unwrap().kind {
                TerminatorKind::Branch(edge) => {
                    assert!(edge.arguments.is_empty(), "merges only Unit")
                }
                TerminatorKind::Return { values } => assert!(values.is_empty()),
                other => panic!("unexpected arm exit: {other:?}"),
            }
            layout
        };
        assert_ne!(inspect(when_true, true), inspect(when_false, false));
    }
}

#[test]
fn mixed_arm_native_releases_the_original_list_once_after_its_real_reads() {
    use crate::native_tests::{
        TestDirectory,
        boxed_enum_tests::{assert_success, write_counted_allocations},
    };
    use std::{fs::OpenOptions, io::Write, process::Command};

    // Keep the original branch bodies unchanged. Observe the factory and the
    // repeatable pointer body, and announce entry before each actual List read.
    let source = SOURCE
        .replace(
            "fun make(): move () -> Unit = move {}",
            "fun make(): move () -> Unit { println(\"factory\"); return move { println(\"pointer\") } }",
        )
        .replace(
            "fun read(xs: List<Int>) {}",
            "fun read(xs: List<Int>) { println(\"read\"); if (xs[0] == 7) { println(\"contents\") } }",
        );
    let source = format!(
        "{source}\nfun entry(): Unit {{ run(true, listOf(7)); println(\"true returned\"); run(false, listOf(9)); println(\"false returned\") }}"
    );
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("mixed-callable-sister-native.ko", &source)
        } else {
            UnitSource::analyze("mixed-callable-sister-native.ko", &source)
        }
        .unwrap();
        let llvm = unit.lower_to_llvm();
        assert!(llvm.contains("@write("));
        let directory = TestDirectory::create();
        let ir = directory.join("mixed-callable-sister.ll");
        let counter = directory.join("mixed-callable-sister.c");
        let executable = directory.join("mixed-callable-sister");
        write_counted_allocations(
            &crate::test_support::hook_writes(&llvm, "counted_write"),
            2,
            Some(&[0, 1]),
            &ir,
            &counter,
        );
        OpenOptions::new()
            .append(true)
            .open(&counter)
            .unwrap()
            .write_all(
                br#"
#include <unistd.h>
#include <string.h>
static int reads, true_returns, false_returns;
ssize_t counted_write(int fd, const void *bytes, size_t size) {
    if (fd == STDOUT_FILENO) {
        if (size == sizeof("read") - 1 && !memcmp(bytes, "read", size)) {
            assert(allocations == 1 && releases == 0 && live[0]);
            ++reads;
        }
        if (size == sizeof("true returned") - 1 && !memcmp(bytes, "true returned", size)) {
            assert(reads == 2 && allocations == 1 && releases == 1 && !live[0]);
            ++true_returns;
        }
        if (size == sizeof("false returned") - 1 && !memcmp(bytes, "false returned", size)) {
            assert(reads == 2 && allocations == 2 && releases == 2 && !live[1]);
            ++false_returns;
        }
    }
    return write(fd, bytes, size);
}
__attribute__((destructor)) static void verify_mixed_arm_observations(void) {
    assert(reads == 2 && true_returns == 1 && false_returns == 1);
}
"#,
            )
            .unwrap();
        let link = Command::new(crate::test_support::ir_clang())
            .arg(&ir)
            .arg(&counter)
            .arg("-DEXPECTED_ALLOCATIONS=2")
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(link.status.success(), "{link:?}");
        assert_success(
        &Command::new(executable).output().unwrap(),
        b"read\ncontents\nread\ncontents\ntrue returned\nfactory\npointer\npointer\nfalse returned\n",
    );
    }
}

#[test]
fn thin_choice_checked_layout_feeds_ordinary_selected_caller() {
    const ORIGINAL: &str = "fun run(flag: Boolean) {\nval base: move () -> Unit = if (flag) (move {}) else (move {})\nval outer: move () -> Unit = move { val f: move () -> Unit = move { base() }\nval used = f() }\nval used = outer() }";
    // Retain the original first formation and owning into outer. Eliminate only
    // the illegal second move; the selected function remains callable twice.
    let source = ORIGINAL
        .replace(
            "if (flag) (move {}) else (move {})",
            "if (flag) (move { println(\"left\") }) else (move { println(\"right\") })",
        )
        .replace(
            "move { val f: move () -> Unit = move { base() }\nval used = f() }",
            "move { base() }",
        )
        .replace(
            "val used = outer() }",
            "val used = outer()\nval repeated = outer() }",
        );
    let executable = format!("{source}\nfun entry(): Unit {{ run(true); run(false) }}");
    let mut results = Vec::new();
    for rooted in [false, true] {
        let analyze = |text: &str| {
            if rooted {
                UnitSource::analyze_rooted("thin-choice-outer.ko", text)
            } else {
                UnitSource::analyze("thin-choice-outer.ko", text)
            }
        };
        let unit = analyze(&executable).expect("legitimate owning formation with read-only calls");
        unit.assert_frontend_clean();
        let [capture] = unit.ownership().captures() else {
            panic!("only the real selected pointer is owned, never the original flag");
        };
        assert_eq!(unit.sources().slice(capture.reference_span()), Ok("base"));
        assert_eq!(capture.mode(), super::ClosureCaptureMode::Owned);
        assert_eq!(capture.effect(), super::ClosureCaptureEffect::Move);
        let lowered = unit.lower_entry(unit.declaration("entry", SymbolKind::Function));
        for negative in [
            executable.replacen("val base:", "var base:", 1),
            executable
                .replace(
                    "fun run(flag: Boolean) {",
                    "fun run(flag: Boolean) { val captured = 7;",
                )
                .replacen(
                    "move { println(\"left\") }",
                    "move { val observed = captured; println(\"left\") }",
                    1,
                ),
        ] {
            let near = analyze(&negative)
                .expect("strict Unit succeeds, only thin capture layout stays unsupported");
            let error = near
                .lower_entry(near.declaration("entry", SymbolKind::Function))
                .err()
                .expect("a mutable or thick producer cannot enter this layout");
            assert_eq!(
                error.kind,
                crate::ssa::lowering_support::LoweringErrorKind::UnsupportedNode
            );
        }
        match lowered {
            Ok((program, entry)) => {
                crate::ssa::verify::verify_program(&program).unwrap();
                let ir = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
                let module = program.module(entry.module()).unwrap();
                let root = module.function(entry).unwrap();
                let run_id = root
                    .instructions
                    .iter()
                    .find_map(|inst| match inst.operation {
                        Operation::DirectCall { callee, .. } => Some(callee),
                        _ => None,
                    })
                    .expect("actual native entry calls run");
                let run = module.function(run_id).unwrap();
                let outers: Vec<_> = run
                    .instructions
                    .iter()
                    .filter(|i| matches!(i.operation, Operation::ClosureConstruct { .. }))
                    .collect();
                let [outer] = outers.as_slice() else {
                    panic!("only outer has an environment");
                };
                let Operation::ClosureConstruct {
                    thunk,
                    ref captures,
                    ..
                } = outer.operation
                else {
                    unreachable!();
                };
                let [ClosureCaptureOperand::Owned(pointer)] = captures.as_slice() else {
                    panic!("one moved selected pointer in outer");
                };
                let EntityType::Value(ty) = run.entity(EntityId::Value(*pointer)).unwrap().ty
                else {
                    panic!("actual selected pointer value");
                };
                assert!(matches!(
                    module.type_kind(ty),
                    Some(SsaTypeKind::FunctionPointer { .. })
                ));
                let outer_thunk = module.function(thunk).unwrap();
                assert!(outer_thunk.instructions.iter().any(|inst| matches!(
                    inst.operation,
                    Operation::SharedFieldLoan { field: 0, .. }
                )));
                assert!(
                    outer_thunk
                        .instructions
                        .iter()
                        .any(|inst| matches!(inst.operation, Operation::CallableInvokeView { .. }))
                );
                let [flag] = run.blocks[0].parameters.as_slice() else {
                    panic!("original flag parameter");
                };
                let splits: Vec<_> = run.blocks.iter().filter_map(|block| {
                    let TerminatorKind::Conditional { condition, .. } = &block.terminator.as_ref()?.kind else { return None; };
                    (EntityId::Value(*condition) == *flag || block.instructions.iter().map(|id| run.instruction(*id).unwrap()).any(|entry| {
                        matches!(entry.operation, Operation::Read { source: PlaceAccess::Loan(read) } if EntityId::Loan(read) == *flag)
                            && entry.results == [EntityId::Value(*condition)]
                    })).then_some(block)
                }).collect();
                assert_eq!(
                    splits.len(),
                    1,
                    "exactly one real read/delivery of the original flag"
                );

                let TerminatorKind::Conditional {
                    when_true,
                    when_false,
                    ..
                } = &splits[0].terminator.as_ref().unwrap().kind
                else {
                    unreachable!();
                };
                let selected_address = |initial: &crate::ssa::model::Edge| {
                    let mut path = Vec::new();
                    let mut edge = initial.clone();
                    loop {
                        assert!(
                            !path
                                .iter()
                                .any(|old: &crate::ssa::model::Edge| old.target == edge.target)
                        );
                        path.push(edge.clone());
                        let block = run.block(edge.target).unwrap();
                        if block.instructions.contains(&outer.id) {
                            break;
                        }
                        let TerminatorKind::Branch(next) = &block.terminator.as_ref().unwrap().kind
                        else {
                            panic!("selection should not redispatch before capture");
                        };
                        edge = next.clone();
                    }
                    let mut value = EntityId::Value(*pointer);
                    for edge in path.into_iter().rev() {
                        let block = run.block(edge.target).unwrap();
                        if let Some(target) = block.instructions.iter().find_map(|id| {
                            let inst = run.instruction(*id).unwrap();
                            match inst.operation {
                                Operation::FunctionAddress { target }
                                    if inst.results == [value] =>
                                {
                                    Some(target)
                                }
                                _ => None,
                            }
                        }) {
                            return (edge.target, target);
                        }
                        if let Some(position) = block.parameters.iter().position(|id| *id == value)
                        {
                            value = edge.arguments[position];
                        }
                    }
                    panic!("captured pointer must come from its original selector arm");
                };
                let (left_block, left) = selected_address(when_true);
                let (right_block, right) = selected_address(when_false);
                assert_ne!(left_block, right_block);
                assert_ne!(left, right);
                let directory = crate::native_tests::TestDirectory::create();
                let input = directory.join("thin-choice.ll");
                let output = directory.join("thin-choice");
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
                    b"left\nleft\nright\nright\n",
                );
                results.push((rooted, None));
            }
            Err(err) => results.push((
                rooted,
                Some((
                    err.kind,
                    err.span,
                    err.span
                        .and_then(|s| unit.sources().slice(s).ok().map(str::to_owned)),
                )),
            )),
        }
    }
    assert!(
        results.iter().all(|(_, error)| error.is_none()),
        "lawful original shape ordinary lowering: {results:?}"
    );
}

#[test]
fn readonly_nested_child_calls_the_original_selection_natively() {
    exercise_readonly_nested_child(true);
}

#[test]
fn original_formation_snapshot_rejects_the_second_move_and_preserves_legal_field_choice() {
    use crate::native_tests::boxed_enum_tests::unit_source::SourceRejectionKind;
    const ORIGINAL: &str = "fun run(flag: Boolean) {\nval base: move () -> Unit = if (flag) (move {}) else (move {})\nval outer: move () -> Unit = move { val f: move () -> Unit = move { base() }\nval used = f() }\nval used = outer() }";
    assert_eq!(ORIGINAL.len(), 202);
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("original-formation-snapshot.ko", ORIGINAL)
        } else {
            UnitSource::analyze("original-formation-snapshot.ko", ORIGINAL)
        };
        let rejected = unit
            .err()
            .expect("never produce usable ownership for a second move");
        assert!(matches!(rejected.kind, SourceRejectionKind::Diagnostics));
        let [(stage, diagnostic)] = rejected.report.diagnostics.as_slice() else {
            panic!(
                "exact authoritative ownership diagnostic: {:?}",
                rejected.report
            );
        };
        assert_eq!(*stage, "ownership");
        assert_eq!(diagnostic.code().to_string(), "L0138");
        assert_eq!(
            diagnostic.primary_span().start(),
            ORIGINAL.find("base()").unwrap()
        );
        assert_eq!(
            rejected.sources.slice(diagnostic.primary_span()),
            Ok("base")
        );
        let [lang_frontend::diagnostic::DiagnosticDetail::Label(label)] = diagnostic.details()
        else {
            panic!("one original owned slot declaration");
        };
        assert_eq!(label.span().start(), ORIGINAL.find("val base").unwrap() + 4);
    }
    exercise_readonly_nested_child(false);
}

fn exercise_readonly_nested_child(native: bool) {
    const SOURCE: &str = r#"
fun run(flag: Boolean) {
    val base: move () -> Unit = if (flag) (move { println("left") }) else (move { println("right") })
    val outer: move () -> Unit = move {
        val f = { base() }
        val used = f()
    }
    val used = outer()
    val repeated = outer()
}
fun entry(): Unit { run(true); run(false); run(true); run(false) }
"#;
    for rooted in [false, true] {
        let analyze = |source: &str| {
            if rooted {
                UnitSource::analyze_rooted("thin-choice-child.ko", source)
            } else {
                UnitSource::analyze("thin-choice-child.ko", source)
            }
        };
        let unit = analyze(SOURCE).unwrap();
        unit.assert_frontend_clean();
        let (program, entry) = unit
            .lower_entry(unit.declaration("entry", SymbolKind::Function))
            .unwrap_or_else(|e| panic!("{rooted}: {e:?}"));
        crate::ssa::verify::verify_program(&program).unwrap();
        let ir = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        let module = program.module(entry.module()).unwrap();
        let entry_body = module.function(entry).unwrap();
        let run = entry_body
            .instructions
            .iter()
            .find_map(|inst| match inst.operation {
                Operation::DirectCall { callee, .. } => module.function(callee),
                _ => None,
            })
            .unwrap();
        let flag_splits: Vec<_> = run
            .blocks
            .iter()
            .filter_map(|block| match &block.terminator.as_ref()?.kind {
                TerminatorKind::Conditional { condition, .. } => Some(*condition),
                _ => None,
            })
            .collect();
        let [condition] = flag_splits.as_slice() else {
            panic!("one actual selector");
        };
        let [flag] = run.blocks[0].parameters.as_slice() else {
            panic!("original flag");
        };
        assert!(EntityId::Value(*condition) == *flag || run.instructions.iter().filter(|inst| {
            matches!(inst.operation, Operation::Read { source: PlaceAccess::Loan(read) } if EntityId::Loan(read) == *flag)
        }).map(|inst| inst.results.as_slice()).eq([&[EntityId::Value(*condition)][..]]));
        let forms: Vec<_> = run
            .instructions
            .iter()
            .filter(|inst| matches!(inst.operation, Operation::ClosureConstruct { .. }))
            .collect();
        let [outer_form] = forms.as_slice() else {
            panic!("one outer owner per run");
        };
        let Operation::ClosureConstruct {
            thunk, captures, ..
        } = &outer_form.operation
        else {
            unreachable!();
        };
        let [ClosureCaptureOperand::Owned(pointer)] = captures.as_slice() else {
            panic!("only the physical pointer, never flag");
        };
        let [EntityId::Value(outer_value)] = outer_form.results.as_slice() else {
            panic!("actual outer owner");
        };
        let calls: Vec<_> = run
            .instructions
            .iter()
            .filter(|inst| {
                matches!(inst.operation,
            Operation::CallableInvoke { callable, .. } if callable == *outer_value)
            })
            .collect();
        assert_eq!(calls.len(), 2);
        assert!(
            run.instructions
                .iter()
                .any(|inst| inst.id.index() > calls[1].id.index()
                    && inst.operation
                        == Operation::Drop {
                            owner: *outer_value
                        })
        );
        let split = run
            .blocks
            .iter()
            .find_map(|block| match &block.terminator.as_ref()?.kind {
                TerminatorKind::Conditional {
                    condition: id,
                    when_true,
                    when_false,
                } if id == condition => Some((when_true, when_false)),
                _ => None,
            })
            .unwrap();
        for (first_edge, marker) in [(split.0, "left"), (split.1, "right")] {
            let mut edge = first_edge;
            let mut path = Vec::new();
            loop {
                assert!(
                    !path
                        .iter()
                        .any(|old: &&crate::ssa::model::Edge| old.target == edge.target)
                );
                path.push(edge);
                let block = run.block(edge.target).unwrap();
                if block.instructions.contains(&outer_form.id) {
                    break;
                }
                let TerminatorKind::Branch(next) = &block.terminator.as_ref().unwrap().kind else {
                    panic!("no second dispatch before this formation");
                };
                edge = next;
            }
            let mut source = EntityId::Value(*pointer);
            let address = path
                .into_iter()
                .rev()
                .find_map(|edge| {
                    let block = run.block(edge.target).unwrap();
                    if let Some(target) = block.instructions.iter().find_map(|id| {
                        let inst = run.instruction(*id).unwrap();
                        match inst.operation {
                            Operation::FunctionAddress { target } if inst.results == [source] => {
                                Some(target)
                            }
                            _ => None,
                        }
                    }) {
                        return Some(target);
                    }
                    if let Some(index) = block.parameters.iter().position(|param| *param == source)
                    {
                        source = edge.arguments[index];
                    }
                    None
                })
                .expect("one actual source-selected address reaches the owning field");
            let crate::ssa::model::Origin::Source(origin) =
                module.function(address).unwrap().origin
            else {
                panic!("the actual original arm, not synthetic callable");
            };
            assert!(
                unit.sources()
                    .slice(origin)
                    .unwrap()
                    .contains(&format!(r#"println("{marker}")"#))
            );
        }
        let outer = module.function(*thunk).unwrap();
        let child_lifecycle = outer
            .instructions
            .iter()
            .filter(|inst| !super::is_unit_literal(inst))
            .collect::<Vec<_>>();
        let [projection, reborrow, construct, invoke, drop_child, end] = child_lifecycle.as_slice()
        else {
            panic!("one scoped child lifecycle: {:?}", outer.instructions);
        };
        let [outer_env] = outer.blocks[0].parameters.as_slice() else {
            panic!("outer holds only its environment");
        };
        let [EntityId::Loan(parent_loan)] = projection.results.as_slice() else {
            panic!("physical parent field loan");
        };
        let [EntityId::Loan(child_loan)] = reborrow.results.as_slice() else {
            panic!("physical child reborrow");
        };
        let [EntityId::Value(child_value)] = construct.results.as_slice() else {
            panic!("actual child environment");
        };
        assert!(
            matches!(projection.operation, Operation::SharedFieldLoan { base, field: 0 } if EntityId::Loan(base) == *outer_env)
        );
        assert_eq!(
            reborrow.operation,
            Operation::SharedReborrow {
                source: *parent_loan
            }
        );
        let Operation::ClosureConstruct {
            thunk, captures, ..
        } = &construct.operation
        else {
            panic!("one child");
        };
        assert!(
            matches!(captures.as_slice(), [ClosureCaptureOperand::Shared(loan)] if loan == child_loan)
        );
        assert!(
            matches!(invoke.operation, Operation::CallableInvoke { callable, .. } if callable == *child_value)
        );
        assert_eq!(
            drop_child.operation,
            Operation::Drop {
                owner: *child_value
            }
        );
        assert_eq!(end.operation, Operation::BorrowEnd { loan: *parent_loan });
        let child = module.function(*thunk).unwrap();
        for thunk_body in [outer, child] {
            assert_eq!(thunk_body.blocks[0].parameters.len(), 1);
            assert!(!thunk_body.blocks.iter().any(|block| {
                block
                    .terminator
                    .as_ref()
                    .is_some_and(|term| matches!(term.kind, TerminatorKind::Conditional { .. }))
            }));
        }
        if !native {
            continue;
        }
        assert!(
            child
                .instructions
                .iter()
                .any(|inst| matches!(inst.operation, Operation::CallableInvokeView { .. }))
        );

        let thick = SOURCE
            .replace(
                "fun run(flag: Boolean) {",
                "fun run(flag: Boolean) { val captured = 7;",
            )
            .replacen(
                r#"move { println("left") }"#,
                r#"move { val used = captured; println("left") }"#,
                1,
            );
        let negative = analyze(&thick).expect("actual thick producer is legal in the checker");
        assert!(negative.ownership().captures().len() > unit.ownership().captures().len());
        assert_eq!(
            negative
                .lower_entry(negative.declaration("entry", SymbolKind::Function))
                .err()
                .expect("the thick branch cannot prove the exact parent pointer field")
                .kind,
            crate::ssa::lowering_support::LoweringErrorKind::UnsupportedNode
        );

        let directory = crate::native_tests::TestDirectory::create();
        let input = directory.join("nested-thin-child.ll");
        let output = directory.join("nested-thin-child");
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
            b"left\nleft\nright\nright\nleft\nleft\nright\nright\n",
        );
    }
}

#[path = "mixed_callable_two_fields.rs"]
mod two_fields;
