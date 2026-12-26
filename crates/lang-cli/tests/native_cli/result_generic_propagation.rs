//! SPEC-1385 (N08)：泛型体内的后缀 `?` 与构造类型实参推断；载荷只移动，不要求 `Copyable`。
use super::{OsStr, TestDirectory, assert_both_native_entries, fs, run};

/// 移植自旧分支 SPEC-0644：同类型与跨类型载体都交付原错误，局部在传播时先清理。
#[test]
fn copyable_generic_success_keeps_the_original_error() {
    assert_both_native_entries(
        r#"class Guard(val label: String, val continued: String) { deinit() { println(this.label) } }

fun input(ok: Boolean, n: Int): Result<Int, String> {
    println("input")
    if (ok) { return Ok(n) }
    return Err("original-${n}")
}

fun <T: Copyable> same(own incoming: Result<T, String>): Result<T, String> {
    val guard = Guard("drop same", "same")
    val success = incoming?
    println(guard.continued)
    return Result.Ok<T, String>(success)
}

fun <T: Copyable> cross(own incoming: Result<T, String>): Result<Long, String> {
    val guard = Guard("drop cross", "cross")
    val success = incoming?
    println(guard.continued)
    return Ok(73L)
}

fun showInt(own result: Result<Int, String>): Unit {
    when (result) {
        is Ok -> if (result.success == 42) { println("ok int") } else { error("value changed") }
        is Err -> println(result.error)
    }
}

fun showLong(own result: Result<Long, String>): Unit {
    when (result) {
        is Ok -> if (result.success == 73L) { println("ok long") } else { error("value changed") }
        is Err -> println(result.error)
    }
}

fun main(): Unit {
    showInt(same<Int>(input(true, 42)))
    showInt(same<Int>(input(false, 29)))
    showLong(cross<Int>(input(true, 42)))
    showLong(cross<Int>(input(false, 51)))
}
"#,
        b"input\nsame\ndrop same\nok int\ninput\ndrop same\noriginal-29\ninput\ncross\ndrop cross\nok long\ninput\ndrop cross\noriginal-51\n",
    );
}

/// 资源在多层泛型传播后恰好析构一次；未使用的载荷在取出处的作用域末尾析构。
#[test]
fn move_only_payloads_propagate_through_generic_functions() {
    assert_both_native_entries(
        r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun make(ok: Boolean, n: Int): Result<D, String> { if (ok) { return Ok(D(n)) }
    return Err("bad ${n}") }
fun <T, E> relay(own r: Result<T, E>): Result<T, E> { val live = D(9)
    val v = r?
    println("mid")
    return Ok(v) }
fun <T, E> twice(own r: Result<T, E>): Result<T, E> { return Ok(relay(relay(r))?) }
fun main(): Unit { for (i in 0..<2) { val m = twice(make(i == 0, i + 1))
    when (m) { is Ok -> println("ok ${m.success.n}")
        is Err -> println("err ${m.error}") } }
    val k = relay<Int, String>(Ok(5))
    when (k) { is Ok -> println("ok ${k.success}")
        is Err -> println(k.error) } }
"#,
        b"mid\ndrop 9\nmid\ndrop 9\nok 1\ndrop 1\ndrop 9\ndrop 9\nerr bad 2\nmid\ndrop 9\nok 5\n",
    );
    assert_both_native_entries(
        r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun make(ok: Boolean, n: Int): Result<D, D> { if (ok) { return Ok(D(n)) }
    return Err(D(n + 10)) }
fun <T, E> check(own r: Result<T, E>): Result<Int, E> { val v = r?
    println("have")
    return Ok(1) }
fun main(): Unit { for (i in 0..<2) { val m = check(make(i == 0, i))
    when (m) { is Ok -> println("ok ${m.success}")
        is Err -> println("err ${m.error.n}") } } }
"#,
        b"have\ndrop 0\nok 1\nerr 11\ndrop 11\n",
    );
    assert_both_native_entries(
        r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
value class P(val x: Int)
fun <T, E> relay(own r: Result<T, E>): Result<T, E> { val v = r?
    return Ok(v) }
fun rc(): Result<Rc<D>, String> { return Ok(Rc<D>(D(1))) }
fun bx(): Result<Box<P>, String> { return Ok(Box<P>(P(2))) }
fun main(): Unit { val a = relay(rc())
    when (a) { is Ok -> println("${a.success.value.n}")
        is Err -> println(a.error) }
    val b = relay(bx())
    when (b) { is Ok -> println("${b.success.value.x}")
        is Err -> println(b.error) } }
"#,
        b"1\n2\ndrop 1\n",
    );
    assert_both_native_entries(
        r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
fun <T, E> relay(own r: Result<T, E>): Result<T, E> { val v = r?
    return Ok(v) }
fun mk(own d: D): Result<move () -> Int, String> { return Ok(move { d.n }) }
fun main(): Unit { val a = relay(mk(D(3)))
    when (a) { is Ok -> println("${a.success()}")
        is Err -> println(a.error) } }
"#,
        b"3\ndrop 3\n",
    );
    assert_both_native_entries(
        r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
class Slot<T>(val tag: Int) { fun put(own r: Result<T, String>): Result<T, String> { println("tag ${this.tag}")
        val v = r?
        return Ok(v) } }
fun mk(ok: Boolean): Result<D, String> { if (ok) { return Ok(D(1)) }
    return Err("no") }
fun main(): Unit { val s = Slot<D>(7)
    for (i in 0..<2) { val m = s.put(mk(i == 0))
        when (m) { is Ok -> println("ok ${m.success.n}")
            is Err -> println(m.error) } } }
"#,
        b"tag 7\nok 1\ndrop 1\ntag 7\nno\n",
    );
}

