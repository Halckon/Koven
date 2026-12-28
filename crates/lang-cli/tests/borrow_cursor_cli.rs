//! SPEC-1381：只读 `borrow var` 游标（Guide v0.101）的端到端 `kovenc run` 行为验证。

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

fn run_koven(source: &str) -> String {
    let dir = TempDir::new();
    let file = dir.path().join("main.ko");
    fs::write(&file, source).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_kovenc"))
        .current_dir(dir.path())
        .args(["run", "main.ko"])
        .output()
        .expect("kovenc run must launch");
    assert_eq!(
        out.status.code(),
        Some(0),
        "kovenc run failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    assert!(
        out.stderr.is_empty(),
        "unexpected stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("utf-8 stdout")
}

/// 空链、单节点到四节点；`break`、`continue`、提前返回；节点恰好析构一次。
#[test]
fn linked_lists_are_walked_without_copies_and_dropped_once() {
    let source = r#"
class Node(val value: Int, var next: Node?) { deinit() { println("drop ${value}") } }
class Chain(var head: Node?, var count: Int) { deinit() { println("drop chain") } }

fun build(n: Int): Chain {
    val chain = Chain(null, 0)
    var i = n
    while (i > 0) {
        val rest = replace(&chain.head, null)
        chain.head = Node(i, rest)
        chain.count = chain.count + 1
        i = i - 1
    }
    return chain
}

fun sum(list: Chain): Int {
    var total = 0
    borrow var cur: Node? = list.head
    while (true) {
        if (cur == null) {
            break
        }
        borrow val node = cur
        total = total + node.value
        cur = node.next
    }
    return total
}

fun count(list: Chain): Int {
    var n = 0
    borrow var cur = list.head
    while (cur != null) {
        n = n + 1
        cur = cur.next
    }
    return n
}

fun find(list: Chain, wanted: Int): Boolean {
    borrow var cur = list.head
    while (cur != null) {
        if (cur.value == wanted) {
            return true
        }
        cur = cur.next
    }
    return false
}

fun firstAbove(list: Chain, limit: Int): Int {
    var found = -1
    borrow var cur = list.head
    while (cur != null) {
        borrow val node = cur
        cur = node.next
        if (node.value <= limit) {
            continue
        }
        found = node.value
        break
    }
    return found
}

fun main() {
    var n = 0
    while (n < 5) {
        val chain = build(n)
        println("n=${n} sum=${sum(chain)} count=${count(chain)} f2=${find(chain, 2)} a1=${firstAbove(chain, 1)}")
        n = n + 1
    }
    println("end")
}
"#;
    assert_eq!(
        run_koven(source).lines().collect::<Vec<_>>(),
        [
            "n=0 sum=0 count=0 f2=false a1=-1",
            "drop chain",
            "n=1 sum=1 count=1 f2=false a1=-1",
            "drop chain",
            "drop 1",
            "n=2 sum=3 count=2 f2=true a1=2",
            "drop chain",
            "drop 1",
            "drop 2",
            "n=3 sum=6 count=3 f2=true a1=2",
            "drop chain",
            "drop 1",
            "drop 2",
            "drop 3",
            "n=4 sum=10 count=4 f2=true a1=2",
            "drop chain",
            "drop 1",
            "drop 2",
            "drop 3",
            "drop 4",
            "end",
        ]
    );
}

/// 自有局部、own 与 Inout 根：提前返回后析构，最后一次使用后可以改写根。
#[test]
fn owned_and_inout_roots_thaw_after_the_last_use() {
    let source = r#"
class Node(val value: Int, var next: Node?) { deinit() { println("drop ${value}") } }
class Chain(var head: Node?, var other: Node?) { deinit() { println("drop chain") } }

fun localRoot(stop: Int): Int {
    val list = Chain(Node(1, Node(2, Node(3, null))), Node(9, null))
    borrow var cur = list.head
    while (cur != null) {
        if (cur.value == stop) {
            println("stop ${stop}")
            return cur.value
        }
        cur = cur.next
    }
    println("walked")
    cur = list.other
    if (cur != null) { println("other ${cur.value}") }
    return 0
}

fun thaw(): Int {
    var list = Chain(Node(1, Node(2, null)), null)
    var total = 0
    borrow var cur = list.head
    while (cur != null) {
        total = total + cur.value
        cur = cur.next
    }
    println("thaw")
    list.head = null
    println("cleared")
    list.head = Node(7, null)
    return total
}

fun consumed(own list: Chain): Int {
    var total = 0
    borrow var cur = list.head
    while (cur != null) {
        total = total + cur.value
        cur = cur.next
    }
    println("last use")
    return total
}

fun mutate(inout list: Chain): Unit {
    var last = 0
    borrow var cur = list.head
    while (cur != null) {
        last = cur.value
        cur = cur.next
    }
    list.other = Node(last + 10, null)
}

fun main() {
    println("${localRoot(2)}")
    println("${localRoot(8)}")
    println("${thaw()}")
    println("${consumed(Chain(Node(4, Node(5, null)), null))}")
    var list = Chain(Node(1, Node(2, null)), Node(3, null))
    mutate(&list)
    mutate(&list)
    println("end")
}
"#;
    assert_eq!(
        run_koven(source).lines().collect::<Vec<_>>(),
        [
            "stop 2",
            "drop chain",
            "drop 9",
            "drop 1",
            "drop 2",
            "drop 3",
            "2",
            "walked",
            "other 9",
            "drop chain",
            "drop 9",
            "drop 1",
            "drop 2",
            "drop 3",
            "0",
            "thaw",
            "drop 1",
            "drop 2",
            "cleared",
            "drop chain",
            "drop 7",
            "3",
            "last use",
            "drop chain",
            "drop 4",
            "drop 5",
            "9",
            "drop 3",
            "drop 12",
            "end",
            "drop chain",
            "drop 12",
            "drop 1",
            "drop 2",
        ]
    );
}

/// 树的单侧下降，含一轮内两次换绑。
#[test]
fn trees_are_searched_by_single_sided_descent() {
    let source = r#"
class Tree(val key: Int, val name: String, var left: Tree?, var right: Tree?)

fun contains(root: Tree?, key: Int): Boolean {
    borrow var cur = root
    while (cur != null) {
        if (cur.key == key) {
            return true
        }
        if (key < cur.key) {
            cur = cur.left
        } else {
            cur = cur.right
        }
    }
    return false
}

fun depth(root: Tree?, key: Int): Int {
    borrow var cur = root
    var steps = 0
    loop {
        if (cur == null) { return -1 }
        borrow val node = cur
        if (node.key == key) { return steps }
        steps = steps + 1
        cur = node.left
        if (key > node.key) { cur = node.right }
    }
}

fun largest(root: Tree): Int {
    borrow var cur = root.right
    var best = root.key
    while (cur != null) {
        best = cur.key
        cur = cur.right
    }
    return best
}

fun main() {
    val tree = Tree(8, "root", Tree(3, "a", Tree(1, "b", null, null), Tree(6, "c", null, null)), Tree(10, "d", null, Tree(14, "e", null, null)))
    for (key in 0..15) {
        if (contains(tree, key)) { println("${key} at ${depth(tree, key)}") }
    }
    println("${largest(tree)}")
    println("${depth(tree, 7)}")
}
"#;
    assert_eq!(
        run_koven(source).lines().collect::<Vec<_>>(),
        [
            "1 at 2", "3 at 1", "6 at 2", "8 at 0", "10 at 1", "14 at 2", "14", "-1",
        ]
    );
}

/// 只读与 mutating receiver 的隐式和显式字段。
#[test]
fn receiver_fields_are_walked_from_shared_and_mutating_methods() {
    let source = r#"
class Node(val value: Int, var next: Node?) { deinit() { println("drop ${value}") } }
class Holder(var head: Node?, var tail: Node?, var count: Int) {
    fun sum(): Int {
        var total = 0
        borrow var cur = head
        while (cur != null) {
            total = total + cur.value
            cur = cur.next
        }
        cur = this.tail
        while (cur != null) {
            total = total + cur.value
            cur = cur.next
        }
        return total
    }
    inout fun refresh(): Unit {
        var n = 0
        borrow var cur = head
        while (cur != null) {
            n = n + 1
            cur = cur.next
        }
        borrow var last = this.tail
        while (last != null) {
            n = n + 10
            last = last.next
        }
        this.count = n
        head = null
    }
}

fun main() {
    var holder = Holder(Node(1, Node(2, null)), Node(5, null), 0)
    println("${holder.sum()}")
    holder.refresh()
    println("${holder.count}")
}
"#;
    assert_eq!(
        run_koven(source).lines().collect::<Vec<_>>(),
        ["8", "drop 1", "drop 2", "12", "drop 5",]
    );
}

/// 嵌套循环、循环体内声明、零次执行、旧别名、Copyable 存储、同根的两个游标。
#[test]
fn aliases_and_sibling_cursors_keep_their_own_loans() {
    let source = r#"
class Node(val value: Int, var next: Node?)
class Chain(var head: Node?, var other: Node?)

fun grid(list: Chain, rounds: Int): Int {
    var total = 0
    var i = 0
    while (i < rounds) {
        borrow var cur = list.head
        while (cur != null) {
            borrow var inner = cur.next
            while (inner != null) {
                total = total + inner.value
                inner = inner.next
            }
            cur = cur.next
        }
        i = i + 1
    }
    return total
}

fun zero(list: Chain): Int {
    borrow var cur = list.head
    while (false) { cur = list.other }
    if (cur == null) { return -1 }
    return cur.value
}

fun alias(list: Chain): Int {
    borrow var cur = list.head
    borrow val old = cur
    cur = list.other
    var total = 0
    if (old != null) { total = total + old.value }
    if (cur != null) { total = total + cur.value * 100 }
    return total
}

fun scalar(node: Node, other: Node): Int {
    borrow var n: Int = node.value
    n = node.value
    return n + other.value
}

fun two(list: Chain): Int {
    borrow var slow = list.head
    borrow var fast = list.head
    while (true) {
        if (fast == null) { break }
        fast = fast.next
        if (fast == null) { break }
        fast = fast.next
        if (slow != null) { slow = slow.next }
    }
    if (slow == null) { return -1 }
    return slow.value
}

fun nullable(node: Node?): Int {
    borrow var cur = node
    var last = -1
    while (cur != null) { last = cur.value; cur = cur.next }
    return last
}

fun viaWhen(list: Chain): Int {
    var total = 0
    borrow var cur = list.head
    while (cur != null) {
        when {
            cur.value % 2 == 0 -> { total = total + 1; cur = cur.next }
            else -> cur = cur.next
        }
    }
    return total
}

fun largest(list: Chain): Int {
    borrow var cur = list.head
    borrow var top = cur
    while (cur != null) {
        if (top != null) {
            if (cur.value > top.value) { top = cur }
        }
        cur = cur.next
    }
    if (top == null) { return -1 }
    return top.value
}

fun main() {
    val list = Chain(Node(1, Node(2, Node(3, Node(4, null)))), Node(7, null))
    println("${grid(list, 2)}")
    println("${zero(list)}")
    println("${alias(list)}")
    println("${scalar(Node(5, null), Node(6, null))}")
    println("${two(list)}")
    println("${nullable(list.head)}")
    println("${nullable(null)}")
    println("${viaWhen(list)}")
    println("${largest(list)}")
}
"#;
    assert_eq!(
        run_koven(source).lines().collect::<Vec<_>>(),
        ["40", "1", "701", "11", "3", "4", "-1", "2", "4",]
    );
}

// Keep the original source prelude exactly: the first former unsupported
// rebind now has its own positive, while the other controls remain below.
const PRE: &str = "class Node(val value: Int, var next: Node?)\nclass Chain(var head: Node?, var other: Node?)\nfun next(node: Node): borrow Node? from node = node.next\nfun make(): Chain = Chain(Node(1, Node(2, null)), null)\n";

#[path = "borrow_cursor_cli/borrow_call_cursor.rs"]
mod borrow_call_cursor;
#[path = "support/numeric_iteration_run.rs"]
mod bounded_iteration_run;

/// 还不能归根的来源给出结构化诊断，不 panic，也不生成程序。
#[test]
fn sources_that_cannot_be_rebased_are_rejected_without_output() {
    for body in [
        // 换绑时仍有由游标取得的调用结果存活。
        "val node = Node(1, Node(2, null)); borrow var cur = node; borrow val rest = next(cur); cur = node; if (rest != null) { println(\"${rest.value}\") }",
        // 自有根上的两个游标各有根 loan，不能互相换绑。
        "val list = make(); borrow var a = list.head; borrow var b = list.other; a = b; if (a != null) { println(\"${a.value}\") }; if (b != null) { println(\"b\") }",
    ] {
        let dir = TempDir::new();
        fs::write(
            dir.path().join("main.ko"),
            format!("{PRE}fun main() {{ {body} }}\n"),
        )
        .unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_kovenc"))
            .current_dir(dir.path())
            .args(["run", "main.ko"])
            .output()
            .expect("kovenc run must launch");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(2), "{body}\n{stderr}");
        assert!(out.stdout.is_empty(), "{body}");
        assert!(stderr.contains("UnsupportedNode"), "{body}\n{stderr}");
    }
}

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "koven-r-loop-cli-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.path());
    }
}

#[path = "borrow_cursor_cli/plain_alias_probe.rs"]
mod plain_alias_probe;
