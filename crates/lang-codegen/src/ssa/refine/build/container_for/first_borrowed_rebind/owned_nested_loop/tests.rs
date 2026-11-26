use crate::{
    native_tests::boxed_enum_tests::unit_source::UnitSource,
    ssa::model::{Operation, Origin as SsaOrigin},
};
use lang_frontend::name_resolution::SymbolKind;

const SOURCE: &str = r#"fun read(xs: List<Int>) {}
fun run(flags: List<Int>) {
            var f: move () -> Unit = move {}
            for (_ in flags) { val xs = listOf(1)
                val g: move () -> Unit = move { read(xs) }
                block { f = move { g() } } }
            val used = f()
        }"#;
#[test]
fn exact_default_nested_owned_native_keeps_the_physical_root_slot() {
    let executable = SOURCE.replacen(
        "fun read(xs: List<Int>) {}",
        r#"fun read(xs: List<Int>) { if (xs[0] == 1) { println("read") } }"#,
        1,
    ) + "\nfun entry(): Unit { println(\"zero\"); run(listOf<Int>()); println(\"one\"); run(listOf(1)); println(\"three\"); run(listOf(1, 2, 3)) }";
    for rooted in [false, true] {
        let analyze = |source: &str| {
            if rooted {
                UnitSource::analyze_rooted("nested-owned-carrier-native.ko", source)
            } else {
                UnitSource::analyze("nested-owned-carrier-native.ko", source)
            }
        };
        let unit = analyze(&executable).unwrap();
        unit.assert_frontend_clean();
        let (program, entry) = unit
            .lower_entry(unit.declaration("entry", SymbolKind::Function))
            .unwrap_or_else(|e| {
                panic!(
                    "{rooted}: {e:?} at {:?}",
                    e.span.map(|s| unit.sources().slice(s))
                )
            });
        crate::ssa::verify::verify_program(&program).unwrap();
        let compiled = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        let module = program.module(entry.module()).unwrap();
        let f = module
            .function(entry)
            .unwrap()
            .instructions
            .iter()
            .find_map(|i| match i.operation {
                Operation::DirectCall { callee, .. } => module.function(callee),
                _ => None,
            })
            .unwrap();
        let forms: Vec<_> = f
            .instructions
            .iter()
            .filter(|i| matches!(i.operation, Operation::ClosureConstruct { .. }))
            .collect();
        let [first_g, first_f, next_g, next_f] = forms.as_slice() else {
            panic!("two real role emissions");
        };
        let value = |i: &crate::ssa::model::Instruction| {
            let [crate::ssa::model::EntityId::Value(value)] = i.results.as_slice() else {
                panic!("real owning value");
            };
            *value
        };
        for (g, outer) in [(*first_g, *first_f), (*next_g, *next_f)] {
            let Operation::ClosureConstruct { captures, .. } = &outer.operation else {
                unreachable!();
            };
            assert_eq!(
                captures,
                &[crate::ssa::model::ClosureCaptureOperand::Owned(value(g))]
            );
            let Operation::ClosureConstruct { captures, .. } = &g.operation else {
                unreachable!();
            };
            let [crate::ssa::model::ClosureCaptureOperand::Owned(xs)] = captures.as_slice() else {
                panic!("actual owned nested List");
            };
            let ctor = f
                .instructions
                .iter()
                .find(|i| {
                    matches!(i.operation, Operation::ContainerConstruct { .. }) && value(i) == *xs
                })
                .unwrap();
            assert!(ctor.id.index() < g.id.index() && g.id.index() < outer.id.index());
            assert!(!f.instructions.iter().any(|i| matches!(i.operation, Operation::Drop { owner } if owner == value(g) || owner == *xs)));
        }
        use crate::ssa::model::{EntityId, TerminatorKind};
        let outgoing = |form: &crate::ssa::model::Instruction| {
            let TerminatorKind::Branch(edge) = &f
                .block(form.block)
                .unwrap()
                .terminator
                .as_ref()
                .unwrap()
                .kind
            else {
                panic!("formation's real carrying edge");
            };
            edge
        };
        let (first, back) = (outgoing(first_f), outgoing(next_f));
        assert_eq!(first.target, back.target);
        let header = f.block(first.target).unwrap();
        let index = first
            .arguments
            .iter()
            .position(|arg| *arg == EntityId::Value(value(first_f)))
            .unwrap();
        assert_eq!(back.arguments[index], EntityId::Value(value(next_f)));
        let carried = header.parameters[index];
        assert!(
            first
                .arguments
                .iter()
                .all(|arg| *arg != EntityId::Value(value(first_g)))
        );
        assert!(
            back.arguments
                .iter()
                .all(|arg| *arg != EntityId::Value(value(next_g)))
        );
        let TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } = &header.terminator.as_ref().unwrap().kind
        else {
            panic!("real steady provider condition");
        };
        assert_eq!(when_true.target, next_f.block);
        let forwarded = |edge: &crate::ssa::model::Edge, entity| {
            edge.arguments
                .iter()
                .position(|arg| *arg == entity)
                .map_or(entity, |i| f.block(edge.target).unwrap().parameters[i])
        };
        let prior = forwarded(when_true, carried);
        let next_body = f.block(next_f.block).unwrap();
        let prior_drop = next_body
            .instructions
            .iter()
            .find_map(|id| {
                let i = f.instruction(*id).unwrap();
                matches!(i.operation, Operation::Drop { owner } if EntityId::Value(owner) == prior)
                    .then_some(i)
            })
            .unwrap();
        assert!(next_f.id.index() < prior_drop.id.index());
        let terminal = forwarded(when_false, carried);
        let terminals: Vec<_> = f.instructions.iter().filter(|i| matches!((&i.operation, &i.origin),
            (Operation::CallableInvoke { .. }, SsaOrigin::Source(span)) if unit.sources().slice(*span) == Ok("f()"))).collect();
        let [zero, full] = terminals.as_slice() else {
            panic!("separate original calls");
        };
        let called = |i: &crate::ssa::model::Instruction| {
            let Operation::CallableInvoke { callable, .. } = i.operation else {
                unreachable!();
            };
            EntityId::Value(callable)
        };
        assert_eq!(full.block, when_false.target);
        assert_eq!(called(full), terminal);
        let thin = f
            .instructions
            .iter()
            .find(|i| matches!(i.operation, Operation::FunctionAddress { .. }))
            .unwrap();
        let from_thin = |actual| {
            let mut todo = vec![actual];
            let mut visited = std::collections::BTreeSet::new();
            let mut proved = false;
            while let Some(entity) = todo.pop() {
                if entity == EntityId::Value(value(thin)) {
                    proved = true;
                    continue;
                }
                if !visited.insert(entity) {
                    return false;
                }
                let Some((target, ordinal)) = f.blocks.iter().find_map(|b| {
                    b.parameters
                        .iter()
                        .position(|parameter| *parameter == entity)
                        .map(|index| (b.id, index))
                }) else {
                    return false;
                };
                let mut edges = f
                    .blocks
                    .iter()
                    .flat_map(|b| match &b.terminator.as_ref().unwrap().kind {
                        TerminatorKind::Branch(edge) => [Some(edge), None],
                        TerminatorKind::Conditional {
                            when_true,
                            when_false,
                            ..
                        } => [Some(when_true), Some(when_false)],
                        _ => [None, None],
                    })
                    .flatten()
                    .filter(|edge| edge.target == target)
                    .peekable();
                if edges.peek().is_none() {
                    return false;
                }
                todo.extend(edges.map(|edge| edge.arguments[ordinal]));
            }
            proved
        };
        assert!(from_thin(called(zero)));
        assert!(f.instructions.iter().any(|i| i.block == first_f.block
            && i.id.index() > first_f.id.index()
            && matches!(i.operation, Operation::Drop { owner } if from_thin(EntityId::Value(owner)))));
        for terminal in terminals {
            assert!(f.instructions.iter().any(|i| i.block == terminal.block && i.id.index() > terminal.id.index()
                && matches!(i.operation, Operation::Drop { owner } if EntityId::Value(owner) == called(terminal))));
        }

        let near = executable.replace("val used = f()", "val used = f()\nval again = f()");
        let negative =
            analyze(&near).expect("an extra read-only call is valid, but outside the exact role");
        assert!(
            negative
                .lower_entry(negative.declaration("entry", SymbolKind::Function))
                .is_err()
        );
        run_counted_selected_generations(&compiled);
    }
}

