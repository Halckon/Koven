//! S3 批次 C：`koven.algorithms` 原地 `sort()` 与 `sortWith()` 原生验收。

use super::*;

#[test]
fn sort_orders_array_and_mutable_list_across_comparable_types() {
    assert_both_native_entries(
        r#"
import koven.algorithms.*

fun main(): Unit {
    var emptyArr: Array<Int> = arrayOf()
    emptyArr.sort()
    println("emptyArr:${emptyArr.size}")

    var singleArr = arrayOf(7)
    singleArr.sort()
    println("singleArr:${singleArr[0]}")

    var nums = arrayOf(5, 1, 4, 2, 8, 5, -3, 0)
    nums.sort()
    println("nums:${nums[0]},${nums[1]},${nums[2]},${nums[3]},${nums[4]},${nums[5]},${nums[6]},${nums[7]}")

    var chars = mutableListOf('z', 'a', 'm', 'a', 'b')
    chars.sort()
    println("chars:${chars[0]},${chars[1]},${chars[2]},${chars[3]},${chars[4]}")

    var words = mutableListOf("pear", "apple", "banana", "apple", "")
    words.sort()
    for (w in words) {
        println("word:${w}")
    }

    var arrWords = arrayOf("delta", "alpha", "charlie", "bravo")
    arrWords.sort()
    for (w in arrWords) {
        println("arrWord:${w}")
    }

    var doubles = arrayOf(3.5, -1.25, 0.0, 2.5)
    doubles.sort()
    println("doubles:${doubles[0]},${doubles[1]},${doubles[2]},${doubles[3]}")
}
"#,
        b"emptyArr:0\nsingleArr:7\nnums:-3,0,1,2,4,5,5,8\nchars:a,a,b,m,z\nword:\nword:apple\nword:apple\nword:banana\nword:pear\narrWord:alpha\narrWord:bravo\narrWord:charlie\narrWord:delta\ndoubles:-1.25,0.0,2.5,3.5\n",
    );
}

#[test]
fn sort_with_orders_copyable_and_move_only_elements_without_copy_or_extra_drop() {
    assert_both_native_entries(
        r#"
import koven.algorithms.*

class Task(val priority: Int, val name: String) {
    deinit() {
        println("drop:${this.name}")
    }
}

fun main(): Unit {
    var nums = arrayOf(3, 1, 4, 1, 5, 9)
    nums.sortWith { a, b -> b - a }
    println("desc:${nums[0]},${nums[1]},${nums[2]},${nums[3]},${nums[4]},${nums[5]}")

    var tasks = mutableListOf(
        Task(30, "low"),
        Task(10, "high"),
        Task(20, "mid")
    )
    tasks.sortWith { a, b -> a.priority - b.priority }
    for (t in tasks) {
        println("task:${t.priority}:${t.name}")
    }

    var arrTasks = arrayOf(Task(2, "b"), Task(1, "a"))
    arrTasks.sortWith { a, b -> a.priority - b.priority }
    for (t in arrTasks) {
        println("arrTask:${t.priority}:${t.name}")
    }
}
"#,
        b"desc:9,5,4,3,1,1\ntask:10:high\ntask:20:mid\ntask:30:low\narrTask:1:a\narrTask:2:b\ndrop:b\ndrop:a\ndrop:low\ndrop:mid\ndrop:high\n",
    );
}

#[test]
fn sort_works_through_generic_inout_parameters_and_mutable_fields() {
    assert_both_native_entries(
        r#"
import koven.algorithms.*

class Bucket(var items: MutableList<String>)

fun <T : Comparable> sortArrayInPlace(inout xs: Array<T>): Unit {
    xs.sort()
}

fun <T : Comparable> sortListInPlace(inout xs: MutableList<T>): Unit {
    xs.sort()
}

fun dump(prefix: String, xs: MutableList<String>): Unit {
    for (s in xs) {
        println("${prefix}:${s}")
    }
}

fun main(): Unit {
    var xs = arrayOf(9, 2, 7, 4)
    sortArrayInPlace(&xs)
    println("${xs[0]},${xs[1]},${xs[2]},${xs[3]}")

    var bucket = Bucket(mutableListOf("c", "a", "b"))
    bucket.items.sort()
    dump("bucket", bucket.items)

    bucket.items.sortWith { a, b -> if (a > b) -1 else if (a < b) 1 else 0 }
    dump("bucketDesc", bucket.items)

    var ys = mutableListOf("z", "x", "y")
    sortListInPlace(&ys)
    dump("ys", ys)
}
"#,
        b"2,4,7,9\nbucket:a\nbucket:b\nbucket:c\nbucketDesc:c\nbucketDesc:b\nbucketDesc:a\nys:x\nys:y\nys:z\n",
    );
}

#[test]
fn sort_rejects_non_comparable_immutable_receiver_readonly_list_and_active_loan() {
    let directory = TestDirectory::create();

    // 1. Non-Comparable class must fail sort() with L0161.
    let non_comp = directory.join("non_comp.ko");
    fs::write(
        &non_comp,
        "import koven.algorithms.*\nclass Boxed(val v: Int)\nfun main(): Unit { var xs = arrayOf(Boxed(2), Boxed(1)); xs.sort() }\n",
    )
    .unwrap();
    let out = run([OsStr::new("check"), non_comp.as_os_str()]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("error[L0161]"),
        "expected L0161 for non-Comparable sort, got: {stderr}"
    );

    // 2. Readonly List<T> must reject sort() with L0165.
    let readonly_list = directory.join("readonly_list.ko");
    fs::write(
        &readonly_list,
        "import koven.algorithms.*\nfun main(): Unit { var xs = listOf(2, 1); xs.sort() }\n",
    )
    .unwrap();
    let out = run([OsStr::new("check"), readonly_list.as_os_str()]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("error[L0165]"),
        "expected L0165 for List.sort, got: {stderr}"
    );

    // 3. Immutable `val` binding must reject sort() with L0134.
    let immutable_val = directory.join("immutable_val.ko");
    fs::write(
        &immutable_val,
        "import koven.algorithms.*\nfun main(): Unit { val xs = arrayOf(2, 1); xs.sort() }\n",
    )
    .unwrap();
    let out = run([OsStr::new("check"), immutable_val.as_os_str()]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("error[L0134]"),
        "expected L0134 for val Array.sort, got: {stderr}"
    );

    // 4. Active loan on container must reject sort() with L0135.
    let active_loan = directory.join("active_loan.ko");
    fs::write(
        &active_loan,
        r#"
import koven.algorithms.*
fun use(borrow s: String): Unit { println(s) }
fun main(): Unit {
    var xs = mutableListOf("b", "a")
    borrow val head = xs.first()
    xs.sort()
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
        "expected L0135 for sort during active loan, got: {stderr}"
    );
}
