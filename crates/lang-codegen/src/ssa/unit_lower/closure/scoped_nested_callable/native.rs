//! Test-only probes in the verified renderer output; no Koven source changes.
use crate::ssa::model::{FunctionId, Program, SsaTypeId};

pub(super) fn assert_native_lifetimes(
    program: &Program,
    entry: FunctionId,
    reader: FunctionId,
    wrapper_type: SsaTypeId,
    rooted: bool,
) {
    use crate::native_tests::TestDirectory;
    use std::{fs, process::Command};

    let module = program.module(entry.module()).unwrap();
    let symbol = |id: FunctionId| {
        let name = &module.function(id).unwrap().name;
        assert!(!name.contains(['"', '\\']));
        format!("f{}.{}", id.index(), name)
    };
    let main = symbol(entry);
    let reader = [
        format!("@\"{}\"(", symbol(reader)),
        format!("@{}(", symbol(reader)),
    ];
    let drop_wrapper = format!("@koven.drop.t{}(", wrapper_type.index());
    let ir = crate::llvm::render_verified_program(program).expect("normal verified LLVM");
    let mut monitored = String::new();
    let (mut in_reader, mut in_drop, mut read_probes, mut drop_probes) = (false, false, 0, 0);
    for line in ir.lines() {
        if line.starts_with("define ") {
            in_reader = reader.iter().any(|needle| line.contains(needle));
            in_drop = line.contains(&drop_wrapper);
        }
        if line == "}" {
            in_reader = false;
            in_drop = false;
        }
        if line.trim() == "ret void" {
            if in_reader {
                monitored.push_str("  call void @test_reader_return()\n");
                read_probes += 1;
            }
            if in_drop {
                monitored.push_str("  call void @test_wrapper_dropped()\n");
                drop_probes += 1;
            }
        }
        monitored.push_str(line);
        monitored.push('\n');
    }
    assert_eq!((read_probes, drop_probes), (1, 1));
    assert!(monitored.contains("@malloc(") && monitored.contains("@free("));
    let monitored = monitored
        .replace("@malloc(", "@test_alloc(")
        .replace("@free(", "@test_release(");
    let monitored = format!(
        "{monitored}\ndeclare void @test_reader_return()\ndeclare void @test_wrapper_dropped()\n\
         define void @test_drive() {{\nentry:\n  call void @\"{main}\"()\n  ret void\n}}\n"
    );
    let dir = TestDirectory::create();
    let input = dir.join("nested.ll");
    let hooks = dir.join("lifetime.c");
    let executable = dir.join("nested");
    fs::write(&input, monitored).unwrap();
    fs::write(
        &hooks,
        br#"
#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
void test_drive(void);
static void *live[24];
static size_t sizes[24];
static unsigned made, released, roots, providers, reads, wrappers;
static unsigned live_owned_with(int32_t expected) {
    unsigned total = 0;
    for (unsigned i = 0; i < made; ++i) {
        if (live[i] && sizes[i] == sizeof(int32_t)) {
            int32_t value = 0;
            memcpy(&value, live[i], sizeof value);
            total += value == expected;
        }
    }
    return total;
}
void *test_alloc(size_t n) {
    assert(made < 24);
    void *p = malloc(n);
    assert(p != NULL);
    for (unsigned i = 0; i < made; ++i) assert(live[i] != p);
    live[made] = p;
    sizes[made++] = n;
    return p;
}
void test_reader_return(void) {
    assert(roots == 1 && wrappers == 1 && reads == 0);
    assert(live_owned_with(2) == 1);
    ++reads;
}
void test_wrapper_dropped(void) {
    assert(roots == 1 && wrappers < 2 && reads == wrappers);
    assert(live_owned_with(2) == 1);
    ++wrappers;
}
void test_release(void *p) {
    if (!p) return;
    unsigned i = 0;
    while (i < made && live[i] != p) ++i;
    assert(i != made);
    if (sizes[i] == sizeof(int32_t)) {
        int32_t value = 0;
        memcpy(&value, p, sizeof value);
        assert((roots == 0 && value == 1 && reads == 0 && wrappers == 0) ||
               (roots == 1 && value == 2 && reads == 1 && wrappers == 2));
        ++roots;
    } else if (sizes[i] == 2 * sizeof(int32_t)) {
        int32_t values[2];
        memcpy(values, p, sizeof values);
        assert(values[0] == 1 && values[1] == 2);
        assert(roots == 2 && reads == 1 && wrappers == 2 && providers == 0);
        ++providers;
    }
    live[i] = NULL;
    ++released;
    free(p);
}
int main(void) {
    test_drive();
    assert(roots == 2 && wrappers == 2 && reads == 1 && providers == 1);
    assert(made == released);
    puts("zero: root only; two rounds: prior drop, reader, final drop, root, provider");
    return 0;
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
    assert_eq!(
        output.stdout,
        b"zero: root only; two rounds: prior drop, reader, final drop, root, provider\n",
    );
}
