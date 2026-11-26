use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
use lang_frontend::name_resolution::SymbolKind;

#[test]
fn exact_default_prior_current_has_three_verified_exhaustion_roles() {
    let source = r#"fun read(xs: List<Int>) {}
fun run(flags: List<Boolean>) {
            var f: move () -> Unit = move {}
            var g: move () -> Unit = move {}
            for (_ in flags) {
                val prior = f
                val xs = listOf(1)
                block { g = prior }
                block { f = move { read(xs) } }
            }
            val first = g()
            val second = f()
        }"#;
    let native = source.replacen(
        "fun read(xs: List<Int>) {}",
        r#"fun read(xs: List<Int>) { if (xs[0] == 1) { println("read") } }"#,
        1,
    ) + r#"
fun entry(): Unit {
    println("zero"); run(listOf<Boolean>())
    println("one"); run(listOf(true))
    println("three"); run(listOf(true,false,true))
}
"#;
    for rooted in [false, true] {
        for (text, native) in [(source, false), (native.as_str(), true)] {
            let unit = if rooted {
                UnitSource::analyze_rooted("prior-current.ko", text)
            } else {
                UnitSource::analyze("prior-current.ko", text)
            }
            .unwrap();
            unit.assert_frontend_clean();
            let run = unit.declaration("run", SymbolKind::Function);
            let entry = if native {
                unit.declaration("entry", SymbolKind::Function)
            } else {
                run
            };
            let result = unit.lower_entry(entry);
            let (program, entry) = result.unwrap();
            crate::ssa::verify::verify_program(&program).unwrap();
            if native {
                let ir = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
                check_native_roles(&ir);
            } else {
                crate::llvm::render_verified_program(&program).unwrap();
            }
        }
        let near = source.replace("val second = f()", "val second = f()\nval again = f()");
        let unit = if rooted {
            UnitSource::analyze_rooted("prior-current-near.ko", &near)
        } else {
            UnitSource::analyze("prior-current-near.ko", &near)
        }
        .unwrap();
        unit.assert_frontend_clean();
        assert!(
            unit.lower_entry(unit.declaration("run", SymbolKind::Function))
                .is_err()
        );
    }
}

fn check_native_roles(ir: &str) {
    use crate::native_tests::{TestDirectory, boxed_enum_tests::assert_success};
    let dir = TestDirectory::create();
    let input = dir.join("prior-current.ll");
    let counter = dir.join("prior-current.c");
    let output = dir.join("prior-current");
    assert!(ir.contains("@malloc(") && ir.contains("@free(") && ir.contains("@write("));
    std::fs::write(
        &input,
        ir.replace("@malloc(", "@marked_malloc(")
            .replace("@free(", "@marked_free(")
            .replace("@write(", "@marked_write("),
    )
    .unwrap();
    std::fs::write(
        &counter,
        br#"
#include <assert.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
static void *live[6];
static int makes, frees, reads, phase;
static const size_t bytes[] = {1, 4, 3, 4, 4, 4};
static const int order[] = {1, 0, 3, 4, 5, 2};
void *marked_malloc(size_t size) {
    assert(makes < 6 && size == bytes[makes]);
    assert(phase == (makes < 2 ? 2 : 3));
    void *ptr = malloc(size);
    assert(ptr);
    for (int i=0;i<makes;i++) assert(live[i] != ptr);
    live[makes++] = ptr;
    return ptr;
}
void marked_free(void *ptr) {
    assert(frees < 6 && live[order[frees]] == ptr && ptr);
    if (frees == 2) assert(makes == 6 && reads == 1 && live[4] && live[5]);
    if (frees == 3) assert(reads == 2 && live[5]);
    if (frees == 4) assert(reads == 3 && !live[4]);
    live[order[frees++]] = NULL;
    free(ptr);
}
ssize_t marked_write(int fd,const void *data,size_t size) {
    if (fd == STDOUT_FILENO && size == 4 && !memcmp(data,"zero",size))
        assert(phase++ == 0 && makes == 0 && reads == 0 && frees == 0);
    if (fd == STDOUT_FILENO && size == 3 && !memcmp(data,"one",size))
        assert(phase++ == 1 && makes == 0 && reads == 0 && frees == 0);
    if (fd == STDOUT_FILENO && size == 5 && !memcmp(data,"three",size))
        assert(phase++ == 2 && makes == 2 && reads == 1 && frees == 2);
    if (fd == STDOUT_FILENO && size == 4 && !memcmp(data,"read",size)) {
        if (reads == 0) assert(phase == 2 && live[0] && live[1] && frees == 0);
        else if (reads == 1) assert(phase == 3 && frees == 3 && !live[3] && live[4] && live[5]);
        else if (reads == 2) assert(phase == 3 && frees == 4 && !live[4] && live[5]);
        else abort();
        reads++;
    }
    return write(fd,data,size);
}
__attribute__((destructor)) static void check(void) {
    assert(makes == 6 && frees == 6 && reads == 3 && phase == 3);
    for(int i=0;i<6;i++) assert(!live[i]);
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
    assert_success(
        &std::process::Command::new(output).output().unwrap(),
        b"zero\none\nread\nthree\nread\nread\n",
    );
}
