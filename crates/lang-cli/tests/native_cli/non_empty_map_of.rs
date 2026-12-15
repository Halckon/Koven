//! SPEC-0968：非空 `mapOf(p1, ..., pn)` / `mutableMapOf(...)`（Guide v0.87）的 Phase 2 定型与所有权准入。
//! 原生 lowering 需要 Refine 层把 `Pair` 拆为键值并逐个插入（E3 范围），本片只交付前端；
//! 构建必须以 UnsupportedNode 结构化失败，不能把实参当作空 Map 静默丢弃。
use std::{ffi::OsStr, fs};

use super::{TestDirectory, run};

/// 对单文件执行 `kovenc check`，返回 (退出码, stderr)。
fn check(program: &str) -> (Option<i32>, String) {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    fs::write(&source, program).expect("source write");
    let checked = run([OsStr::new("check"), source.as_os_str()]);
    (
        checked.status.code(),
        String::from_utf8_lossy(&checked.stderr).into_owned(),
    )
}

fn assert_accepted(program: &str) {
    let (code, stderr) = check(program);
    assert_eq!(code, Some(0), "{stderr}");
}

fn assert_rejected_with(program: &str, diagnostic: &str) {
    let (code, stderr) = check(program);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(
        stderr.contains(diagnostic),
        "expected {diagnostic}: {stderr}"
    );
    assert!(!stderr.contains("internal"), "{stderr}");
}

/// 无 expected 时由首个 `Pair` 定型；之后可作为 `Map<String, Int>` 使用。
#[test]
fn first_pair_types_the_map_without_context() {
    assert_accepted(
        r#"fun main(): Unit {
    val ages = mapOf("ann" to 31, "bob" to 27)
    val typed: Map<String, Int> = ages
    println("${typed.size}")
}
"#,
    );
}

/// expected `Map<K, V>` 流入直接写出的 `a to b`：整数字面量定型为 Long，可空值接受 null。
#[test]
fn expected_map_type_flows_into_each_pair() {
    assert_accepted(
        r#"fun main(): Unit {
    val big: Map<String, Long> = mapOf("a" to 1, "b" to 2)
    var maybe: MutableMap<String, Int?> = mutableMapOf("x" to null, "y" to 3)
    maybe.put("z", 4)
    println("${big.size} ${maybe.size}")
}
"#,
    );
}

/// 已构造的 `Pair` 实参按值移入，之后再用报移动后使用。
#[test]
fn pair_arguments_are_moved_into_the_map() {
    let (code, stderr) = check(
        r#"fun main(): Unit {
    val entry = "k" to "v"
    val m = mapOf(entry)
    println(entry.first)
    println("${m.size}")
}
"#,
    );
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.contains("moved"), "{stderr}");
}

/// 无 expected 时其余实参必须与首个 `Pair` 同型，不求公共父类型。
#[test]
fn later_pairs_must_match_the_first_pair_type() {
    assert_rejected_with(
        r#"fun main(): Unit {
    val m = mapOf("a" to 1, "b" to "two")
    println("${m.size}")
}
"#,
        "L0084",
    );
}

/// 键类型不满足 Hashable 报 L0161。
#[test]
fn non_hashable_key_is_rejected() {
    assert_rejected_with(
        r#"class Box(val v: Int)
fun main(): Unit {
    val m = mapOf(Box(1) to 1)
    println("${m.size}")
}
"#,
        "L0161",
    );
}

/// 实参不是 `Pair` 时报类型不匹配；首个 `Pair` 的分量是无上下文 `null` 时由操作数报 L0083，
/// 不再级联 L0126。
#[test]
fn non_pair_and_untyped_null_first_pair_are_rejected() {
    assert_rejected_with(
        r#"fun main(): Unit {
    val m = mapOf(1)
    println("${m.size}")
}
"#,
        "L0084",
    );
    assert_rejected_with(
        r#"fun main(): Unit {
    val m = mapOf("a" to null)
    println("${m.size}")
}
"#,
        "L0083",
    );
    let (_, stderr) = check(
        r#"fun main(): Unit {
    val m = mapOf("a" to null)
    println("${m.size}")
}
"#,
    );
    assert!(!stderr.contains("L0126"), "{stderr}");
}

/// 原生构建尚未接通：必须结构化拒绝，不得当作空 Map 静默丢弃实参。
#[test]
fn native_build_reports_unsupported_instead_of_dropping_entries() {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    fs::write(
        &source,
        r#"fun main(): Unit {
    val m = mapOf("a" to 1)
    println("${m.size}")
}
"#,
    )
    .expect("source write");
    let output = directory.join("out");
    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        output.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(2), "{built:?}");
    let stderr = String::from_utf8_lossy(&built.stderr);
    assert!(stderr.contains("UnsupportedNode"), "{built:?}");
    assert!(!stderr.contains("InvalidModel"), "{built:?}");
}

/// 显式类型实参与泛型上下文：`own` 形参按值移入 Pair，再移入 Map。
#[test]
fn explicit_type_arguments_and_generic_context_are_accepted() {
    assert_accepted(
        r#"fun <K : Hashable, V> single(own k: K, own v: V): Map<K, V> = mapOf(k to v)
fun main(): Unit {
    val explicit = mapOf<String, Long>("a" to 1, "b" to 2)
    val generic = single("a", 1)
    println("${explicit.size} ${generic.size}")
}
"#,
    );
}

/// 后一个实参中的 `?` 提前返回：前面已形成的 Pair 由所有权规划清理，检查通过。
#[test]
fn question_mark_in_a_later_entry_is_accepted() {
    assert_accepted(
        r#"fun f(own r: Result<Int, String>): Result<Int, String> {
    val m = mapOf("a".clone() to 1, "b".clone() to r?)
    return Ok(m.size)
}
fun main(): Unit {
    val ignored = f(Ok(1))
}
"#,
    );
}
