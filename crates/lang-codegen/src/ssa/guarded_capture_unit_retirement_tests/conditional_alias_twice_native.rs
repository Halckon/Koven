use super::{ORIGINAL, UnitSource};
use crate::native_tests::{
    TestDirectory,
    boxed_enum_tests::{assert_success, write_counted_allocations},
};
use std::{fs::OpenOptions, io::Write, process::Command};

#[test]
fn selected_backing_is_live_at_both_calls_and_released_before_return() {
    let visible = ORIGINAL
        .replace(
            "fun read(xs: List<Int>) {}",
            "fun read(xs: List<Int>) { if (xs[0] == 7) { println(\"left\") } else { println(\"right\") } }",
        )
        .replace("val used = chosen()", "val first = chosen()\nval used = chosen()");
    let executable = format!(
        "{visible}\nfun entry(): Unit {{ run(listOf(7), listOf(9), true); println(\"returned\"); run(listOf(7), listOf(9), false); println(\"returned\") }}"
    );
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("twice-alias-native.ko", &executable)
        } else {
            UnitSource::analyze("twice-alias-native.ko", &executable)
        }
        .unwrap();
        let llvm = unit.lower_to_llvm();
        let directory = TestDirectory::create();
        let ir = directory.join("twice-alias.ll");
        let counter = directory.join("twice-alias.c");
        let entry = directory.join("twice-alias");
        write_counted_allocations(
            &crate::test_support::hook_writes(&llvm, "counted_write"),
            4,
            Some(&[1, 0, 2, 3]),
            &ir,
            &counter,
        );
        OpenOptions::new()
            .append(true)
            .open(&counter)
            .unwrap()
            .write_all(
                br#"
#include <string.h>
#include <unistd.h>

static int observations, returns;

ssize_t counted_write(int fd, const void *bytes, size_t size) {
    if (fd == STDOUT_FILENO) {
        int left = size == sizeof("left") - 1 && !memcmp(bytes, "left", size);
        int right = size == sizeof("right") - 1 && !memcmp(bytes, "right", size);
        if (left || right) {
            assert(returns < 2 && observations / 2 == returns);
            assert(left == (returns == 0));
            assert(allocations == 2 * returns + 2 && releases == 2 * returns + 1);
            assert(live[left ? 0 : 3] && !live[left ? 1 : 2]);
            ++observations;
        }
        if (size == sizeof("returned") - 1 && !memcmp(bytes, "returned", size)) {
            assert(returns < 2 && observations == 2 * returns + 2);
            assert(releases == observations);
            assert(!live[2 * returns] && !live[2 * returns + 1]);
            ++returns;
        }
    }
    return write(fd, bytes, size);
}

__attribute__((destructor)) static void verify_two_observations_per_call(void) {
    assert(observations == 4 && returns == 2);
}
"#,
            )
            .unwrap();
        let linked = Command::new(crate::test_support::ir_clang())
            .arg(&ir)
            .arg(&counter)
            .arg("-o")
            .arg(&entry)
            .output()
            .unwrap();
        assert!(linked.status.success(), "{linked:?}");
        assert_success(
            &Command::new(entry).output().unwrap(),
            b"left\nleft\nreturned\nright\nright\nreturned\n",
        );
    }
}
