//! SPEC-1330：容器缓冲区的唯一释放，以真实原生可执行文件验收。
use super::{
    UnitSource,
    boxed_enum_tests::{assert_success, lower_to_llvm, run_counted_allocations},
};

/// 计数器在进程结束时要求每次分配恰好释放一次：漏放、重复释放或释放 sentinel 都会失败。
fn assert_each_allocation_released(case: &str, source: &str, allocations: usize, stdout: &[u8]) {
    let run = run_counted_allocations(&lower_to_llvm(case, source), allocations);
    assert!(run.status.success(), "{case}: {run:?}");
    assert_success(&run, stdout);
}

#[test]
fn emptied_mutable_list_still_releases_its_buffer_once() {
    for (case, body, allocations) in [
        ("clear.ko", "var l = mutableListOf(1, 2); l.clear()", 1),
        (
            "remove-last.ko",
            "var l = mutableListOf(1, 2); val a = l.removeLast(); val b = l.removeLast()",
            1,
        ),
        (
            "remove-at-first.ko",
            "var l = mutableListOf(1, 2); val a = l.removeAt(0); val b = l.removeFirst()",
            1,
        ),
        (
            "insert-remove.ko",
            "var l = MutableList<Int>(); l.insertAt(0, 5); val a = l.removeFirst()",
            1,
        ),
        // 移空后复用原缓冲区，不得重复分配或提前释放。
        (
            "reuse.ko",
            "var l = mutableListOf(1, 2); l.clear(); l.add(3)",
            1,
        ),
        // 第五次 add 换用新缓冲区；旧缓冲区在扩容时释放，新缓冲区移空后由析构释放。
        (
            "grown.ko",
            "var l = MutableList<Int>(); l.add(1); l.add(2); l.add(3); l.add(4); l.add(5); l.clear()",
            2,
        ),
        // 赋值析构旧值，随后的空容器没有分配，不得释放 sentinel。
        (
            "replaced.ko",
            "var l = mutableListOf(1); l.clear(); l = MutableList<Int>()",
            1,
        ),
        (
            "moved.ko",
            "var l = mutableListOf(1); l.clear(); val other = l",
            1,
        ),
    ] {
        let source = format!("fun entry(): Unit {{ {body}; println(\"done\") }}");
        assert_each_allocation_released(case, &source, allocations, b"done\n");
    }
}

#[test]
fn emptied_list_of_owners_and_returned_empty_list_release_every_allocation() {
    assert_each_allocation_released(
        "owners.ko",
        r#"
class Token(val label: String) { deinit() { println(this.label) } }
fun drained(): MutableList<Int> { var l = mutableListOf(1, 2); l.clear(); return l }
fun entry(): Unit {
    var tokens = mutableListOf(Token("a"), Token("b"))
    val b = tokens.removeLast()
    val a = tokens.removeAt(0)
    val empty = drained()
    if (tokens.size == 0 && empty.size == 0) { println("empty") }
}
"#,
        4,
        b"empty\na\nb\n",
    );
}

#[test]
fn emptied_map_releases_its_buckets_once() {
    assert_each_allocation_released(
        "map.ko",
        "fun entry(): Unit { var m = mutableMapOf<Int, Int>(); m.put(1, 2); \
         val gone = m.remove(1); if (m.size == 0) { println(\"empty\") } }",
        1,
        b"empty\n",
    );
}
