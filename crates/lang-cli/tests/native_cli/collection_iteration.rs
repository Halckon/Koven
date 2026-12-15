//! SPEC-0972（Guide 12 v0.87 只读集合算法与高层基础 API）：`koven.algorithms` 的
//! isEmpty/isNotEmpty/forEach/forEachIndexed/any/all/none/count 与 Map 成员，经两种入口原生执行。
//! 每例对应回调合同 1–6 的一条可观察后果，而不是只断言能编译。
use super::{OsStr, TestDirectory, assert_both_native_entries, fs, run};

/// 四种顺序 receiver 共用同一组断言：结果、调用次数与顺序都由 stdout 观察。
#[test]
fn sequential_receivers_share_one_contract_in_both_entries() {
    assert_both_native_entries(
        r#"
import koven.algorithms.*

fun main(): Unit {
    val list = listOf(1, 2, 3)
    var mutable = mutableListOf(4, 5)
    val array = arrayOf(7, 8, 9)
    borrow val view = list.drop(1)
    val empty = listOf<Int>()

    // isEmpty/isNotEmpty 等价于 size 判断。
    println("${list.isEmpty()} ${list.isNotEmpty()} ${mutable.isEmpty()} ${array.isNotEmpty()} ${view.isEmpty()} ${empty.isEmpty()} ${empty.isNotEmpty()}")

    // forEach：按索引升序对每个元素恰调用一次；回调共享读取外层局部。
    val offset = 100
    list.forEach { x -> println("list ${x + offset}") }
    mutable.forEach { x -> println("mutable ${x}") }
    array.forEach { x -> println("array ${x}") }
    view.forEach { x -> println("view ${x}") }

    // forEachIndexed：索引从 0 起；View 上为相对视图起点的偏移。
    array.forEachIndexed { i, x -> println("array ${i}:${x}") }
    view.forEachIndexed { i, x -> println("view ${i}:${x}") }
    mutable.forEachIndexed { i, x -> println("mutable ${i}:${x}") }

    // count 对每个元素恰调用一次。
    println("count=${list.count { it > 1 }} ${mutable.count { it > 4 }} ${array.count { it > 100 }} ${view.count { it == 3 }}")

    // 空 receiver：any=false、all=true、none=true，count=0，回调从不调用。
    val probe = empty.any { println("never"); true }
    println("empty ${probe} ${empty.all { false }} ${empty.none { true }} ${empty.count { true }}")
    empty.forEach { println("never") }
}
"#,
        b"false true false true false true false\nlist 101\nlist 102\nlist 103\nmutable 4\nmutable 5\narray 7\narray 8\narray 9\nview 2\nview 3\narray 0:7\narray 1:8\narray 2:9\nview 0:2\nview 1:3\nmutable 0:4\nmutable 1:5\ncount=2 1 0 1\nempty false true true 0\n",
    );
}

/// 回调合同 3：any/all/none 在结果确定后停止，回调打印观察停止点。
#[test]
fn any_all_none_stop_once_the_result_is_known() {
    assert_both_native_entries(
        r#"
import koven.algorithms.*

fun main(): Unit {
    val xs = listOf(1, 2, 3, 4)
    val a = xs.any { x -> println("any ${x}"); x == 2 }
    val b = xs.all { x -> println("all ${x}"); x < 3 }
    val c = xs.none { x -> println("none ${x}"); x == 1 }
    val d = xs.all { x -> x > 0 }
    val e = xs.none { x -> x > 10 }
    val f = xs.any { x -> x > 10 }
    println("${a} ${b} ${c} ${d} ${e} ${f}")
}
"#,
        b"any 1\nany 2\nall 1\nall 2\nall 3\nnone 1\ntrue false false true true false\n",
    );
}

