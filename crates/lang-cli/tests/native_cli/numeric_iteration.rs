//! Ordinary numeric Range and Array iteration through public native entry points.
use super::bounded_iteration_run as bounded_run;

use super::{OsStr, TestDirectory, fs, run};

#[test]
fn single_numeric_range_iteration_executes_bounded_extremes_and_cleanup() {
    let directory = TestDirectory::create();
    let source = directory.join("range.ko");
    let executable = directory.join("range");
    fs::write(
        &source,
        include_str!("../fixtures/integer-range-iteration-0329/success.ko"),
    )
    .unwrap();
    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        executable.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(0), "{built:?}");
    assert!(
        built.stdout.is_empty() && built.stderr.is_empty(),
        "{built:?}"
    );
    let launched = bounded_run::run(&executable);
    assert_eq!(launched.status.code(), Some(0), "{launched:?}");
    assert_eq!(
        launched.stdout,
        include_bytes!("../fixtures/integer-range-iteration-0329/success.stdout")
    );
    assert!(launched.stderr.is_empty(), "{launched:?}");
    super::assert_build_entry_count(&directory.0, &executable, 2);
}

#[path = "../fixtures/factory_array_formal_return.rs"]
mod factory_array_formal_return;

#[test]
fn factory_int_array_return_copies_element_or_borrow_formal() {
    for (_, source) in factory_array_formal_return::cases() {
        // The early return visits neither marker, break visits exactly one,
        // and natural exhaustion visits both remaining elements. Removing
        // the break must change the exact native oracle.
        super::assert_both_native_entries(
            &source,
            b"make\nvalue\nmake\nvisit\nbreak\nmake\nvisit\nvisit\nexhausted\n",
        );
    }
}
