//! SPEC-1383 (N08)：`Result` 的函数值载荷——构造、`?`、就地调用、借出、整体移动与析构。
use super::{OsStr, TestDirectory, assert_both_native_entries, fs, run};

/// 载荷留在 `Result` 中，可多次调用；捕获的资源随 `Result` 恰好析构一次。
#[test]
fn stored_closures_are_called_in_place_and_released_once() {
    assert_both_native_entries(
        r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun make(ok: Boolean, own d: D): Result<move () -> Int, String> {
    if (!ok) { return Err("bad") }
    return Ok(move { d.n })
}
fun show(ok: Boolean): Unit { val m = make(ok, D(1))
    when (m) { is Ok -> println("ok ${m.success()} ${m.success()}")
        is Err -> println("err ${m.error}") }
    println("after") }
fun main(): Unit { show(true)
    show(false) }
"#,
        b"ok 1 1\nafter\ndrop 1\ndrop 1\nerr bad\nafter\n",
    );
    assert_both_native_entries(
        r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun make(ok: Boolean, own d: D): Result<move () -> Int, String> {
    if (!ok) { return Err("bad") }
    return Ok(move { d.n })
}
fun main(): Unit { val m = make(true, D(6))
    println("a")
    when (make(true, D(7))) { is Ok -> println("ok")
        is Err -> println("err") }
    println("b") }
"#,
        b"a\nok\ndrop 7\nb\ndrop 6\n",
    );
    assert_both_native_entries(
        r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun make(ok: Boolean, own d: D): Result<move () -> Int, String> {
    if (!ok) { return Err("bad") }
    return Ok(move { d.n })
}
fun look(m: Result<move () -> Int, String>): Int { return when (m) { is Ok -> m.success()
        is Err -> 0 } }
fun main(): Unit { val m = make(true, D(4))
    println("${look(m)} ${look(m)}")
    val e = make(false, D(5))
    println("${look(e)}") }
"#,
        b"4 4\ndrop 5\n0\ndrop 4\n",
    );
    assert_both_native_entries(
        r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun mk(own d: D): Result<move () -> Unit, String> { val f = move { println("run ${d.n}") }
    return Ok(f) }
fun main(): Unit { val m = mk(D(1))
    println("stored")
    when (m) { is Ok -> println("ok")
        is Err -> println("err") }
    println("end") }
"#,
        b"stored\nok\nend\ndrop 1\n",
    );
}

/// `?` 移动整个闭包；局部、闭包与错误值的清理各发生一次。
#[test]
fn stored_closures_propagate_on_both_sides() {
    assert_both_native_entries(
        r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun make(ok: Boolean, own d: D): Result<move () -> Int, String> {
    if (!ok) { return Err("bad") }
    return Ok(move { d.n })
}
fun use(ok: Boolean): Result<Int, String> { val live = D(9)
    val f = make(ok, D(2))?
    println("got")
    return Ok(f() + f()) }
fun main(): Unit { for (i in 0..<2) { when (use(i == 0)) { is Ok -> println("ok")
        is Err -> println("err") } } }
"#,
        b"got\ndrop 2\ndrop 9\nok\ndrop 2\ndrop 9\nerr\n",
    );
    assert_both_native_entries(
        r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun make(ok: Boolean, own d: D): Result<move () -> Int, String> {
    if (!ok) { return Err("bad") }
    return Ok(move { d.n })
}
fun relay(ok: Boolean): Result<move () -> Int, String> { val f = make(ok, D(4))?
    println("mid ${f()}")
    return Ok(f) }
fun relay2(ok: Boolean): Result<move () -> Int, String> { return Ok(relay(ok)?) }
fun main(): Unit { for (i in 0..<2) { val m = relay2(i == 0)
    when (m) { is Ok -> println("ok ${m.success()}")
        is Err -> println("err") } } }
"#,
        b"mid 4\nok 4\ndrop 4\ndrop 4\nerr\n",
    );
    assert_both_native_entries(
        r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun make(ok: Boolean, own d: D): Result<Int, move () -> Int> {
    if (ok) { return Ok(1) }
    return Err(move { d.n }) }
fun relay(ok: Boolean): Result<String, move () -> Int> { val live = D(8)
    val n = make(ok, D(5))?
    return Ok("n${n}") }
fun main(): Unit { for (i in 0..<2) { val m = relay(i == 0)
    when (m) { is Ok -> println("ok ${m.success}")
        is Err -> println("err ${m.error()} ${m.error()}") } } }
"#,
        b"drop 5\ndrop 8\nok n1\ndrop 8\nerr 5 5\ndrop 5\n",
    );
    assert_both_native_entries(
        r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun mk(own d: D): Result<move () -> Int, String> { return Ok(move { d.n }) }
fun sum(k: Int): Result<Int, String> { var t = 0
    for (i in 0..<k) { val f = mk(D(i))?
        t = t + f() }
    return Ok(t) }
fun main(): Unit { val m = sum(3)
    when (m) { is Ok -> println("${m.success}")
        is Err -> println(m.error) } }
"#,
        b"drop 0\ndrop 1\ndrop 2\n3\n",
    );
}

