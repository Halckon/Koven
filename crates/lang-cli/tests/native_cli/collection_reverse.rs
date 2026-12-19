//! S3 批次 B：`inout` 可信扩展与 `koven.algorithms` 原地 `reverse()` 原生验收。

use super::*;

#[test]
fn reverse_works_on_array_and_mutable_list_with_copyable_move_only_and_edge_lengths() {
    assert_both_native_entries(
        r#"
import koven.algorithms.*

class Token(val label: String) {
    deinit() {
        println("drop:${this.label}")
    }
}

fun main(): Unit {
    var emptyArr: Array<Int> = arrayOf()
    emptyArr.reverse()
    println("emptyArr:${emptyArr.size}")

    var singleArr = arrayOf(42)
    singleArr.reverse()
    println("singleArr:${singleArr[0]}")

    var evenArr = arrayOf(1, 2, 3, 4)
    evenArr.reverse()
    println("evenArr:${evenArr[0]},${evenArr[1]},${evenArr[2]},${evenArr[3]}")

    var oddList = mutableListOf("a", "b", "c", "d", "e")
    oddList.reverse()
    for (item in oddList) {
        println("oddList:${item}")
    }

    var emptyList: MutableList<String> = mutableListOf()
    emptyList.reverse()
    println("emptyList:${emptyList.size}")

    var arrTokens = arrayOf(Token("a1"), Token("a2"), Token("a3"))
    arrTokens.reverse()
    for (t in arrTokens) {
        println("arrTok:${t.label}")
    }

    var listTokens = mutableListOf(Token("m1"), Token("m2"), Token("m3"), Token("m4"))
    listTokens.reverse()
    for (t in listTokens) {
        println("listTok:${t.label}")
    }
}
"#,
        b"emptyArr:0\nsingleArr:42\nevenArr:4,3,2,1\noddList:e\noddList:d\noddList:c\noddList:b\noddList:a\nemptyList:0\narrTok:a3\narrTok:a2\narrTok:a1\nlistTok:m4\nlistTok:m3\nlistTok:m2\nlistTok:m1\ndrop:m1\ndrop:m2\ndrop:m3\ndrop:m4\ndrop:a1\ndrop:a2\ndrop:a3\n",
    );
}

#[test]
fn reverse_works_through_generic_inout_parameters() {
    assert_both_native_entries(
        r#"
import koven.algorithms.*

class Tag(val name: String) {
    deinit() {
        println("drop:${this.name}")
    }
}

fun <T> flipArray(inout xs: Array<T>): Unit {
    xs.reverse()
}

fun <T> flipList(inout xs: MutableList<T>): Unit {
    xs.reverse()
}

fun main(): Unit {
    var nums = arrayOf(10, 20, 30)
    flipArray(&nums)
    println("${nums[0]},${nums[1]},${nums[2]}")

    var tags = mutableListOf(Tag("t1"), Tag("t2"))
    flipList(&tags)
    for (t in tags) {
        println(t.name)
    }
}
"#,
        b"30,20,10\nt2\nt1\ndrop:t1\ndrop:t2\n",
    );
}

#[test]
fn reverse_rejects_missing_import_readonly_list_immutable_receiver_active_loan_and_user_inout_ext()
{
    let directory = TestDirectory::create();

    // 1. Missing `import koven.algorithms.*` must fail.
    let no_import = directory.join("no_import.ko");
    fs::write(
        &no_import,
        "fun main(): Unit { var xs = arrayOf(1, 2); xs.reverse() }\n",
    )
    .unwrap();
    let out = run([OsStr::new("check"), no_import.as_os_str()]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("error[L0165]"),
        "expected L0165 without import, got: {stderr}"
    );

    // 2. Readonly List<T> must reject reverse().
    let readonly_list = directory.join("readonly_list.ko");
    fs::write(
        &readonly_list,
        "import koven.algorithms.*\nfun main(): Unit { var xs = listOf(1, 2); xs.reverse() }\n",
    )
    .unwrap();
    let out = run([OsStr::new("check"), readonly_list.as_os_str()]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("error[L0165]"),
        "expected L0165 for List.reverse, got: {stderr}"
    );

    // 3. Immutable `val` binding must reject reverse() with L0134.
    let immutable_val = directory.join("immutable_val.ko");
    fs::write(
        &immutable_val,
        "import koven.algorithms.*\nfun main(): Unit { val xs = arrayOf(1, 2); xs.reverse() }\n",
    )
    .unwrap();
    let out = run([OsStr::new("check"), immutable_val.as_os_str()]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("error[L0134]"),
        "expected L0134 for val Array.reverse, got: {stderr}"
    );

    // 4. Borrow parameter must reject reverse() with L0134.
    let borrow_param = directory.join("borrow_param.ko");
    fs::write(
        &borrow_param,
        "import koven.algorithms.*\nfun f(borrow xs: MutableList<Int>): Unit { xs.reverse() }\nfun main(): Unit {}\n",
    )
    .unwrap();
    let out = run([OsStr::new("check"), borrow_param.as_os_str()]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("error[L0134]"),
        "expected L0134 for borrow param reverse, got: {stderr}"
    );

    // 5. Active loan on container must reject reverse() with L0135.
    let active_loan = directory.join("active_loan.ko");
    fs::write(
        &active_loan,
        r#"
import koven.algorithms.*
fun use(borrow s: String): Unit { println(s) }
fun main(): Unit {
    var xs = mutableListOf("a", "b")
    borrow val head = xs.first()
    xs.reverse()
    use(head)
}
"#,
    )
    .unwrap();
    let out = run([OsStr::new("check"), active_loan.as_os_str()]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("error[L0135]"),
        "expected L0135 for reverse during active loan, got: {stderr}"
    );

    // 6. User-declared `inout` extension must reject with L0176.
    let user_inout = directory.join("user_inout.ko");
    fs::write(
        &user_inout,
        "inout fun Array<Int>.myRev(): Unit {}\nfun main(): Unit {}\n",
    )
    .unwrap();
    let out = run([OsStr::new("check"), user_inout.as_os_str()]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("error[L0176]"),
        "expected L0176 for user inout extension, got: {stderr}"
    );
}
