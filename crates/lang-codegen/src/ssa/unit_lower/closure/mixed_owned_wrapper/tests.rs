use lang_frontend::name_resolution::SymbolKind;

#[test]
fn ordinary_mixed_wrapper_preserves_actual_native_list_phases() {
    use crate::native_tests::boxed_enum_tests::{
        assert_success, unit_source::UnitSource, write_counted_allocations,
    };
    const SOURCE: &str = r#"fun read(xs: List<Int>) { if (xs[0] == 1) { println("list contents") } }
fun make(): move () -> Unit { println("factory"); return move { println("pointer") } }
fun run(flag: Boolean) {
    val xs = listOf(1)
    val g: move () -> Unit = if (flag) (move { read(xs) }) else (make())
    val next: move () -> Unit = move { val used = g() }
    val used = next()
}
fun entry(): Unit { run(true); println("true returned"); run(false); println("false returned") }"#;
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("mixed-wrapper-native.ko", SOURCE)
        } else {
            UnitSource::analyze("mixed-wrapper-native.ko", SOURCE)
        }
        .unwrap();
        unit.assert_frontend_clean();
        let (program, entry) = unit
            .lower_entry(unit.declaration("entry", SymbolKind::Function))
            .unwrap_or_else(|error| {
                panic!(
                    "ordinary scoped caller, rooted={rooted}: {error:?}, source={:?}",
                    error.span.and_then(|span| unit.sources().slice(span).ok())
                )
            });
        crate::ssa::verify::verify_program(&program).unwrap();
        let extra = SOURCE.replace(
            "    val next: move",
            "    val extra = g()\n    val next: move",
        );
        let swapped = SOURCE.replace(
            "if (flag) (move { read(xs) }) else (make())",
            "if (flag) (make()) else (move { read(xs) })",
        );
        let thick = SOURCE.replace(
            r#"println("factory"); return move { println("pointer") }"#,
            "val ys = listOf(2); return move { read(ys) }",
        );
        let abort = SOURCE
            .replace("fun make():", "fun make(n: Unit):")
            .replace("else (make())", "else (make(return))");
        for (label, candidate) in [
            ("extra", extra),
            ("swapped", swapped),
            ("thick", thick),
            ("abort", abort),
        ] {
            use lang_frontend::{
                ownership_checking::UnitLoweringFacts,
                parser::{FunctionBody, FunctionForm, Item},
                type_checking::UnitStatementId,
            };
            let unit = if rooted {
                UnitSource::analyze_rooted("mixed-wrapper-negative.ko", &candidate)
            } else {
                UnitSource::analyze("mixed-wrapper-negative.ko", &candidate)
            }
            .unwrap();
            unit.assert_frontend_clean();
            let source = unit.names().names().index().source_units()[0].id();
            let declaration = unit.declaration("run", SymbolKind::Function);
            let span = unit.declaration_span(declaration);
            let root = unit
                .parsed()
                .ast()
                .items()
                .iter()
                .find_map(|(_, node)| {
                    if node.span() != span {
                        return None;
                    }
                    match node.payload() {
                        Item::Function {
                            form: FunctionForm::ImplicitUnitBlock(root),
                            ..
                        }
                        | Item::Function {
                            form:
                                FunctionForm::Explicit {
                                    body: FunctionBody::Block(root),
                                    ..
                                },
                            ..
                        } => Some(UnitStatementId::new(source, *root)),
                        _ => None,
                    }
                })
                .expect("actual run root");
            assert!(
                unit.ownership().mixed_owned_wrapper(root).is_none(),
                "{label}: do not publish a receipt for an unqualified source"
            );
            if label == "extra" {
                assert!(
                    unit.lower_entry(unit.declaration("entry", SymbolKind::Function))
                        .is_err()
                );
            }
        }
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        use std::{fs, process::Command};
        let directory = crate::native_tests::TestDirectory::create();
        let ir = directory.join("mixed-wrapper.ll");
        let counter = directory.join("counter.c");
        let binary = directory.join("mixed-wrapper");
        // Measured closure environments and callable views use stack storage.
        // Only the two List buffers allocate, once per actual run.
        write_counted_allocations(
            &crate::test_support::hook_writes(&llvm, "counted_write"),
            2,
            Some(&[0, 1]),
            &ir,
            &counter,
        );
        let original = fs::read_to_string(&counter).unwrap();
        let with_sizes = original.replace(
            "    assert(allocations < EXPECTED_ALLOCATIONS);",
            "    assert(size == 4);\n    assert(allocations < EXPECTED_ALLOCATIONS);",
        );
        assert_ne!(
            original, with_sizes,
            "add size check to the actual malloc hook"
        );
        fs::write(
            &counter,
            with_sizes
                + r#"
#include <unistd.h>
#include <string.h>
static int phases;
#define WRITE_IS(text) (size == sizeof(text) - 1 && memcmp(bytes, text, size) == 0)
ssize_t counted_write(int fd, const void *bytes, size_t size) {
    if (fd == STDOUT_FILENO) {
        if (WRITE_IS("list contents")) {
            assert(phases++ == 0 && allocations == 1 && releases == 0 && live[0]);
        } else if (WRITE_IS("true returned")) {
            assert(phases++ == 1 && allocations == 1 && releases == 1 && !live[0]);
        } else if (WRITE_IS("factory")) {
            assert(phases++ == 2 && allocations == 2 && releases == 1 && !live[0] && live[1]);
        } else if (WRITE_IS("pointer")) {
            assert(phases++ == 3 && allocations == 2 && releases == 2 && !live[0] && !live[1]);
        } else if (WRITE_IS("false returned")) {
            assert(phases++ == 4 && allocations == 2 && releases == 2 && !live[0] && !live[1]);
        }
    }
    return write(fd, bytes, size);
}
__attribute__((destructor)) static void verify_mixed_wrapper_phases(void) {
    assert(phases == 5);
}
"#,
        )
        .unwrap();
        let link = Command::new(crate::test_support::ir_clang())
            .arg(&ir)
            .arg(&counter)
            .arg("-o")
            .arg(&binary)
            .output()
            .unwrap();
        assert!(link.status.success(), "{link:?}");
        assert_success(
            &Command::new(binary).output().unwrap(),
            b"list contents\ntrue returned\nfactory\npointer\nfalse returned\n",
        );
    }
}