/// 整个 `Result` 可连续移动、嵌套，或存入字段与容器。
#[test]
fn stored_closures_move_with_their_result() {
    assert_both_native_entries(
        r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun make(ok: Boolean, own d: D): Result<move () -> Int, String> {
    if (!ok) { return Err("bad") }
    return Ok(move { d.n })
}
fun pass(own r: Result<move () -> Int, String>): Result<move () -> Int, String> { return r }
fun main(): Unit { val m = pass(pass(make(true, D(3))))
    when (m) { is Ok -> println("ok ${m.success()}")
        is Err -> println("err") } }
"#,
        b"ok 3\ndrop 3\n",
    );
    assert_both_native_entries(
        r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun make(ok: Boolean, own d: D): Result<move () -> Int, String> {
    if (!ok) { return Err("bad") }
    return Ok(move { d.n })
}
fun outer(ok: Boolean): Result<Result<move () -> Int, String>, Int> { return Ok(make(ok, D(5))) }
fun use(ok: Boolean): Result<Int, Int> { val inner = outer(ok)?
    when (inner) { is Ok -> { return Ok(inner.success()) }
        is Err -> { return Err(0) } } }
fun main(): Unit { for (i in 0..<2) { val m = use(i == 0)
    when (m) { is Ok -> println("ok ${m.success}")
        is Err -> println("err ${m.error}") } } }
"#,
        b"drop 5\nok 5\ndrop 5\nerr 0\n",
    );
    assert_both_native_entries(
        r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun make(ok: Boolean, own d: D): Result<move () -> Int, String> {
    if (!ok) { return Err("bad") }
    return Ok(move { d.n })
}
class H(val r: Result<move () -> Int, String>)
fun main(): Unit { val h = H(make(true, D(5)))
    println("held")
    val xs = listOf(make(true, D(6)), make(false, D(7)))
    println("size ${xs.size}") }
"#,
        b"held\ndrop 7\nsize 2\ndrop 6\ndrop 5\n",
    );
}

