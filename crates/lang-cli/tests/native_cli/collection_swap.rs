//! G5：`Array<T>.swap(i, j)` 与 `MutableList<T>.swap(i, j)` 原生验收。

use super::*;

#[test]
fn swap_works_on_array_and_mutable_list_with_copyable_and_move_only() {
    assert_both_native_entries(
        r#"
class Token(val label: String) {
    deinit() {
        println("drop:${this.label}")
    }
}

fun main(): Unit {
    var nums = arrayOf(10, 20, 30)
    nums.swap(0, 2)
    nums.swap(1, 1)
    println("${nums[0]},${nums[1]},${nums[2]}")

    var words = mutableListOf("alpha", "beta", "gamma")
    words.swap(0, 1)
    words.swap(1, 2)
    words.swap(2, 2)
    for (w in words) {
        println(w)
    }

    var arrTokens = arrayOf(Token("a1"), Token("a2"), Token("a3"))
    arrTokens.swap(0, 2)
    arrTokens.swap(1, 1)
    for (t in arrTokens) {
        println("arr:${t.label}")
    }

    var listTokens = mutableListOf(Token("m1"), Token("m2"))
    listTokens.swap(0, 1)
    for (t in listTokens) {
        println("list:${t.label}")
    }
}
"#,
        b"30,20,10\nbeta\ngamma\nalpha\narr:a3\narr:a2\narr:a1\nlist:m2\nlist:m1\ndrop:m1\ndrop:m2\ndrop:a1\ndrop:a2\ndrop:a3\n",
    );
}

#[test]
fn swap_works_through_generic_inout_array_and_mutable_list() {
    assert_both_native_entries(
        r#"
class BoxedItem(val name: String) {
    deinit() {
        println("drop:${this.name}")
    }
}

fun <T> reverseArray(inout xs: Array<T>): Unit {
    var left = 0
    var right = xs.size - 1
    while (left < right) {
        xs.swap(left, right)
        left += 1
        right -= 1
    }
}

fun <T> reverseList(inout xs: MutableList<T>): Unit {
    var left = 0
    var right = xs.size - 1
    while (left < right) {
        xs.swap(left, right)
        left += 1
        right -= 1
    }
}

fun main(): Unit {
    var ints = arrayOf(1, 2, 3, 4)
    reverseArray(&ints)
    println("${ints[0]},${ints[1]},${ints[2]},${ints[3]}")

    var items = mutableListOf(BoxedItem("x"), BoxedItem("y"), BoxedItem("z"))
    reverseList(&items)
    for (item in items) {
        println(item.name)
    }
}
"#,
        b"4,3,2,1\nz\ny\nx\ndrop:x\ndrop:y\ndrop:z\n",
    );
}

#[test]
fn swap_aborts_on_out_of_bounds_including_equal_indices() {
    let cases = [
        (
            "array_neg_first",
            "fun main(): Unit { var xs = arrayOf(1, 2); xs.swap(-1, 0) }\n",
        ),
        (
            "array_oob_second",
            "fun main(): Unit { var xs = arrayOf(1, 2); xs.swap(0, 2) }\n",
        ),
        (
            "array_oob_equal",
            "fun main(): Unit { var xs: Array<Int> = arrayOf(); xs.swap(0, 0) }\n",
        ),
        (
            "mutable_list_neg_second",
            "fun main(): Unit { var xs = mutableListOf(1, 2); xs.swap(0, -1) }\n",
        ),
        (
            "mutable_list_oob_first",
            "fun main(): Unit { var xs = mutableListOf(1, 2); xs.swap(2, 0) }\n",
        ),
        (
            "mutable_list_oob_equal",
            "fun main(): Unit { var xs: MutableList<Int> = mutableListOf(); xs.swap(0, 0) }\n",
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
            stderr.contains("out of bounds"),
            "{name} stderr must report out of bounds: {stderr}"
        );
    }
}

