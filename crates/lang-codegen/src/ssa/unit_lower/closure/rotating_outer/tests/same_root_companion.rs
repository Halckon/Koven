//! Independent source-backed control: two sites, not two trips of one site.
use super::UnitSource;
use crate::ssa::model::{ClosureCaptureOperand, EntityId, Function, Operation, Origin};
use lang_frontend::{
    name_resolution::SymbolKind,
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, UnitClosureCaptureSource, UnitDropPoint,
        UnitDropTarget, UnitIterationExitKind,
    },
};

const CONTROL: &str = r#"fun read(items: List<Int>) {}
fun run(next: List<Int>) {
    val xs = listOf(1)
    val first: () -> Unit = { read(xs) }
    val second: () -> Unit = { read( xs ) }
    val outer: move () -> Unit = move { val a = first()
        val b = second() }
    for (_ in next) {}
    val used = outer()
}"#;

#[test]
fn two_actual_shared_children_of_one_list_cross_an_independent_provider() {
    let mut failures = Vec::new();
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("two-shared-children.ko", CONTROL)
        } else {
            UnitSource::analyze("two-shared-children.ko", CONTROL)
        };
        let unit = match unit {
            Ok(unit) => unit,
            Err(error) => {
                failures.push(format!("rooted={rooted} actual frontend: {error:?}"));
                continue;
            }
        };
        let ownership = unit.ownership();
        let shared = ownership
            .captures()
            .iter()
            .filter(|capture| capture.mode() == ClosureCaptureMode::Shared)
            .collect::<Vec<_>>();
        let [left, right] = shared.as_slice() else {
            panic!(
                "two source-checked Shared captures: {:?}",
                ownership.captures()
            );
        };
        let UnitClosureCaptureSource::Symbol(root) = left.source() else {
            panic!("actual named common root");
        };
        assert_eq!(left.source(), right.source());
        assert_ne!(left.lambda(), right.lambda());
        assert_eq!(left.lambda().source_unit(), root.source_unit());
        assert_eq!(right.lambda().source_unit(), root.source_unit());
        let [provider] = ownership.iterations() else {
            panic!("one actual independent provider");
        };
        assert!(
            provider
                .exits()
                .iter()
                .any(|exit| exit.kind() == UnitIterationExitKind::Exhaustion)
        );
        let moved = ownership
            .captures()
            .iter()
            .filter(|capture| {
                capture.mode() == ClosureCaptureMode::Owned
                    && capture.effect() == ClosureCaptureEffect::Move
            })
            .collect::<Vec<_>>();
        let [a, b] = moved.as_slice() else {
            panic!("both exact child moves")
        };
        assert_eq!(a.lambda(), b.lambda());
        assert_ne!(a.source(), b.source());
        let root_drops = ownership
            .drops()
            .iter()
            .enumerate()
            .filter(|(_, drop)| drop.target() == UnitDropTarget::Named(root))
            .collect::<Vec<_>>();
        let [(root_index, root_drop)] = root_drops.as_slice() else {
            panic!("one authenticated root retirement, not an early provider drop");
        };
        assert_ne!(
            root_drop.point(),
            lang_frontend::ownership_checking::UnitDropPoint::LoopExit(
                provider.descriptor().statement()
            )
        );
        let named = ownership.drops()[..*root_index]
            .iter()
            .filter(|drop| {
                matches!(drop.target(), UnitDropTarget::Named(_))
                    && drop.point() == root_drop.point()
            })
            .collect::<Vec<_>>();
        assert_eq!(
            named.len(),
            1,
            "actual enclosing holder retires before its backing"
        );
        let result = unit.lower_entry(unit.declaration("run", SymbolKind::Function));
        match result {
            Ok((program, run)) => {
                crate::ssa::verify::verify_program(&program).unwrap();
                let function = program.module(run.module()).unwrap().function(run).unwrap();
                assert_actual_physical_slots(function);
            }
            Err(error) => failures.push(format!("rooted={rooted} actual lowering: {error:?}")),
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

fn assert_actual_physical_slots(run: &Function) {
    let value = |results: &[EntityId]| {
        let [EntityId::Value(value)] = results else {
            panic!("one actual owning value");
        };
        *value
    };
    let indexed = |syntax: &str| {
        run.instructions
            .iter()
            .find(|i| {
                matches!(i.operation, Operation::ClosureConstruct { .. })
                    && matches!(i.origin, Origin::Source(span) if &CONTROL[span.start()..span.end()] == syntax)
            })
            .expect("actual source-qualified closure formation")
    };
    let left = indexed("{ read(xs) }");
    let right = indexed("{ read( xs ) }");
    let shared_root = |instruction: &crate::ssa::model::Instruction| {
        let Operation::ClosureConstruct { captures, .. } = &instruction.operation else {
            unreachable!()
        };
        let [ClosureCaptureOperand::Shared(child)] = captures.as_slice() else {
            panic!("one actual shared child");
        };
        let begin = run
            .instructions
            .iter()
            .find(|i| i.results == [EntityId::Loan(*child)])
            .expect("actual loan producer");
        let Operation::BorrowBegin { place, .. } = begin.operation else {
            panic!("capture uses actual BorrowBegin");
        };
        let root = run
            .instructions
            .iter()
            .find(|i| i.results == [EntityId::Place(place)])
            .expect("actual root producer");
        let Operation::RootPlace { owner } = root.operation else {
            panic!("loan is of actual same physical owner");
        };
        (*child, owner)
    };
    let (left_loan, left_root) = shared_root(left);
    let (right_loan, right_root) = shared_root(right);
    assert_ne!(left_loan, right_loan);
    assert_eq!(left_root, right_root);
    let [outer] = run
        .instructions
        .iter()
        .filter(|i| {
            matches!(&i.operation, Operation::ClosureConstruct { captures, .. }
            if captures == &[ClosureCaptureOperand::Owned(value(&left.results)),
                             ClosureCaptureOperand::Owned(value(&right.results))])
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one outer with two distinct actual owning fields, in source order");
    };
    // Affine SSA verification above checks that the contained loans cannot
    // outlive their shared backing owner; no raw/source facts are substituted.
    assert_ne!(value(&outer.results), value(&left.results));
    assert_ne!(value(&outer.results), value(&right.results));
}

#[test]
fn independent_provider_shared_pair_native_and_source_controls() {
    let observable = CONTROL.replace(
        "fun read(items: List<Int>) {}",
        r#"fun read(items: List<Int>) { if (items[0] == 1) { println("seen") } }"#,
    ) + r#"
fun main(): Unit {
    run(listOf(2,3,4))
    println("done")
}"#;
    for rooted in [false, true] {
        let analyze = |source| {
            if rooted {
                UnitSource::analyze_rooted("same-root-controls.ko", source)
            } else {
                UnitSource::analyze("same-root-controls.ko", source)
            }
        };
        let moved = CONTROL.replace("    val first:", "    val moved = xs\n    val first:");
        assert!(
            analyze(&moved).is_err(),
            "actual moved root cannot be captured"
        );

        let extra = CONTROL.replace(
            "    val used = outer()",
            "    val used = outer()\n    read(xs)",
        );
        let extra = analyze(&extra).expect("later direct use of the root is lawful");
        let root = extra
            .ownership()
            .captures()
            .iter()
            .find_map(|capture| {
                if let (ClosureCaptureMode::Shared, UnitClosureCaptureSource::Symbol(root)) =
                    (capture.mode(), capture.source())
                {
                    Some(root)
                } else {
                    None
                }
            })
            .expect("actual inherited source");
        let [root_drop] = extra
            .ownership()
            .drops()
            .iter()
            .filter(|drop| drop.target() == UnitDropTarget::Named(root))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one real drop after additional root use");
        };
        let UnitDropPoint::CallReturn(call) = root_drop.point() else {
            panic!("root must survive the outer call and its later explicit use");
        };
        assert_eq!(
            extra.sources().slice(
                extra
                    .parsed()
                    .ast()
                    .expressions()
                    .get(call.expression())
                    .unwrap()
                    .span()
            ),
            Ok("read(xs)")
        );

        let separate = CONTROL
            .replace("    val first:", "    val ys = listOf(2)\n    val first:")
            .replace("{ read( xs ) }", "{ read( ys ) }");
        let separate = analyze(&separate).expect("distinct roots are lawful to capture");
        let separate_roots = separate
            .ownership()
            .captures()
            .iter()
            .filter(|capture| capture.mode() == ClosureCaptureMode::Shared)
            .map(|capture| capture.source())
            .collect::<Vec<_>>();
        let [left, right] = separate_roots.as_slice() else {
            panic!("two genuine capture sites")
        };
        assert_ne!(
            left, right,
            "separate roots must not collapse into a shared receipt"
        );

        let unit = analyze(&observable).unwrap();
        let (program, main) = unit
            .lower_entry(unit.declaration("main", SymbolKind::Function))
            .unwrap();
        let ir = crate::llvm::render_verified_program_with_entry(&program, main).unwrap();
        assert_both_native_reads_before_release(&ir, rooted);
    }
}

fn assert_both_native_reads_before_release(ir: &str, rooted: bool) {
    use crate::native_tests::TestDirectory;
    use std::process::Command;

    assert!(ir.contains("@malloc(") && ir.contains("@free(") && ir.contains("@write("));
    let dir = TestDirectory::create();
    let input = dir.join("shared-pair.ll");
    let hooks = dir.join("shared-pair.c");
    let executable = dir.join("shared-pair");
    std::fs::write(
        &input,
        crate::test_support::hook_writes(
            &ir.replace("@malloc(", "@tracked_malloc(")
                .replace("@free(", "@tracked_free("),
            "tracked_write",
        ),
    )
    .unwrap();
    std::fs::write(
        &hooks,
        br#"
#include <assert.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
static void *provider, *backing;
static int reads, released, completed;
void *tracked_malloc(size_t size) {
    void *result = malloc(size);
    assert(result != NULL);
    if (!provider) { assert(size == 12 && !backing); provider = result; }
    else { assert(size == 4 && !backing && result != provider); backing = result; }
    return result;
}
void tracked_free(void *pointer) {
    assert(reads == 2 && released < 2);
    assert(pointer == (released++ == 0 ? backing : provider));
    free(pointer);
}
ssize_t tracked_write(int fd, const void *text, size_t len) {
    if (fd == STDOUT_FILENO && len >= 4 && memcmp(text, "seen", 4) == 0) {
        assert(provider && backing && !released && ++reads <= 2);
    }
    if (fd == STDOUT_FILENO && len >= 4 && memcmp(text, "done", 4) == 0) {
        assert(reads == 2 && released == 2 && !completed++);
    }
    return write(fd, text, len);
}
"#,
    )
    .unwrap();
    let linked = Command::new(crate::test_support::clang())
        .arg(input)
        .arg(hooks)
        .arg("-o")
        .arg(&executable)
        .output()
        .unwrap();
    assert!(linked.status.success(), "rooted={rooted} {linked:?}");
    let output = Command::new(executable).output().unwrap();
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "rooted={rooted} {output:?}"
    );
    assert_eq!(output.stdout, b"seen\nseen\ndone\n");
}