/// 函数引用、无捕获 lambda、多种捕获、多个参数、Unit 返回，以及先绑定或由工厂产生的闭包。
#[test]
fn stored_functions_take_parameters_and_captures() {
    assert_both_native_entries(
        r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun make(ok: Boolean, own s: String, own xs: List<Int>, own rc: Rc<D>): Result<move (Int) -> String, String> {
    if (!ok) { return Err("bad") }
    return Ok(move { k -> "${s} ${xs.size} ${rc.value.n} ${k}" }) }
fun use(ok: Boolean, rc: Rc<D>): Result<Int, String> { val f = make(ok, "s", listOf(1, 2), rc.share())?
    println(f(4))
    println(f(5))
    return Ok(0) }
fun main(): Unit { val rc = Rc<D>(D(7))
    for (i in 0..<3) { when (use(i != 1, rc)) { is Ok -> println("ok")
        is Err -> println("err") } }
    println("last ${rc.value.n}") }
"#,
        b"s 2 7 4\ns 2 7 5\nok\nerr\ns 2 7 4\ns 2 7 5\nok\nlast 7\ndrop 7\n",
    );
    assert_both_native_entries(
        r#"fun twice(n: Int): Int { return n * 2 }
fun pick(k: Int): Result<(Int) -> Int, String> { if (k == 0) { return Ok(::twice) }
    if (k == 1) { return Ok({ n -> n + 1 }) }
    return Err("none") }
fun use(k: Int): Result<Int, String> { val f = pick(k)?
    return Ok(f(20)) }
fun main(): Unit { for (i in 0..<3) { val m = use(i)
    when (m) { is Ok -> println("ok ${m.success}")
        is Err -> println(m.error) }
    val p = pick(i)
    when (p) { is Ok -> println("p ${p.success(5)}")
        is Err -> println(p.error) } } }
"#,
        b"ok 40\np 10\nok 21\np 6\nnone\nnone\n",
    );
    assert_both_native_entries(
        r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun make(own d: D): Result<move (D, String) -> String, String> { return Ok(move { other, label -> "${d.n} ${other.n} ${label}" }) }
fun main(): Unit { val m = make(D(1))
    val o = D(2)
    when (m) { is Ok -> println(m.success(o, "x"))
        is Err -> println("err") }
    println("end ${o.n}") }
"#,
        b"1 2 x\nend 2\ndrop 2\ndrop 1\n",
    );
    assert_both_native_entries(
        r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun make(ok: Boolean, own d: D): Result<move () -> Int, String> {
    if (!ok) { return Err("bad") }
    return Ok(move { d.n })
}
fun apply(f: move () -> Int): Int { return f() * 10 }
fun main(): Unit { val m = make(true, D(1))
    when (m) { is Ok -> println("${apply(m.success)} ${m.success()}")
        is Err -> println("err") }
    println("end") }
"#,
        b"10 1\nend\ndrop 1\n",
    );
    assert_both_native_entries(
        r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun a(own d: D): Result<move () -> Int, String> { return Ok(move { d.n }) }
fun b(own d: D): Result<move () -> Int, String> { return Ok(move { d.n * 100 }) }
fun sum(): Result<Int, String> { val x = a(D(1))?
    val y = b(D(2))?
    return Ok(x() + y()) }
fun main(): Unit { val m = sum()
    when (m) { is Ok -> println("${m.success}")
        is Err -> println("err") } }
"#,
        b"drop 2\ndrop 1\n201\n",
    );
    assert_both_native_entries(
        r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun mk(ok: Boolean, own d: D): Result<move (Int) -> Int, String> { if (!ok) { return Err("bad") }
    return Ok(move { k -> d.n + k }) }
fun num(ok: Boolean): Result<Int, String> { if (!ok) { return Err("num") }
    return Ok(10) }
fun use(ok: Boolean): Result<Int, String> { val m = mk(true, D(1))
    when (m) { is Ok -> { return Ok(m.success(num(ok)?)) }
        is Err -> { return Err(m.error) } } }
fun main(): Unit { for (i in 0..<2) { val r = use(i == 0)
    when (r) { is Ok -> println("ok ${r.success}")
        is Err -> println("err ${r.error}") } } }
"#,
        b"drop 1\nok 11\ndrop 1\nerr num\n",
    );
    assert_both_native_entries(
        r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun mk(own d: D): Result<move () -> Unit, String> { return Ok(move { println("run ${d.n}") }) }
fun use(): Result<Int, String> { val f = mk(D(4))?
    f()
    f()
    return Ok(1) }
fun main(): Unit { val m = mk(D(3))
    when (m) { is Ok -> m.success()
        is Err -> println("err") }
    when (use()) { is Ok -> println("ok")
        is Err -> println("err") } }
"#,
        b"run 3\nrun 4\nrun 4\ndrop 4\nok\ndrop 3\n",
    );
    assert_both_native_entries(
        r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun fac(own d: D): move () -> Int { return move { d.n } }
fun mk(own d: D): Result<move () -> Int, String> { return Ok(fac(d)) }
fun main(): Unit { val m = mk(D(1))
    when (m) { is Ok -> println("${m.success()}")
        is Err -> println("err") } }
"#,
        b"1\ndrop 1\n",
    );
    assert_both_native_entries(
        r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun mk(own d: D): Result<move () -> Int, String> { val f = move { d.n }
    println("pre ${f()}")
    return Ok(f) }
fun main(): Unit { val m = mk(D(1))
    when (m) { is Ok -> println("${m.success()}")
        is Err -> println("err") } }
"#,
        b"pre 1\n1\ndrop 1\n",
    );
    assert_both_native_entries(
        r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun mk(k: Int): Result<() -> Int, String> { if (k < 0) { return Err("neg") }
    return Ok(move { val t = D(k)
        t.n * 2 }) }
fun main(): Unit { val m = mk(6)
    when (m) { is Ok -> println("${m.success()} ${m.success()}")
        is Err -> println(m.error) }
    val e = mk(-1)
    when (e) { is Ok -> println("${e.success()}")
        is Err -> println(e.error) } }
"#,
        b"drop 6\ndrop 6\n12 12\nneg\n",
    );
}

