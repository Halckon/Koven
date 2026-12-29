//! L16 批次 C：`koven.algorithms` 集合 `first()` / `last()`（`borrow T from this`）原生验收。

use super::*;

// SPEC-1333：同为容器元素的就地借用读取，由只读运算触发。
#[path = "collection_first_last/element_reads.rs"]
mod element_reads;
// SPEC-1521：借用结果本身就地用在只读位置。
#[path = "collection_first_last/result_reads.rs"]
mod result_reads;
// SPEC-1336：`View` 的 Copyable 元素按值读取，与 `List` 对照。
#[path = "collection_first_last/view_element_reads.rs"]
mod view_element_reads;

#[test]
fn first_and_last_work_on_array_list_mutable_list_and_view_with_copyable_and_move_only() {
    assert_both_native_entries(
        r#"
import koven.algorithms.*

class Token(val label: String) {
    deinit() {
        println("drop:${this.label}")
    }
}

fun showInt(borrow x: Int): Unit {
    println("${x}")
}

fun showStr(borrow s: String): Unit {
    println(s)
}

fun showToken(borrow t: Token): Unit {
    println("tok:${t.label}")
}

fun main(): Unit {
    val arr = arrayOf(10, 20, 30)
    borrow val af = arr.first()
    borrow val al = arr.last()
    showInt(af)
    showInt(al)

    val list = listOf("alpha", "beta", "gamma")
    borrow val lf = list.first()
    borrow val ll = list.last()
    showStr(lf)
    showStr(ll)

    val mlist = mutableListOf(Token("t1"), Token("t2"))
    showToken(mlist.first())
    showToken(mlist.last())

    val single = listOf("only")
    showStr(single.first())
    showStr(single.last())

    borrow val view = list.drop(1)
    showStr(view.first())
    showStr(view.last())

    borrow val taken = list.take(2)
    showStr(taken.first())
    showStr(taken.last())

    borrow val dropped = list.dropLast(1)
    println(dropped.last())
}
"#,
        b"10\n30\nalpha\ngamma\ntok:t1\ntok:t2\nonly\nonly\nbeta\ngamma\nalpha\nbeta\nbeta\ndrop:t2\ndrop:t1\n",
    );
}

#[test]
fn first_and_last_support_explicit_named_imports() {
    assert_both_native_entries(
        r#"
import koven.algorithms.first
import koven.algorithms.last

fun show(borrow x: Int): Unit {
    println("${x}")
}

fun main(): Unit {
    val xs = listOf(7, 8, 9)
    show(xs.first())
    show(xs.last())
}
"#,
        b"7\n9\n",
    );
}

#[test]
fn first_and_last_abort_on_empty_containers_and_empty_views() {
    let cases = [
        (
            "empty_array_first",
            "import koven.algorithms.*\nfun use(borrow x: Int): Unit {}\nfun main(): Unit { val xs: Array<Int> = arrayOf(); use(xs.first()) }\n",
        ),
        (
            "empty_array_last",
            "import koven.algorithms.*\nfun use(borrow x: Int): Unit {}\nfun main(): Unit { val xs: Array<Int> = arrayOf(); use(xs.last()) }\n",
        ),
        (
            "empty_list_first",
            "import koven.algorithms.*\nfun use(borrow s: String): Unit {}\nfun main(): Unit { val xs: List<String> = listOf(); use(xs.first()) }\n",
        ),
        (
            "empty_mutable_list_last",
            "import koven.algorithms.*\nfun use(borrow s: String): Unit {}\nfun main(): Unit { val xs: MutableList<String> = mutableListOf(); use(xs.last()) }\n",
        ),
        (
            "empty_view_first",
            "import koven.algorithms.*\nfun use(borrow x: Int): Unit {}\nfun main(): Unit { val xs = listOf(1, 2); borrow val v = xs.take(0); use(v.first()) }\n",
        ),
        (
            "empty_view_last",
            "import koven.algorithms.*\nfun use(borrow x: Int): Unit {}\nfun main(): Unit { val xs = listOf(1, 2); borrow val v = xs.drop(2); use(v.last()) }\n",
        ),
    ];

    let directory = TestDirectory::create();
    for (name, source_text) in cases {
        let source = directory.join(&format!("{name}.ko"));
        fs::write(&source, source_text).expect("source write");
        let executed = run([OsStr::new("run"), source.as_os_str()]);
        assert_eq!(
            executed.status.code(),
            Some(134),
            "{name} must abort with SIGABRT: {executed:?}"
        );
        let stderr = String::from_utf8_lossy(&executed.stderr);
        assert!(
            stderr.contains("abort:"),
            "{name} stderr must contain abort report: {stderr}"
        );
    }
}

#[test]
fn first_and_last_enforce_import_loan_conflict_and_escape_diagnostics() {
    let directory = TestDirectory::create();

    // 1. Unimported first() must fail compilation.
    let unimported = directory.join("unimported.ko");
    fs::write(
        &unimported,
        "fun use(borrow x: Int): Unit {}\nfun main(): Unit { val xs = listOf(1); use(xs.first()) }\n",
    )
    .unwrap();
    let out = run([OsStr::new("check"), unimported.as_os_str()]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");

    // 2. Mutating MutableList while borrow val from first() is active must report L0135.
    let conflict = directory.join("conflict.ko");
    fs::write(
        &conflict,
        r#"
import koven.algorithms.*
fun use(borrow s: String): Unit { println(s) }
fun main(): Unit {
    var xs = mutableListOf("a", "b")
    borrow val head = xs.first()
    xs.add("c")
    use(head)
}
"#,
    )
    .unwrap();
    let out = run([OsStr::new("check"), conflict.as_os_str()]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("error[L0135]"),
        "expected L0135 loan conflict, got: {stderr}"
    );

    // 3. Delivering borrow result to an owned binding must report borrow escape (L0163).
    let escape = directory.join("escape.ko");
    fs::write(
        &escape,
        r#"
import koven.algorithms.*
fun main(): Unit {
    val xs = listOf("a", "b")
    val owned: String = xs.first()
    println(owned)
}
"#,
    )
    .unwrap();
    let out = run([OsStr::new("check"), escape.as_os_str()]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("error[L0163]")
            || stderr.contains("error[L0133]")
            || stderr.contains("error[L0164]"),
        "expected borrow escape diagnostic, got: {stderr}"
    );

    // 4. 用户源码仍不能取出 View 的 MoveOnly 元素；Copyable 元素的取值见 view_element_reads（SPEC-1336）。
    let view_index = directory.join("view_index.ko");
    fs::write(
        &view_index,
        r#"
import koven.algorithms.*
fun main(): Unit {
    val xs = listOf("a", "b")
    borrow val v = xs.take(1)
    val taken = v[0]
    println(taken)
}
"#,
    )
    .unwrap();
    let out = run([OsStr::new("check"), view_index.as_os_str()]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("error[L0165]"), "{stderr}");
}