fn run_counted_selected_generations(ir: &str) {
    use crate::native_tests::{TestDirectory, boxed_enum_tests::assert_success};
    let directory = TestDirectory::create();
    let input = directory.join("nested-owned-carrier.ll");
    let counter = directory.join("nested-owned-carrier-counter.c");
    let output = directory.join("nested-owned-carrier");
    assert!(ir.contains("@malloc(") && ir.contains("@free(") && ir.contains("@write("));
    std::fs::write(
        &input,
        ir.replace("@malloc(", "@counted_malloc(")
            .replace("@free(", "@counted_free(")
            .replace("@write(", "@counted_write("),
    )
    .unwrap();
    // The provider has three source roles, but the empty flags use no buffer.
    // Every tracked identity is assigned anew, even when malloc reuses an address.
    std::fs::write(
        &counter,
        br#"
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>
#include <string.h>
static void *live[32];
static size_t sizes[32];
static int allocations, releases, reads, phases;
static const int expected_order[] = {1, 0, 3, 4, 5, 2};
static const size_t expected_sizes[] = {4, 4, 12, 4, 4, 4};
// Origin by harness phase and independently checked List<Int> buffer size:
// [flags(1), xs(1), flags(3), xs(3#1), xs(3#2), xs(3#3)].
void *counted_malloc(size_t size) {
    assert(allocations < 6);
    assert(size == expected_sizes[allocations]);
    assert(phases == (allocations < 2 ? 2 : 3));
    void *p = malloc(size);
    assert(p);
    for (int i = 0; i < allocations; ++i) assert(live[i] != p);
    live[allocations] = p;
    sizes[allocations++] = size;
    return p;
}
void counted_free(void *p) {
    assert(p);
    for (int i = 0; i < allocations; ++i) {
        if (live[i] != p) continue;
        assert(releases < 6 && expected_order[releases] == i);
        if (i == 3) assert(allocations == 5 && live[4] && reads == 1);
        if (i == 4) assert(allocations == 6 && live[5] && reads == 1);
        if (i == 1) assert(reads == 1);
        if (i == 5) assert(reads == 2);
        ++releases;
        live[i] = NULL;
        free(p);
        return;
    }
    fprintf(stderr, "untracked or duplicate free: %p\n", p);
    abort();
}
ssize_t counted_write(int fd, const void *bytes, size_t size) {
    if (fd == STDOUT_FILENO && size == 4 && !memcmp(bytes, "zero", size)) {
        assert(phases++ == 0 && allocations == 0 && releases == 0 && reads == 0);
    }
    if (fd == STDOUT_FILENO && size == 3 && !memcmp(bytes, "one", size)) {
        assert(phases++ == 1 && allocations == 0 && releases == 0 && reads == 0);
    }
    if (fd == STDOUT_FILENO && size == 5 && !memcmp(bytes, "three", size)) {
        assert(phases++ == 2 && allocations == 2 && releases == 2 && reads == 1);
    }
    if (fd == STDOUT_FILENO && size == 4 && !memcmp(bytes, "read", size)) {
        assert(reads == 0
            ? phases == 2 && allocations == 2 && releases == 0 && live[0] && live[1]
            : reads == 1 && phases == 3 && allocations == 6 && releases == 4 &&
              !live[0] && !live[1] && live[2] && !live[3] && !live[4] && live[5]);
        ++reads;
    }
    return write(fd, bytes, size);
}
__attribute__((destructor)) static void verify_events(void) {
    assert(allocations == 6 && releases == 6 && reads == 2 && phases == 3);
    for (int i = 0; i < allocations; ++i) assert(!live[i]);
}
"#,
    )
    .unwrap();
    let linked = std::process::Command::new(crate::test_support::ir_clang())
        .arg(input)
        .arg(counter)
        .arg("-o")
        .arg(&output)
        .output()
        .unwrap();
    assert!(linked.status.success(), "{linked:?}");
    let run = std::process::Command::new(output).output().unwrap();
    assert_success(&run, b"zero\none\nread\nthree\nread\n");
}