/// 移动后使用与借用捕获逃逸沿用所有权诊断；同一函数类型出现两种布局时拒绝编译，不按错误布局读取。
#[test]
fn stored_function_boundaries_stay_rejected() {
    let directory = TestDirectory::create();
    let source = directory.join("boundary.ko");
    for (command, program, expected) in [
        (
            "check",
            r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun make(ok: Boolean, own d: D): Result<move () -> Int, String> {
    if (!ok) { return Err("bad") }
    return Ok(move { d.n })
}
fun main(): Unit { val m = make(true, D(1))
    val n = m
    when (m) { is Ok -> println("${m.success()}")
        is Err -> println("err") } }
"#,
            "L0131",
        ),
        (
            "check",
            r#"fun f(): Result<() -> Int, String> { val s = "abc"
    return Ok({ s.length }) }
fun main(): Unit { val m = f() }
"#,
            "L0137",
        ),
        (
            "run",
            r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun a(own d: D): Result<move () -> Int, String> { return Ok(move { d.n }) }
fun b(own s: String): Result<move () -> Int, String> { return Ok(move { s.length }) }
fun main(): Unit { val m = a(D(1))
    val n = b("abc")
    println("x") }
"#,
            "UnsupportedNode",
        ),
        (
            "run",
            r#"fun a(own s: String): Result<move () -> Int, String> { return Ok(move { s.length }) }
fun b(own n: Int): Result<move () -> Int, String> { return Ok(move { n }) }
fun main(): Unit { val x = a("abc")
    val y = b(3)
    when (x) { is Ok -> println("${x.success()}")
        is Err -> println(x.error) }
    when (y) { is Ok -> println("${y.success()}")
        is Err -> println(y.error) } }
"#,
            "UnsupportedNode",
        ),
    ] {
        fs::write(&source, program).unwrap();
        let result = run([OsStr::new(command), source.as_os_str()]);
        assert!(!result.status.success(), "{program}: {result:?}");
        assert!(result.stdout.is_empty(), "{program}: {result:?}");
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(stderr.contains(expected), "{program}: {stderr}");
    }
}

#[path = "result_function_payload/residual.rs"]
mod residual;
