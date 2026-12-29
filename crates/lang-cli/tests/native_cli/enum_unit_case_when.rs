//! SPEC-1341：非 `Equatable` 枚举的单元 case 值条件 `E.N ->` 端到端 native 验收。
use std::{ffi::OsStr, fs};

use super::{TestDirectory, assert_both_native_entries, run};

#[test]
fn non_equatable_enum_unit_case_when_runs_end_to_end() {
    let source = r#"
class Boxed(val n: Int)

enum class E {
    Empty,
    Hold(b: Boxed)
}

enum class Multi {
    A,
    B,
    Hold(b: Boxed)
}

enum class Opt<T> {
    None,
    Some(value: T)
}

fun ownedMatch(own e: E): Int = when (e) {
    E.Empty -> 0
    is E.Hold -> e.b.n
}

fun ownedSnapshotDrop(own e: E): Int = when (e) {
    E.Empty -> 10
    is E.Hold -> 20
}

fun borrowedMatch(e: E): Int = when (e) {
    E.Empty -> 100
    is E.Hold -> e.b.n + 100
}

fun commaMatch(own m: Multi): Int = when (m) {
    Multi.A, Multi.B -> 1
    is Multi.Hold -> m.b.n
}

fun genericOwned(own o: Opt<Boxed>): Int = when (o) {
    Opt.None -> -1
    is Opt.Some -> o.value.n
}

fun genericBorrowed(o: Opt<Boxed>): Int = when (o) {
    Opt.None -> -2
    is Opt.Some -> o.value.n + 1
}

fun main(): Unit {
    println("${ownedMatch(E.Empty)} ${ownedMatch(E.Hold(Boxed(7)))}")
    println("${ownedSnapshotDrop(E.Empty)} ${ownedSnapshotDrop(E.Hold(Boxed(9)))}")
    val keepEmpty = E.Empty
    val keepHold = E.Hold(Boxed(5))
    println("${borrowedMatch(keepEmpty)} ${borrowedMatch(keepHold)}")
    val tempEmpty = when (E.Empty) {
        E.Empty -> 31
        is E.Hold -> 32
    }
    val tempHold = when (E.Hold(Boxed(1))) {
        E.Empty -> 41
        is E.Hold -> 42
    }
    println("${tempEmpty} ${tempHold}")
    println("${commaMatch(Multi.A)} ${commaMatch(Multi.B)} ${commaMatch(Multi.Hold(Boxed(8)))}")
    println("${genericOwned(Opt.None)} ${genericOwned(Opt.Some(Boxed(12)))}")
    val optNone: Opt<Boxed> = Opt.None
    val optSome = Opt.Some(Boxed(13))
    println("${genericBorrowed(optNone)} ${genericBorrowed(optSome)}")
}
"#;
    assert_both_native_entries(
        source,
        b"0 7\n10 20\n100 105\n31 42\n1 1 8\n-1 12\n-2 14\n",
    );
}

#[test]
fn non_equatable_enum_variable_selector_still_rejected() {
    let directory = TestDirectory::create();
    let source = directory.join("reject.ko");
    let executable = directory.join("reject");
    fs::write(
        &source,
        r#"
class Boxed(val n: Int)

enum class E {
    Empty,
    Hold(b: Boxed)
}

fun bad(e: E, other: E): Int = when (e) {
    other -> 1
    else -> 2
}

fun main(): Unit {
    println("${bad(E.Empty, E.Empty)}")
}
"#,
    )
    .expect("source write");

    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        executable.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(1), "{built:?}");
    let stderr = String::from_utf8_lossy(&built.stderr);
    assert!(
        stderr.contains("L0107"),
        "expected INVALID_WHEN_CONDITION (L0107), got:\n{stderr}"
    );
}
