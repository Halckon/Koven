//! SPEC-1330：容器缓冲区的唯一释放与 size 上限，均以真实原生可执行文件验收。
use super::{
    UnitSource,
    boxed_enum_tests::{assert_success, lower_to_llvm, run_counted_allocations},
    string_length_tests::run_probe,
};
use lang_frontend::name_resolution::SymbolKind;
use std::os::unix::process::ExitStatusExt;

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

/// 只导出被测函数以便 C 侧传入合成 header；函数体与检查保持生产代码原样。
fn exported(source: &str, name: &str) -> String {
    let analysis = UnitSource::analyze("limit.ko", source).expect("source must pass admission");
    let (program, entry) = analysis
        .lower_entry(analysis.declaration(name, SymbolKind::Function))
        .expect("probe function lowers");
    let function = program
        .module(entry.module())
        .unwrap()
        .function(entry)
        .unwrap();
    let symbol = format!("f{}.{}", entry.index(), function.name);
    let llvm = crate::llvm::render_verified_program(&program)
        .unwrap()
        .replace(&format!("@{symbol}("), "@probe_target(")
        .replace("@malloc(", "@probe_malloc(");
    let line = llvm
        .lines()
        .find(|line| line.starts_with("define internal ") && line.contains("@probe_target("))
        .expect("exactly the selected function is defined")
        .to_owned();
    llvm.replace(&line, &line.replacen("define internal ", "define ", 1))
}

fn assert_size_overflow(run: &std::process::Output) {
    assert_eq!(run.status.signal(), Some(6), "{run:?}");
    assert!(run.stderr.starts_with(b"abort: size overflow\n"), "{run:?}");
}

#[test]
fn list_growth_aborts_before_size_exceeds_int_maximum() {
    // C 侧不分配元素：上限前一项须走到扩容分配（42），已达上限须在分配与写入前终止。
    // "spare" 复现真实路径：倍增得到的 capacity 大于 Int 上限，因此不会再经过扩容分支。
    const LIMITS: &str = r#"
#include <stddef.h>
#include <stdlib.h>
void *probe_malloc(size_t size) { (void)size; _Exit(42); }
static size_t length(char c) { return c == 'b' ? 2147483646u : 2147483647u; }
static size_t capacity(char c) { return c == 's' ? 2147483648u : length(c); }
"#;
    let append = exported(
        "fun push(inout list: MutableList<Int>): Unit { list.add(7) }",
        "push",
    );
    let append_shim = format!(
        "{LIMITS}struct list {{ void *buffer; size_t length, capacity; }};\n\
         extern void probe_target(struct list *);\n\
         int main(int argc, char **argv) {{ (void)argc; char c = argv[1][0];\n\
         struct list l = {{0, length(c), capacity(c)}}; probe_target(&l); return 90; }}\n"
    );
    let insert = exported(
        "fun insert(own list: MutableList<Int>, index: Int): MutableList<Int> \
         { var l = list; l.insertAt(index, 7); return l }",
        "insert",
    );
    // LLVM 按标量逐个传递 header 字段；Int 形参经只读引用传入。
    let insert_shim = format!(
        "{LIMITS}extern void probe_target(void *, size_t, size_t, const int *);\n\
         int main(int argc, char **argv) {{ (void)argc; char c = argv[1][0]; int index = 0;\n\
         probe_target(0, length(c), capacity(c), &index); return 90; }}\n"
    );
    for (llvm, shim) in [(&append, &append_shim), (&insert, &insert_shim)] {
        let accepted = run_probe(llvm, shim, "boundary");
        assert_eq!(accepted.status.code(), Some(42), "{accepted:?}");
        for case in ["full", "spare"] {
            assert_size_overflow(&run_probe(llvm, shim, case));
        }
    }
}

#[test]
fn map_growth_aborts_at_int_maximum_but_overwrite_does_not() {
    let llvm = exported(
        "fun store(inout map: MutableMap<Int, Int>, key: Int): Unit { map.put(key, 1) }",
        "store",
    );
    // 先真实写入键 3，再把 size 改到上限附近；墓碑取补数，使负载因子之和回绕为很小的值，
    // 从而不触发数 GB 的 rehash，只检验提交 size 前的判定。
    let shim = r#"
#include <stddef.h>
#include <stdlib.h>
struct map { void *buckets; size_t size, capacity, tombstones, first, last; };
extern void probe_target(struct map *, const int *);
void *probe_malloc(size_t size) { (void)size; _Exit(42); }
int main(int argc, char **argv) {
    (void)argc;
    char c = argv[1][0];
    struct map m = {calloc(16, 64), 0, 16, 0, (size_t)-1, (size_t)-1};
    int present = 3, absent = 4;
    probe_target(&m, &present);
    if (m.size != 1) return 91;
    size_t size = c == 'b' ? 2147483646u : 2147483647u;
    m.size = size;
    m.tombstones = (size_t)0 - size;
    probe_target(&m, c == 'o' ? &present : &absent);
    return m.size == 2147483647u ? 0 : 92;
}
"#;
    for case in ["boundary", "overwrite"] {
        let run = run_probe(&llvm, shim, case);
        assert!(run.status.success(), "{case}: {run:?}");
    }
    assert_size_overflow(&run_probe(&llvm, shim, "full"));
}