/// 返回标注里的类型参数属于当前 callable，可直接确定构造的类型实参。
#[test]
fn constructions_in_generic_bodies_use_the_return_annotation() {
    assert_both_native_entries(
        r#"fun <T> wrap(own x: T): Result<T, String> { return Ok(x) }
fun <T, E> flip(own x: E): Result<T, E> = Err(x)
fun <T> nest(own x: T): Result<T, String> { return wrap(x) }
fun main(): Unit { val a = wrap(3)
    when (a) { is Ok -> println("${a.success}")
        is Err -> println(a.error) }
    val b = nest("s")
    when (b) { is Ok -> println(b.success)
        is Err -> println(b.error) }
    val c = flip<Int, String>("e")
    when (c) { is Ok -> println("${c.success}")
        is Err -> println(c.error) } }
"#,
        b"3\ns\ne\n",
    );
    assert_both_native_entries(
        r#"enum class Opt<T> { Some(item: T), None }
fun <T> some(own x: T): Opt<T> { return Opt.Some(x) }
fun <T> none(): Opt<T> { return Opt.None }
fun main(): Unit { val a = some(3)
    when (a) { is Opt.Some -> println("${a.item}")
        is Opt.None -> println("none") }
    val b = none<Int>()
    when (b) { is Opt.Some -> println("${b.item}")
        is Opt.None -> println("none") } }
"#,
        b"3\nnone\n",
    );
}

/// 借用载体、错误类型不同、非 `Result` 返回、重复移动，以及被调方未定的类型参数仍被拒绝。
#[test]
fn generic_propagation_keeps_ownership_and_inference_rules() {
    let directory = TestDirectory::create();
    let source = directory.join("boundary.ko");
    for (command, program, expected) in [
        (
            "check",
            r#"fun <T, E> relay(r: Result<T, E>): Result<T, E> { val v = r?
    return Ok(v) }
fun main(): Unit { println("x") }
"#,
            "L0133",
        ),
        (
            "check",
            r#"fun <T, E, F> relay(own r: Result<T, E>): Result<T, F> { val v = r?
    return Ok(v) }
fun main(): Unit { println("x") }
"#,
            "L0084",
        ),
        (
            "check",
            r#"fun <T> f(own r: Result<T, String>): T { val v = r?
    return v }
fun main(): Unit { println("x") }
"#,
            "L0084",
        ),
        (
            "check",
            r#"fun <T, E> f(own r: Result<T, E>): Result<T, E> { val v = r?
    val w = v
    return Ok(v) }
fun main(): Unit { println("x") }
"#,
            "L0131",
        ),
        (
            "check",
            r#"fun <T> id(own x: T): T { return x }
fun <T> f(own x: T): Result<T, String> { return id(Ok(x)) }
fun main(): Unit { println("x") }
"#,
            "L0144",
        ),
        (
            "check",
            r#"fun <T> f(own r: Result<List<T>, String>): Result<Int, String> { val v = r?
    return Ok(v.size) }
fun main(): Unit { val m = f<Int>(Ok(listOf(1, 2)))
    when (m) { is Ok -> println("${m.success}")
        is Err -> println(m.error) } }
"#,
            "L0165",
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
