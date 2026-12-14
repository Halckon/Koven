//! A loop must not grow the stack once per iteration.
//!
//! Each fixture runs two million iterations of a shape that used to place a
//! stack slot inside the loop body: a borrowed argument, a capturing closure
//! call, and an enum payload. At 16 bytes per iteration that overflows the
//! default 8 MiB stack well before the loop ends; with every slot in the
//! function entry block the programs finish and print their total.
use super::bounded_iteration_run as bounded_run;

use super::{OsStr, TestDirectory, fs, run};

fn assert_loop_finishes(source_text: &str, expected: &[u8]) {
    let directory = TestDirectory::create();
    let source = directory.join("loop.ko");
    let executable = directory.join("loop");
    fs::write(&source, source_text).unwrap();
    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        executable.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(0), "{built:?}");
    let launched = bounded_run::run(&executable);
    assert_eq!(launched.status.code(), Some(0), "{launched:?}");
    assert_eq!(launched.stdout, expected);
    assert!(launched.stderr.is_empty(), "{launched:?}");
}

#[test]
fn borrowed_argument_in_a_long_loop_keeps_one_stack_slot() {
    assert_loop_finishes(
        include_str!("../fixtures/loop-stack-slots/borrowed_argument.ko"),
        b"32000000\n",
    );
}

#[test]
fn closure_environment_in_a_long_loop_keeps_one_stack_slot() {
    assert_loop_finishes(
        include_str!("../fixtures/loop-stack-slots/closure_environment.ko"),
        b"6000000\n",
    );
}

#[test]
fn enum_payload_in_a_long_loop_keeps_one_stack_slot() {
    assert_loop_finishes(
        include_str!("../fixtures/loop-stack-slots/enum_payload.ko"),
        b"6000000\n",
    );
}
