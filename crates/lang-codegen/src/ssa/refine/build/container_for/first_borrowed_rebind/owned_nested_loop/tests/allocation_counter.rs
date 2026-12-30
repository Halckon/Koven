//! Native allocator oracle for selected closure generations.

pub(super) fn run_counted_selected_generations(ir: &str) {
    use crate::native_tests::{TestDirectory, boxed_enum_tests::assert_success};
    let directory = TestDirectory::create();
    let input = directory.join("nested-owned-carrier.ll");
    let counter = directory.join("nested-owned-carrier-counter.c");
    let output = directory.join("nested-owned-carrier");
    assert!(ir.contains("@malloc(") && ir.contains("@free(") && ir.contains("@write("));
    std::fs::write(
        &input,
        crate::test_support::hook_writes(
            &ir.replace("@malloc(", "@counted_malloc(")
                .replace("@free(", "@counted_free("),
            "counted_write",
        ),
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