/// 回调合同 5：回调内 `return` 只结束本次回调，外层函数继续执行。
#[test]
fn return_inside_a_callback_ends_only_that_invocation() {
    assert_both_native_entries(
        r#"
import koven.algorithms.*

fun visit(xs: List<Int>): Int {
    xs.forEach { x ->
        if (x == 2) { return }
        println("seen ${x}")
    }
    println("after forEach")
    return xs.count { x -> if (x == 3) { return true }; false }
}

fun main(): Unit {
    println("count=${visit(listOf(1, 2, 3))}")
}
"#,
        b"seen 1\nseen 3\nafter forEach\ncount=1\n",
    );
}

/// 回调合同 6：回调内 Abort 按现行合同终止进程，不回到算法继续后续元素，也不执行调用之后的代码。
#[test]
fn abort_inside_a_callback_terminates_without_resuming_the_algorithm() {
    let directory = TestDirectory::create();
    let source = directory.join("abort.ko");
    let text = "import koven.algorithms.*\nfun main(): Unit {\n    listOf(1, 2, 3).forEach { x -> if (x == 2) { error(\"stop in callback\") }; println(\"${x}\") }\n    println(\"after\")\n}\n";
    fs::write(&source, text).unwrap();
    let executed = run([OsStr::new("run"), source.as_os_str()]);
    assert_eq!(executed.status.code(), Some(134), "{executed:?}");
    assert_eq!(executed.stdout, b"1\n");
    let column = text.lines().nth(2).unwrap().find("error").unwrap() + 1;
    assert_eq!(
        String::from_utf8_lossy(&executed.stderr),
        format!(
            "abort: stop in callback\n  at {}:3:{column}\n",
            source.to_str().unwrap()
        )
    );
}

/// 回调合同 2/4：元素以 Borrow 交付，String 元素不被移出；回调内共享读取同一容器允许。
#[test]
fn string_elements_are_borrowed_and_shared_reads_of_the_receiver_are_allowed() {
    assert_both_native_entries(
        r#"
import koven.algorithms.*

class Item(val n: Int)

fun main(): Unit {
    var words = mutableListOf("a".clone(), "bb".clone(), "ccc".clone())
    words.forEach { w -> println("${w}/${words.size}") }
    words.forEachIndexed { i, w -> println("${i}=${w}") }
    println("${words.any { w -> w == "bb" }} ${words.count { w -> w != "a" }}")
    words.add("d".clone())
    println("still ${words.size}")
    // MoveOnly 元素只被读取；回调合同 1：`move` 闭包同样可作回调实参。
    val items = listOf(Item(1), Item(2))
    items.forEach { item -> println("item ${item.n}") }
    val k = 5
    items.forEach(move { item -> println("moved ${item.n + k}") })
    println("items ${items.size}")
}
"#,
        b"a/3\nbb/3\nccc/3\n0=a\n1=bb\n2=ccc\ntrue 2\nstill 4\nitem 1\nitem 2\nmoved 6\nmoved 7\nitems 2\n",
    );
}