#[test]
fn swap_rejects_readonly_list_immutable_receiver_active_loan_and_invalid_forms() {
    let directory = TestDirectory::create();

    // 1. Readonly List<T> must reject swap with L0130.
    let readonly_list = directory.join("readonly_list.ko");
    fs::write(
        &readonly_list,
        "fun main(): Unit { var xs = listOf(1, 2); xs.swap(0, 1) }\n",
    )
    .unwrap();
    let out = run([OsStr::new("check"), readonly_list.as_os_str()]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("error[L0130]"),
        "expected L0130 for List.swap, got: {stderr}"
    );

    // 2. Immutable `val` binding must reject swap with L0134.
    let immutable_val = directory.join("immutable_val.ko");
    fs::write(
        &immutable_val,
        "fun main(): Unit { val xs = arrayOf(1, 2); xs.swap(0, 1) }\n",
    )
    .unwrap();
    let out = run([OsStr::new("check"), immutable_val.as_os_str()]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("error[L0134]"),
        "expected L0134 for val Array.swap, got: {stderr}"
    );

    // 3. Borrow parameter must reject swap with L0134.
    let borrow_param = directory.join("borrow_param.ko");
    fs::write(
        &borrow_param,
        "fun f(borrow xs: MutableList<Int>): Unit { xs.swap(0, 1) }\nfun main(): Unit {}\n",
    )
    .unwrap();
    let out = run([OsStr::new("check"), borrow_param.as_os_str()]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("error[L0134]"),
        "expected L0134 for borrow param swap, got: {stderr}"
    );

    // 4. Active loan on container must reject swap with L0135.
    let active_loan = directory.join("active_loan.ko");
    fs::write(
        &active_loan,
        r#"
import koven.algorithms.*
fun use(borrow s: String): Unit { println(s) }
fun main(): Unit {
    var xs = mutableListOf("a", "b")
    borrow val head = xs.first()
    xs.swap(0, 1)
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
        "expected L0135 for swap during active loan, got: {stderr}"
    );

    // 5. Bare `.swap` member access without call must reject with L0130.
    let bare_member = directory.join("bare_member.ko");
    fs::write(
        &bare_member,
        "fun main(): Unit { var xs = arrayOf(1, 2); val f = xs.swap }\n",
    )
    .unwrap();
    let out = run([OsStr::new("check"), bare_member.as_os_str()]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("error[L0130]"),
        "expected L0130 for bare .swap, got: {stderr}"
    );

    // 6. Type arguments on `.swap<Int>(0, 1)` must reject with L0091.
    let type_args = directory.join("type_args.ko");
    fs::write(
        &type_args,
        "fun main(): Unit { var xs = arrayOf(1, 2); xs.swap<Int>(0, 1) }\n",
    )
    .unwrap();
    let out = run([OsStr::new("check"), type_args.as_os_str()]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("error[L0091]"),
        "expected L0091 for swap with type args, got: {stderr}"
    );
}

#[test]
fn container_swap_on_mutable_field_receiver_builds_and_runs_in_both_modes() {
    let program = r#"class Holder(var xs: Array<Int>) {
    inout fun flipSelf(): Unit {
        this.xs.swap(0, 1)
    }
}
class ListHolder(var ys: MutableList<Int>)
class Outer(var inner: Holder)

fun flip(inout h: Holder): Unit {
    h.xs.swap(0, 1)
}

fun flipList(inout h: ListHolder): Unit {
    h.ys.swap(0, 2)
}

fun main(): Unit {
    var h = Holder(arrayOf(10, 20, 30))
    flip(&h)
    println("${h.xs[0]},${h.xs[1]},${h.xs[2]}")
    h.flipSelf()
    println("${h.xs[0]},${h.xs[1]},${h.xs[2]}")
    var lh = ListHolder(mutableListOf(1, 2, 3))
    flipList(&lh)
    println("${lh.ys[0]},${lh.ys[1]},${lh.ys[2]}")
    var outer = Outer(Holder(arrayOf(1, 2)))
    outer.inner.xs.swap(0, 1)
    println("${outer.inner.xs[0]},${outer.inner.xs[1]}")
}
"#;
    let expected = b"20,10,30\n10,20,30\n3,2,1\n2,1\n";
    let directory = TestDirectory::create();
    let single_src = directory.join("swap_field.ko");
    fs::write(&single_src, program).expect("write single source");
    let single_bin = directory.join("swap_field_single");
    let built = run([
        OsStr::new("build"),
        single_src.as_os_str(),
        OsStr::new("-o"),
        single_bin.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(0), "single build: {built:?}");
    let ran = bounded_iteration_run::run(&single_bin);
    assert_eq!(ran.status.code(), Some(0), "single run: {ran:?}");
    assert_eq!(ran.stdout, expected, "single stdout: {ran:?}");

    let project_root = directory.join("project");
    fs::create_dir_all(project_root.join("src/app")).expect("create src/app");
    fs::write(
        project_root.join("src/app/Main.ko"),
        format!("package app\n{program}"),
    )
    .expect("write project source");
    let manifest = project_root.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"swap-field\"\nsource-roots = [\"src\"]\n",
    )
    .expect("write manifest");
    let project_bin = directory.join("swap_field_project");
    let built = run([
        OsStr::new("build"),
        OsStr::new("--project"),
        manifest.as_os_str(),
        OsStr::new("--entry"),
        OsStr::new("app.main"),
        OsStr::new("-o"),
        project_bin.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(0), "project build: {built:?}");
    let ran = bounded_iteration_run::run(&project_bin);
    assert_eq!(ran.status.code(), Some(0), "project run: {ran:?}");
    assert_eq!(ran.stdout, expected, "project stdout: {ran:?}");
}

#[test]
fn inout_mutable_list_mutating_ops_work_on_both_entries() {
    assert_both_native_entries(
        r#"
class Token(val label: String) {
    deinit() {
        println("drop:${this.label}")
    }
}

fun mutateInts(inout xs: MutableList<Int>): Unit {
    xs.insertAt(0, 9)
    val a = xs.removeFirst()
    val b = xs.removeLast()
    val c = xs.removeAt(1)
    xs.clear()
    println("${a},${b},${c},${xs.size}")
}

fun mutateTokens(inout xs: MutableList<Token>): Unit {
    xs.insertAt(1, Token("mid"))
    val first = xs.removeFirst()
    val last = xs.removeLast()
    val mid = xs.removeAt(0)
    println("${first.label},${last.label},${mid.label},${xs.size}")
    xs.insertAt(0, Token("leftover"))
    xs.clear()
}

fun main(): Unit {
    var ints = mutableListOf(1, 2, 3, 4)
    mutateInts(&ints)

    var tokens = mutableListOf(Token("a"), Token("b"))
    mutateTokens(&tokens)
}
"#,
        b"9,4,2,0\na,b,mid,0\ndrop:leftover\ndrop:mid\ndrop:b\ndrop:a\n",
    );
}

#[test]
fn mutable_list_field_mutating_ops_work_on_both_entries() {
    assert_both_native_entries(
        r#"
class Token(val label: String) {
    deinit() {
        println("drop:${this.label}")
    }
}

class Holder(var xs: MutableList<Int>) {
    inout fun reset(): Unit {
        this.xs.clear()
    }
}

class Outer(var inner: Holder)

class TokenHolder(var ts: MutableList<Token>)

fun editInts(inout h: Holder): Unit {
    h.xs.insertAt(0, 9)
    val a = h.xs.removeFirst()
    val b = h.xs.removeLast()
    val c = h.xs.removeAt(0)
    println("${a},${b},${c},${h.xs.size}")
}

fun editTokens(inout h: TokenHolder): Unit {
    h.ts.insertAt(1, Token("mid"))
    val first = h.ts.removeFirst()
    val last = h.ts.removeLast()
    val mid = h.ts.removeAt(0)
    println("${first.label},${last.label},${mid.label},${h.ts.size}")
    h.ts.insertAt(0, Token("leftover"))
    h.ts.clear()
}

fun main(): Unit {
    var h = Holder(mutableListOf(1, 2, 3))
    editInts(&h)
    h.reset()
    println("${h.xs.size}")

    var outer = Outer(Holder(mutableListOf(10, 20)))
    outer.inner.xs.insertAt(1, 15)
    println("${outer.inner.xs.removeAt(1)},${outer.inner.xs.size}")
    outer.inner.xs.clear()
    println("${outer.inner.xs.size}")

    var th = TokenHolder(mutableListOf(Token("a"), Token("b")))
    editTokens(&th)
}
"#,
        b"9,3,1,1\n0\n15,2\n0\na,b,mid,0\ndrop:leftover\ndrop:mid\ndrop:b\ndrop:a\n",
    );
}

#[test]
fn mutable_list_field_add_works_on_both_entries() {
    assert_both_native_entries(
        r#"
class Token(val label: String) {
    deinit() {
        println("drop:${this.label}")
    }
}

class Holder(var xs: MutableList<Int>)
class Outer(var inner: Holder)
class TokenHolder(var ts: MutableList<Token>)

fun pushInt(inout h: Holder, v: Int): Unit {
    h.xs.add(v)
}

fun pushToken(inout h: TokenHolder, own t: Token): Unit {
    h.ts.add(t)
}

fun main(): Unit {
    var h = Holder(mutableListOf(1, 2))
    pushInt(&h, 3)
    println("${h.xs[2]},${h.xs.size}")

    var o = Outer(Holder(mutableListOf(10)))
    o.inner.xs.add(20)
    println("${o.inner.xs[0]},${o.inner.xs[1]},${o.inner.xs.size}")

    var th = TokenHolder(mutableListOf(Token("a")))
    pushToken(&th, Token("b"))
    println("${th.ts.size}")
}
"#,
        b"3,3\n10,20,2\n2\ndrop:b\ndrop:a\n",
    );
}

#[test]
fn inout_mutable_list_index_and_compound_assignment_work_on_both_entries() {
    assert_both_native_entries(
        r#"
fun setAt(inout xs: MutableList<Int>, i: Int, v: Int): Unit {
    xs[i] = v
}

fun bumpAt(inout xs: MutableList<Int>, i: Int, d: Int): Unit {
    xs[i] += d
}

fun scaleDouble(inout xs: MutableList<Double>, i: Int, f: Double): Unit {
    xs[i] *= f
    xs[i] = xs[i] + 0.5
}

fun main(): Unit {
    var xs = mutableListOf(1, 2, 3)
    setAt(&xs, 1, 20)
    bumpAt(&xs, 1, 5)
    bumpAt(&xs, 0, 9)
    println("${xs[0]},${xs[1]},${xs[2]}")

    var ds = mutableListOf(2.0, 4.0)
    scaleDouble(&ds, 0, 3.0)
    println("${ds[0]},${ds[1]}")
}
"#,
        b"10,25,3\n6.5,4.0\n",
    );
}

#[test]
fn container_field_index_and_compound_assignment_work_on_both_entries() {
    assert_both_native_entries(
        r#"
class ArrayHolder(var xs: Array<Int>) {
    inout fun setSelf(i: Int, v: Int): Unit {
        this.xs[i] = v
    }
}
class ListHolder(var xs: MutableList<Int>)
class Outer(var inner: ListHolder)

fun editArray(inout h: ArrayHolder): Unit {
    h.xs[0] = 10
    h.xs[1] += 5
}

fun editList(inout h: ListHolder): Unit {
    h.xs[0] = 100
    h.xs[1] += 20
}

fun main(): Unit {
    var ah = ArrayHolder(arrayOf(1, 2, 3))
    editArray(&ah)
    ah.setSelf(2, 30)
    println("${ah.xs[0]},${ah.xs[1]},${ah.xs[2]}")

    var lh = ListHolder(mutableListOf(1, 2, 3))
    editList(&lh)
    println("${lh.xs[0]},${lh.xs[1]},${lh.xs[2]}")

    var outer = Outer(ListHolder(mutableListOf(7, 8)))
    outer.inner.xs[0] = 70
    outer.inner.xs[1] += 2
    println("${outer.inner.xs[0]},${outer.inner.xs[1]}")
}
"#,
        b"10,7,30\n100,22,3\n70,10\n",
    );
}

#[test]
fn nested_inout_list_mutation_completes_receiver_reads_before_activation_on_both_entries() {
    assert_both_native_entries(
        r#"
class Holder(var xs: MutableList<Int>)
class Outer(var inner: Holder)

fun appendCopies(inout h: Outer): Unit {
    h.inner.xs.add(h.inner.xs.size)
    println("${h.inner.xs.size},${h.inner.xs[2]}")
    h.inner.xs.insertAt(h.inner.xs.size, h.inner.xs[0])
}

fun main(): Unit {
    var h = Outer(Holder(mutableListOf(7, 8)))
    appendCopies(&h)
    println("${h.inner.xs.size}:${h.inner.xs[0]},${h.inner.xs[1]},${h.inner.xs[2]},${h.inner.xs[3]}")
}
"#,
        b"3,2\n4:7,8,2,7\n",
    );
}
