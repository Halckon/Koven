use lang_frontend::name_resolution::SymbolKind;

#[test]
fn ordinary_mixed_break_runs_native_zero_and_taken_paths() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    const SOURCE: &str = "fun read(xs: List<Int>) {}\nfun make(): move () -> Unit = move {}\nfun run(flags: List<Boolean>) {
            var f: move () -> Unit = move {}
            for (flag in flags) {
                val xs = listOf(1)
                val g: move () -> Unit = if (flag) (move { read(xs) }) else (make())
                val next: move () -> Unit = move { val used = g() }
                f = next
                break
            }
            val used = f()
        }";
    const DRIVER: &str = r#"
fun entry(): Unit {
    println("zero"); run(listOf<Boolean>()); println("zero returned")
    println("true"); run(listOf(true,false,true)); println("true returned")
    println("false"); run(listOf(false,true,false)); println("false returned")
}
"#;
    let unchanged = SOURCE.to_owned() + DRIVER;
    let observable = SOURCE
        .replacen("fun read(xs: List<Int>) {}", r#"fun read(xs: List<Int>) { if (xs[0] == 1) { println("list contents") } }"#, 1)
        .replacen("fun make(): move () -> Unit = move {}", r#"fun make(): move () -> Unit { println("factory"); return move { println("pointer") } }"#, 1)
        + DRIVER;
    let extra = unchanged.replace(
        "val used = f()",
        "val used = f()\n            val again = f()",
    );
    for rooted in [false, true] {
        for (text, observable, near) in [
            (unchanged.as_str(), false, false),
            (observable.as_str(), true, false),
            (extra.as_str(), false, true),
        ] {
            let unit = if rooted {
                UnitSource::analyze_rooted("mixed-break-native.ko", text)
            } else {
                UnitSource::analyze("mixed-break-native.ko", text)
            }
            .unwrap();
            unit.assert_frontend_clean();
            let result = unit.lower_entry(unit.declaration("entry", SymbolKind::Function));
            if near {
                assert!(
                    result.is_err(),
                    "extra terminal must remain outside ordinary mixed Break"
                );
            } else {
                let (program, entry) = result.expect("actual ordinary caller verifier");
                let llvm =
                    crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
                check_native_roles(&llvm, observable);
            }
        }
    }
}

fn check_native_roles(llvm: &str, observable: bool) {
    use crate::native_tests::{
        TestDirectory,
        boxed_enum_tests::{assert_success, write_counted_allocations},
    };
    use std::{fs, process::Command};
    let dir = TestDirectory::create();
    let ir = dir.join("mixed-break.ll");
    let c = dir.join("mixed-break.c");
    let output = dir.join("mixed-break");
    // No heap buffer for empty flags; each nonempty invocation owns a 3-byte
    // List<Boolean> then one 4-byte List<Int>. Entry keeps the flags buffer
    // until run returns. Any attempt to visit a tail allocates another Int buffer.
    write_counted_allocations(
        &crate::test_support::hook_writes(&llvm, "marked_write"),
        4,
        Some(&[1, 0, 3, 2]),
        &ir,
        &c,
    );
    let hook = fs::read_to_string(&c).unwrap();
    let checked = hook.replace(
        "    assert(allocations < EXPECTED_ALLOCATIONS);",
        "    assert(allocations < EXPECTED_ALLOCATIONS);\n    assert(size == (allocations % 2 == 0 ? 3 : 4));",
    );
    assert_ne!(hook, checked);
    fs::write(
        &c,
        checked
            + &format!("#define OBSERVABLE {}\n", u8::from(observable))
            + r#"
#include <string.h>
#include <unistd.h>
static int phase, reads, creates, calls;
#define IS(text) (size == sizeof(text)-1 && !memcmp(bytes,text,size))
ssize_t marked_write(int fd, const void *bytes, size_t size) {
    if (fd == STDOUT_FILENO) {
        if (IS("zero")) assert(phase++ == 0 && allocations == 0 && releases == 0);
        else if (IS("zero returned")) assert(phase++ == 1 && allocations == 0 && releases == 0);
        else if (IS("true")) assert(phase++ == 2 && allocations == 0 && releases == 0);
        else if (IS("list contents")) assert(OBSERVABLE && reads++ == 0 && phase == 3
            && allocations == 2 && releases == 0 && live[0] && live[1]);
        else if (IS("true returned")) assert(phase++ == 3 && allocations == 2 && releases == 2
            && reads == OBSERVABLE);
        else if (IS("false")) assert(phase++ == 4 && allocations == 2 && releases == 2);
        else if (IS("factory")) assert(OBSERVABLE && creates++ == 0 && phase == 5
            && allocations == 4 && releases == 2 && live[2] && live[3]);
        else if (IS("pointer")) assert(OBSERVABLE && creates == 1 && calls++ == 0 && phase == 5
            && allocations == 4 && releases == 3 && live[2] && !live[3]);
        else if (IS("false returned")) assert(phase++ == 5 && allocations == 4 && releases == 4
            && creates == OBSERVABLE && calls == OBSERVABLE);
    }
    return write(fd, bytes, size);
}
__attribute__((destructor)) static void verify_phases(void) {
    assert(phase == 6 && reads == OBSERVABLE && creates == OBSERVABLE && calls == OBSERVABLE);
}
"#,
    )
    .unwrap();
    let link = Command::new(crate::test_support::ir_clang())
        .arg(ir)
        .arg(c)
        .arg("-o")
        .arg(&output)
        .output()
        .unwrap();
    assert!(link.status.success(), "{link:?}");
    let expected: &[u8] = if observable {
        b"zero\nzero returned\ntrue\nlist contents\ntrue returned\nfalse\nfactory\npointer\nfalse returned\n"
    } else {
        b"zero\nzero returned\ntrue\ntrue returned\nfalse\nfalse returned\n"
    };
    assert_success(&Command::new(output).output().unwrap(), expected);
}
