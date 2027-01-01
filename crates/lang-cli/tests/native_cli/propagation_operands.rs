//! SPEC-0909：`?` 失败边结束外层调用的待定实参借用与活动视图（V1 验收程序 expr_eval）。
//! 失败边与 `return` 一样结束它们；成功边继续持有，所以每个 owner 在所有路径上恰好析构一次。
use super::assert_both_native_entries;

#[test]
fn propagated_string_argument_is_kept_until_dispatch_or_later_failure() {
    let source = r#"class Guard { deinit() { println("closed") } }
fun part(index: Int, stop: Int): Result<String, String> {
    println("part ${index}")
    if (index == stop) { return Err("bad ${index}") }
    return Ok("v${index}")
}
fun join(a: String, b: String): String { println("join"); return a + b }
fun format(stop: Int): Result<String, String> {
    val guard = Guard()
    return Ok(join(part(1, stop)?, part(2, stop)?))
}
fun show(stop: Int): Unit {
    val result = format(stop)
    when (result) {
        is Ok -> println(result.success)
        is Err -> println(result.error)
    }
}
fun main(): Unit { show(0); show(1); show(2) }
"#;
    let expected = "part 1\npart 2\njoin\nclosed\nv1v2\npart 1\nclosed\nbad 1\npart 1\npart 2\nclosed\nbad 2\n";
    assert_both_native_entries(source, expected.as_bytes());
    let interpolated = source.replace("part(2, stop)?", r#""=${part(2, stop)?}""#);
    assert_both_native_entries(&interpolated, expected.replace("v1v2", "v1=v2").as_bytes());
}

#[test]
fn clone_argument_survives_until_dispatch_or_later_propagation() {
    let source = r#"class Guard { deinit() { println("closed") } }
fun probe(stop: Boolean): Result<Int, String> {
    println("second")
    if (stop) { return Err("stopped") }
    return Ok(7)
}
fun use(s: String, n: Int): String { println("called"); return "${s}=${n}" }
fun format(s: String, stop: Boolean): Result<String, String> {
    val guard = Guard()
    return Ok(use(((s.clone())), probe(stop)?))
}
fun show(s: String, stop: Boolean) {
    val result = format(s, stop)
    when (result) {
        is Ok -> println(result.success)
        is Err -> println(result.error)
    }
}
fun main() { val s = "he" + "ld"; show(s, true); show(s, false); println(s) }
"#;
    assert_both_native_entries(
        source,
        b"second\nclosed\nstopped\nsecond\ncalled\nclosed\nheld=7\nheld\n",
    );
}

/// 实参从左到右求值，按名字交付。失败使方法停止派发，并按定义的逆序清理接收者和外层资源。
#[test]
fn method_propagation_keeps_the_receiver_until_argument_cleanup() {
    let source = r#"class Guard { deinit() { println("closed") } }
class Joiner {
    fun join(a: String, b: String): String { println("join"); return a + b }
    deinit() { println("drop joiner") }
}
fun part(i: Int, stop: Int): Result<String, String> {
    println("part ${i}")
    if (i == stop) return Err("bad ${i}")
    return Ok("v${i}")
}
fun format(stop: Int): Result<String, String> {
    val guard = Guard()
    val j = Joiner()
    return Ok(j.join(part(1, stop)?, part(2, stop)?))
}
fun show(stop: Int) {
    val result = format(stop)
    when (result) {
        is Ok -> println(result.success)
        is Err -> println(result.error)
    }
}
fun main() { show(0); show(1); show(2) }
"#;
    let expected = concat!(
        "part 1\npart 2\njoin\ndrop joiner\nclosed\nv1v2\n",
        "part 1\ndrop joiner\nclosed\nbad 1\n",
        "part 1\npart 2\ndrop joiner\nclosed\nbad 2\n",
    );
    assert_both_native_entries(source, expected.as_bytes());
    let named = source.replace(
        "j.join(part(1, stop)?, part(2, stop)?)",
        "j.join(b = part(1, stop)?, a = part(2, stop)?)",
    );
    assert_both_native_entries(&named, expected.replace("v1v2", "v2v1").as_bytes());
    let temporary = |source: &str| {
        source
            .replace("val j = Joiner()", "")
            .replace("j.join", "Joiner().join")
    };
    assert_both_native_entries(&temporary(source), expected.as_bytes());
    // 分组不改变接收者的求值位置，构造参数的副作用必须先于每一次 part(1, stop)。
    let observed = temporary(&named)
        .replace(
            "class Joiner {",
            "fun enter(): Int { println(\"enter\"); return 0 }\nclass Joiner(val id: Int) {",
        )
        .replace("Joiner().join", "((Joiner(enter()))).join")
        .replace("part(1, stop)?", "((part(1, stop)?))");
    let observed_output = expected
        .replace("part 1", "enter\npart 1")
        .replace("v1v2", "v2v1");
    assert_both_native_entries(&observed, observed_output.as_bytes());
    let literal = source.replace("part(1, stop)?", r#""first""#);
    // 括号是完整实参的一部分，常量的临时值仍由括号内的 FIRST 物化。
    let grouped = format!(
        "const val FIRST: String = \"first\"\n{}",
        source.replace("part(1, stop)?", "(FIRST)")
    );
    let expected_first = concat!(
        "part 2\njoin\ndrop joiner\nclosed\nfirstv2\n",
        "part 2\njoin\ndrop joiner\nclosed\nfirstv2\n",
        "part 2\ndrop joiner\nclosed\nbad 2\n",
    );
    assert_both_native_entries(&literal, expected_first.as_bytes());
    assert_both_native_entries(&grouped, expected_first.as_bytes());
    assert_both_native_entries(&temporary(&grouped), expected_first.as_bytes());
    let concat = temporary(&source.replace("part(1, stop)?", r#"(("fir")) + "st""#));
    assert_both_native_entries(&concat, expected_first.as_bytes());
}

/// 同一退出点先归还内层方法的实参和接收者。内层已派发时，后续失败只能清理外层。
#[test]
fn method_propagation_distinguishes_nested_temporary_receivers() {
    let source = r#"const val LEFT: String = "("
class Joiner(val id: Int) {
    fun join(a: String, b: String, c: String): String {
        println("join ${this.id}")
        return a + b + c
    }
    deinit() { println("drop ${this.id}") }
}
fun part(i: Int, stop: Int): Result<String, String> {
    println("part ${i}")
    if (i == stop) return Err("bad ${i}")
    return Ok("v${i}")
}
fun format(stop: Int): Result<String, String> {
    return Ok(Joiner(1).join(
        part(1, stop)?,
        ((Joiner(2))).join(((LEFT)), ((part(2, stop)?)), ")"),
        part(3, stop)?
    ))
}
fun show(stop: Int) {
    val result = format(stop)
    when (result) {
        is Ok -> println(result.success)
        is Err -> println(result.error)
    }
}
fun main() { show(0); show(1); show(2); show(3) }
"#;
    assert_both_native_entries(
        source,
        b"part 1\npart 2\njoin 2\ndrop 2\npart 3\njoin 1\ndrop 1\nv1(v2)v3\n\
          part 1\ndrop 1\nbad 1\n\
          part 1\npart 2\ndrop 2\ndrop 1\nbad 2\n\
          part 1\npart 2\njoin 2\ndrop 2\npart 3\ndrop 1\nbad 3\n",
    );
    // 内层普通函数已释放分组实参，外层的第三次传播不能再把它算作待清理的值。
    let direct = source
        .replace("((Joiner(2))).join", "wrap")
        .replace(
            "fun part(",
            "fun wrap(a: String, b: String, c: String): String { println(\"wrap\"); return a + b + c }\nfun part(",
        );
    assert_both_native_entries(
        &direct,
        b"part 1\npart 2\nwrap\npart 3\njoin 1\ndrop 1\nv1(v2)v3\n\
          part 1\ndrop 1\nbad 1\n\
          part 1\npart 2\ndrop 1\nbad 2\n\
          part 1\npart 2\nwrap\npart 3\ndrop 1\nbad 3\n",
    );
}

#[test]
fn propagation_in_a_later_argument_releases_its_temporary_iteration_before_dispatch() {
    assert_both_native_entries(
        r#"class Item(val id: Int) { deinit() { println("drop ${this.id}") } }
fun part(index: Int, stop: Int): Result<String, String> {
    println("part ${index}")
    if (index == stop) { return Err("bad ${index}") }
    return Ok("v${index}")
}
fun join(a: String, b: String): String { println("join"); return a + b }
fun format(stop: Int): Result<String, String> {
    val guard = Item(9)
    return Ok(join(part(1, stop)?, if (stop != 4) {
        for (item in listOf(Item(2), Item(3))) {
            val body = Item(8)
            if (stop == 5 && item.id == 2) { continue }
            if (stop == 6) { return Err("early") }
            val text = part(item.id, stop)?
            println(text)
            if (stop == 7) { break }
        }
        "ok"
    } else "skip"))
}
fun show(stop: Int): Unit {
    val result = format(stop)
    when (result) {
        is Ok -> println(result.success)
        is Err -> println(result.error)
    }
}
fun main(): Unit { show(0); show(1); show(2); show(3); show(4); show(5); show(6); show(7) }
"#,
        b"part 1\npart 2\nv2\ndrop 8\npart 3\nv3\ndrop 8\ndrop 3\ndrop 2\njoin\ndrop 9\nv1ok\n\
          part 1\ndrop 9\nbad 1\npart 1\npart 2\ndrop 8\ndrop 3\ndrop 2\ndrop 9\nbad 2\n\
          part 1\npart 2\nv2\ndrop 8\npart 3\ndrop 8\ndrop 3\ndrop 2\ndrop 9\nbad 3\n\
          part 1\njoin\ndrop 9\nv1skip\n\
          part 1\ndrop 8\npart 3\nv3\ndrop 8\ndrop 3\ndrop 2\njoin\ndrop 9\nv1ok\n\
          part 1\ndrop 8\ndrop 3\ndrop 2\ndrop 9\nearly\n\
          part 1\npart 2\nv2\ndrop 8\ndrop 3\ndrop 2\njoin\ndrop 9\nv1ok\n",
    );
}

#[test]
fn propagation_in_sequential_iteration_cleans_body_then_source_then_outer_scope() {
    let source = r#"class Item(val id: Int) { deinit() { println("drop ${this.id}") } }
fun read(item: Item, stop: Int): Result<Int, String> {
    println("read ${item.id}")
    if (item.id == stop) { return Err("bad ${item.id}") }
    return Ok(item.id + 10)
}
fun scan(stop: Int): Result<String, String> {
    val outer = Item(90)
    for (item in listOf(Item(1), Item(2), Item(3))) {
        val first = Item(70)
        val last = Item(80)
        val n = read(item, stop)?
        println("kept ${item.id}=${n}")
    }
    return Ok("done")
}
fun show(stop: Int): Unit {
    val result = scan(stop)
    when (result) {
        is Ok -> println(result.success)
        is Err -> println(result.error)
    }
}
fun main(): Unit { show(0); show(2) }
"#;
    let expected = b"read 1\nkept 1=11\ndrop 80\ndrop 70\nread 2\nkept 2=12\ndrop 80\ndrop 70\n\
        read 3\nkept 3=13\ndrop 80\ndrop 70\ndrop 3\ndrop 2\ndrop 1\ndrop 90\ndone\n\
        read 1\nkept 1=11\ndrop 80\ndrop 70\nread 2\ndrop 80\ndrop 70\n\
        drop 3\ndrop 2\ndrop 1\ndrop 90\nbad 2\n";
    for provider in ["listOf", "arrayOf", "mutableListOf"] {
        assert_both_native_entries(&source.replace("listOf", provider), expected);
    }
}

// Both entries have the same drop marker because Map destruction does not
// guarantee any order between entries. Reads must follow insertion order.
const MAP_ITERATION: &str = r#"
class Item(val id: Int) { deinit() { println("item") } }
class Guard(val id: Int) { deinit() { println("guard ${this.id}") } }
fun read(value: Item, stop: Int): Result<Int, String> {
    println("read ${value.id}")
    if (value.id == stop) { return Err("bad ${value.id}") }
    return Ok(value.id + 10)
}
fun scan(rows: Map<Int, Item>, stop: Int): Result<String, String> {
    val outer = Guard(9)
    for ((key, value) in rows) {
        val first = Guard(7)
        val last = Guard(8)
        val n = read(value, stop)?
        println("${key}:${value.id}=${n}")
    }
    return Ok("done")
}
fun show(own rows: Map<Int, Item>, stop: Int) {
    val result = scan(rows, stop)
    println("size ${rows.size}")
    when (result) {
        is Ok -> println(result.success)
        is Err -> println(result.error)
    }
}
fun main() {
    show(mapOf(Pair(8, Item(2)), Pair(3, Item(1))), 0)
    show(mapOf(Pair(8, Item(2)), Pair(3, Item(1))), 2)
    show(mapOf(Pair(8, Item(2)), Pair(3, Item(1))), 1)
    show(mapOf(), 0)
}
"#;

#[test]
fn propagation_in_borrowed_map_returns_the_source_to_its_caller() {
    assert_both_native_entries(
        MAP_ITERATION,
        b"read 2\n8:2=12\nguard 8\nguard 7\nread 1\n3:1=11\nguard 8\nguard 7\n\
          guard 9\nsize 2\ndone\nitem\nitem\n\
          read 2\nguard 8\nguard 7\nguard 9\nsize 2\nbad 2\nitem\nitem\n\
          read 2\n8:2=12\nguard 8\nguard 7\nread 1\nguard 8\nguard 7\n\
          guard 9\nsize 2\nbad 1\nitem\nitem\nguard 9\nsize 0\ndone\n",
    );
}

#[test]
fn propagation_in_local_map_drops_entries_between_body_and_outer_guard() {
    let source = MAP_ITERATION
        .replace("scan(rows:", "scan(own input:")
        .replace("    for ((key", "    val rows = input\n    for ((key")
        .replace(r#"println("size ${rows.size}")"#, "");
    assert_both_native_entries(
        &source,
        b"read 2\n8:2=12\nguard 8\nguard 7\nread 1\n3:1=11\nguard 8\nguard 7\n\
          item\nitem\nguard 9\ndone\n\
          read 2\nguard 8\nguard 7\nitem\nitem\nguard 9\nbad 2\n\
          read 2\n8:2=12\nguard 8\nguard 7\nread 1\nguard 8\nguard 7\n\
          item\nitem\nguard 9\nbad 1\nguard 9\ndone\n",
    );
}

/// 后续实参尚未交付。传播出错应先清理每层循环体和临时 Map，再清理外围局部。
#[test]
fn propagation_in_nested_temporary_maps_releases_each_source_once_before_return() {
    let source = r#"
class Item(val id: Int) { deinit() { println("drop ${this.id}") } }
fun make(id: Int): Map<Int, Item> {
    println("make ${id}")
    return mapOf(Pair(id, Item(id)))
}
fun makeList(id: Int): List<Item> {
    println("make ${id}")
    return listOf(Item(id))
}
fun part(id: Int, stop: Int): Result<String, String> {
    println("part ${id}")
    if (id == stop) { return Err("bad ${id}") }
    return Ok("v${id}")
}
fun join(a: String, b: String): String { println("join"); return a + b }
fun format(stop: Int): Result<String, String> {
    val guard = Item(9)
    return Ok(join(part(1, stop)?, if (stop != 4) {
        for ((a, u) in make(2)) {
            val middle = Item(8)
            for ((b, v) in make(3)) {
                val inner = Item(7)
                if (stop == 5) { break }
                if (stop == 6) { continue }
                if (stop == 7) { return Err("exit") }
                val r = part(v.id, stop)?
                println("${a}:${u.id} ${b}:${v.id} ${r}")
            }
        }
        "ok"
    } else "skip"))
}
fun show(stop: Int) {
    val result = format(stop)
    when (result) {
        is Ok -> println(result.success)
        is Err -> println(result.error)
    }
}
fun main() { show(0); show(1); show(3); show(4); show(5); show(6); show(7) }
"#;
    let expected = b"part 1\nmake 2\nmake 3\npart 3\n2:2 3:3 v3\ndrop 7\ndrop 3\ndrop 8\ndrop 2\njoin\ndrop 9\nv1ok\n\
          part 1\ndrop 9\nbad 1\n\
          part 1\nmake 2\nmake 3\npart 3\ndrop 7\ndrop 3\ndrop 8\ndrop 2\ndrop 9\nbad 3\n\
          part 1\njoin\ndrop 9\nv1skip\n\
          part 1\nmake 2\nmake 3\ndrop 7\ndrop 3\ndrop 8\ndrop 2\njoin\ndrop 9\nv1ok\n\
          part 1\nmake 2\nmake 3\ndrop 7\ndrop 3\ndrop 8\ndrop 2\njoin\ndrop 9\nv1ok\n\
          part 1\nmake 2\nmake 3\ndrop 7\ndrop 3\ndrop 8\ndrop 2\ndrop 9\nexit\n";
    assert_both_native_entries(source, expected);
    for (binding, replacement, key, literal) in [
        ("(a, u) in make", "u in makeList", "${a}", "2"),
        ("(b, v) in make", "v in makeList", "${b}", "3"),
    ] {
        let mixed = source.replace(binding, replacement).replace(key, literal);
        assert_both_native_entries(&mixed, expected);
    }
}

/// 括号不增加持有者。耗尽和循环体内传播都会释放来源，循环外再次传播时来源已退出。
#[test]
fn propagation_after_a_grouped_temporary_loop_does_not_retain_the_source() {
    let source = r#"
class Item(val id: Int) { deinit() { println("drop ${this.id}") } }
fun read(n: Int, stop: Int): Result<String, String> {
    println("read ${n}")
    if (n == stop) { return Err("bad ${n}") }
    return Ok("v${n}")
}
fun scan(stop: Int): Result<String, String> {
    for ((key, item) in (mapOf(Pair(1, Item(2))))) {
        val text = read(item.id, stop)?
        println(text)
    }
    return Ok(read(3, stop)?)
}
fun show(stop: Int) {
    val result = scan(stop)
    when (result) {
        is Ok -> println(result.success)
        is Err -> println(result.error)
    }
}
fun main() { show(0); show(2); show(3) }
"#;
    let expected = b"read 2\nv2\ndrop 2\nread 3\nv3\nread 2\ndrop 2\nbad 2\n\
        read 2\nv2\ndrop 2\nread 3\nbad 3\n";
    assert_both_native_entries(source, expected);
    let list = source.replace(
        "(key, item) in (mapOf(Pair(1, Item(2))))",
        "item in ((listOf(Item(2))))",
    );
    assert_both_native_entries(&list, expected);
}

/// 同一实参表中的两个 `?`：第二个失败时，已借给外层调用的 `r` 先结束借用再析构一次。
#[test]
fn second_propagation_in_one_argument_list_ends_the_pending_call_loans() {
    assert_both_native_entries(
        r#"
class Res(val id: Int) { deinit() { println("drop ${this.id}") } }
fun pick(k: Int): Result<Int, String> = if (k < 0) Err("neg ${k}") else Ok(k)
fun use(r: Res, a: Int, b: Int): Int = r.id + a + b
fun f(x: Int, y: Int): Result<Int, String> {
    val r = Res(9)
    return Ok(use(r, pick(x)?, pick(y)?))
}
fun show(r: Result<Int, String>): Unit { when (r) { is Ok -> println("ok ${r.success}"); is Err -> println("err " + r.error) } }
fun main(): Unit { show(f(1, 2)); show(f(1, -2)); show(f(-1, 2)) }
"#,
        b"drop 9\nok 12\ndrop 9\nerr neg -2\ndrop 9\nerr neg -1\n",
    );
}

/// 借用 enum 的 `is` 臂内对 Box 字段投影调用 `?`：失败边结束臂内视图，递归求值不提前析构。
#[test]
fn propagation_inside_a_borrowed_case_arm_ends_its_views_on_the_error_edge() {
    assert_both_native_entries(
        r#"
class Res(val id: Int) { deinit() { println("drop ${this.id}") } }
enum class Tree { Leaf(v: Int), Node(tag: Res, left: Box<Tree>, right: Box<Tree>) }
fun sum(t: Tree): Result<Int, String> = when (t) {
    is Tree.Leaf -> if (t.v < 0) Err("bad ${t.v}") else Ok(t.v)
    is Tree.Node -> Ok(t.tag.id + sum(t.left.value)? + sum(t.right.value)?)
}
fun show(r: Result<Int, String>): Unit { when (r) { is Ok -> println("ok ${r.success}"); is Err -> println("err " + r.error) } }
fun main(): Unit {
    val good = Tree.Node(Res(1), Box(Tree.Leaf(2)), Box(Tree.Node(Res(3), Box(Tree.Leaf(4)), Box(Tree.Leaf(5)))))
    show(sum(good))
    val bad = Tree.Node(Res(6), Box(Tree.Leaf(7)), Box(Tree.Leaf(-8)))
    show(sum(bad))
    println("end")
}
"#,
        b"ok 15\nerr bad -8\nend\ndrop 6\ndrop 3\ndrop 1\n",
    );
}

/// N08: 具名 `var` 普通类的 `inout` 方法在前序 `String` 字面量已借入后，后续实参经 `?` 传播退出。
#[test]
fn inout_receiver_method_with_prefix_string_and_result_propagation_on_both_entries() {
    assert_both_native_entries(
        r#"
class Log(var text: String) {
    inout fun add(label: String, delta: Int): Int {
        text = text + label
        return delta
    }
}
fun maybe(ok: Boolean): Result<Int, String> = if (ok) Ok(5) else Err("e")
fun run(ok: Boolean): Result<Int, String> {
    var log = Log("init:")
    val n = log.add("a", maybe(ok)?)
    println(log.text)
    return Ok(n)
}
fun show(r: Result<Int, String>): Unit {
    when (r) {
        is Ok -> println("ok ${r.success}")
        is Err -> println("err " + r.error)
    }
}
fun main(): Unit {
    show(run(true))
    show(run(false))
}
"#,
        b"init:a
ok 5
err e
",
    );
}

#[test]
fn inout_method_propagation_ends_borrowed_string_args_before_drop() {
    assert_both_native_entries(
        r#"
fun label(ok: Boolean): Result<String, String> {
    if (!ok) { return Err("bad label".clone()) }
    return Ok("lbl".clone())
}
fun step(x: Int): Result<Int, String> {
    if (x < 0) { return Err("neg".clone()) }
    return Ok(x + 1)
}
class Log(var count: Int) {
    deinit() { println("drop log") }
    inout fun record(borrow msg: String, n: Int): Int {
        println(msg)
        this.count = this.count + n
        return this.count
    }
    inout fun recordTwo(borrow a: String, borrow b: String, n: Int): Int {
        println("${a}:${b}")
        this.count = this.count + n
        return this.count
    }
}
fun single(x: Int): Result<Int, String> {
    var log = Log(0)
    return Ok(log.record("hi".clone(), step(x)?))
}
fun two(x: Int): Result<Int, String> {
    var log = Log(0)
    return Ok(log.recordTwo("one".clone(), "two".clone(), step(x)?))
}
fun chained(ok: Boolean, x: Int): Result<Int, String> {
    var log = Log(0)
    return Ok(log.record(label(ok)?, step(x)?))
}
fun show(r: Result<Int, String>): Unit {
    when (r) {
        is Ok -> println("ok ${r.success}")
        is Err -> println(r.error)
    }
}
fun main(): Unit {
    show(single(5))
    show(single(-1))
    show(two(5))
    show(two(-1))
    show(chained(true, 5))
    show(chained(false, 5))
    show(chained(true, -1))
}
"#,
        b"hi\ndrop log\nok 6\ndrop log\nneg\none:two\ndrop log\nok 6\ndrop log\nneg\nlbl\ndrop log\nok 6\ndrop log\nbad label\ndrop log\nneg\n",
    );
}

#[test]
fn inout_method_propagation_named_singleton_result_on_both_entries() {
    let fixture = include_str!("propagation_operands.rs")
        .split_once("fn inout_method_propagation_ends_borrowed_string_args_before_drop() {")
        .expect("authoritative native source")
        .1;
    let raw = fixture
        .split_once("r#\"")
        .expect("original source start")
        .1
        .split_once("\"#,")
        .expect("original source end")
        .0;
    let source = raw.replacen("show(single(5))", "show(single(x = 5))", 1);
    assert_ne!(source, raw);
    assert_both_native_entries(&source,
        b"hi\ndrop log\nok 6\ndrop log\nneg\none:two\ndrop log\nok 6\ndrop log\nneg\nlbl\ndrop log\nok 6\ndrop log\nbad label\ndrop log\nneg\n");
}

#[test]
fn result_and_enum_string_field_interpolation_on_both_entries() {
    assert_both_native_entries(
        r#"
enum class Msg { Info(text: String), Code(n: Int) }

fun num(x: Int): Result<Int, String> {
    if (x < 0) { return Err("neg".clone()) }
    return Ok(x)
}

fun text(x: Int): Result<String, Int> {
    if (x < 0) { return Err(x) }
    return Ok("pos".clone())
}

fun main(): Unit {
    val r1 = num(-1)
    when (r1) {
        is Ok -> println("ok ${r1.success}")
        is Err -> {
            println("err ${r1.error}")
            println("again ${r1.error}")
        }
    }
    val r2 = num(7)
    when (r2) {
        is Ok -> println("ok ${r2.success}")
        is Err -> println("err ${r2.error}")
    }
    val r3 = text(1)
    when (r3) {
        is Ok -> println("ok ${r3.success}")
        is Err -> println("err ${r3.error}")
    }
    val r4 = text(-3)
    when (r4) {
        is Ok -> println("ok ${r4.success}")
        is Err -> println("err ${r4.error}")
    }
    val m = Msg.Info("hello".clone())
    when (m) {
        is Msg.Info -> println("info ${m.text}")
        is Msg.Code -> println("code ${m.n}")
    }
}
"#,
        b"err neg\nagain neg\nok 7\nok pos\nerr -3\ninfo hello\n",
    );
}