/// 前端接受、原生后端尚未覆盖的形状：`check` 通过，`build` 以退出码 2 显式失败而不是误编译。
/// 三者都不是本片新引入的缺口（同形的普通泛型函数同样失败），见 known-limitations
/// `map-algorithms`、`generic-mutating-closure`、`nested-capturing-lambda`。
#[test]
fn shapes_outside_native_coverage_check_cleanly_and_fail_build_explicitly() {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    for text in [
        // Map/MutableMap：插入序 forEach、nullable V、containsKey 与 contains 一致（泛型 Map 形参）。
        r#"
import koven.algorithms.*
fun main(): Unit {
    var table = mutableMapOf<String, String?>()
    table.put("zeta".clone(), "last".clone())
    table.put("alpha".clone(), null)
    if (table.isEmpty() || !table.isNotEmpty()) { error("mutable emptiness") }
    table.forEach { k, v -> if (v == null) { println("${k} -> null") } else { println("${k} -> ${v}") } }
    if (table.containsKey("alpha") != table.contains("alpha")) { error("alias") }
    val frozen = table.consume()
    if (frozen.isEmpty() || !frozen.containsKey("zeta")) { error("frozen") }
    frozen.forEach { k, v -> println(k) }
}
"#,
        // forEach 以 mutating closure 累加局部 var（mutating closure 交给泛型函数）。
        "import koven.algorithms.*\nfun main(): Unit { var sum = 0; listOf(1, 2, 3).forEach { x -> sum = sum + x }; println(\"${sum}\") }\n",
        // 回调内嵌套只读算法且内层 lambda 捕获外层回调形参。
        "import koven.algorithms.*\nfun main(): Unit { val xs = listOf(1, 2); xs.forEach { x -> println(\"${xs.count { y -> y <= x }}\") } }\n",
    ] {
        fs::write(&source, text).unwrap();
        let checked = run([OsStr::new("check"), source.as_os_str()]);
        assert_eq!(
            checked.status.code(),
            Some(0),
            "{text}: {}",
            String::from_utf8_lossy(&checked.stderr)
        );
        let executable = directory.join("limited");
        let built = run([
            OsStr::new("build"),
            source.as_os_str(),
            OsStr::new("-o"),
            executable.as_os_str(),
        ]);
        assert_eq!(built.status.code(), Some(2), "{text}");
        assert_eq!(
            String::from_utf8(built.stderr).unwrap(),
            "error: native build failed: native object UnsupportedSource: frontend lowering failed with UnsupportedNode\n",
            "{text}"
        );
        assert!(!executable.exists(), "{text}");
    }
}

/// 回调合同 4/5 与 import 可见性：违规源码返回结构化诊断，两种入口一致。
#[test]
fn callback_conflicts_breaks_and_missing_imports_are_rejected() {
    let directory = TestDirectory::create();
    fs::create_dir(directory.join("src")).unwrap();
    let source = directory.join("src/main.ko");
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"collection-iteration\"\nsource-roots = [\"src\"]\n",
    )
    .unwrap();
    for (text, code) in [
        // 回调内修改同一容器与 receiver 的共享借用冲突。
        (
            "import koven.algorithms.*\nfun main(): Unit { var xs = mutableListOf(1, 2); xs.forEach { x -> xs.add(x) } }\n",
            "L0135",
        ),
        (
            "import koven.algorithms.*\nfun main(): Unit { var m = mutableMapOf<Int, Int>(); m.forEach { k, v -> m.put(k, v) } }\n",
            "L0135",
        ),
        // 回调合同 2：Borrow 交付的 MoveOnly 元素不能移出。
        (
            "import koven.algorithms.*\nclass Item(val n: Int)\nfun take(own i: Item): Unit {}\nfun main(): Unit { val xs = listOf(Item(1)); xs.forEach { x -> take(x) } }\n",
            "L0133",
        ),
        // 回调不能 break 外层循环。
        (
            "import koven.algorithms.*\nfun main(): Unit { for (i in listOf(1)) { listOf(2).forEach { x -> break } } }\n",
            "L0142",
        ),
        // 未 import 时与不存在相同。
        (
            "fun main(): Unit { val e = listOf(1).isEmpty()\n if (e) { println(\"x\") } }\n",
            "L0165",
        ),
    ] {
        fs::write(&source, text).unwrap();
        for output in [
            run([OsStr::new("check"), source.as_os_str()]),
            run([
                OsStr::new("check"),
                OsStr::new("--project"),
                manifest.as_os_str(),
            ]),
        ] {
            let stderr = String::from_utf8(output.stderr).unwrap();
            assert_eq!(output.status.code(), Some(1), "{text}: {stderr}");
            assert!(output.stdout.is_empty(), "{stderr}");
            assert!(
                stderr.starts_with(&format!("error[{code}] ")),
                "{text}: {stderr}"
            );
        }
    }
}
