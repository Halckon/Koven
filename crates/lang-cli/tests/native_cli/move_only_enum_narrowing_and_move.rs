//! 可空 MoveOnly `enum class` 非空收窄后的 `when`/`is`/`&& is`，以及分支内移动按变体细化的自有枚举（SPEC-1335 G5）。
use super::assert_both_native_entries;

#[test]
fn nullable_move_only_enum_narrowed_when_and_is() {
    assert_both_native_entries(
        r#"
class Payload(val s: String) {
    deinit() { println("drop:" + this.s) }
}

enum class E {
    A(p: Payload),
    B
}

enum class Res<T> {
    Ok(v: T),
    Err(msg: String)
}

fun mk(flag: Int): E? =
    if (flag == 1) E.A(Payload("opt")) else if (flag == 2) E.B else null

fun show_when(e: E?): Unit {
    if (e != null) {
        when (e) {
            is E.A -> println("param:" + e.p.s)
            E.B -> println("param:b")
        }
    } else {
        println("param:null")
    }
}

fun show_and_is(e: E?): Unit {
    if (e != null && e is E.A) {
        println("and:" + e.p.s)
    } else {
        println("and:no")
    }
}

fun mk_res(): Res<Payload>? = Res.Ok<Payload>(Payload("gen"))

fun main(): Unit {
    val e1 = mk(1)
    if (e1 != null) {
        when (e1) {
            is E.A -> println("local:" + e1.p.s)
            E.B -> println("local:b")
        }
    }

    val e2 = mk(2)
    if (e2 != null) {
        when (e2) {
            is E.A -> println("local2:" + e2.p.s)
            E.B -> println("local2:b")
        }
    }

    val e3 = mk(1)
    if (e3 != null && e3 is E.A) {
        println("local_and:" + e3.p.s)
    }

    show_when(E.A(Payload("p1")))
    show_when(E.B)
    show_when(null)

    show_and_is(E.A(Payload("p2")))
    show_and_is(E.B)
    show_and_is(null)

    val xs = listOf<E?>(E.A(Payload("l1")), null, E.B)
    for (item in xs) {
        if (item != null) {
            when (item) {
                is E.A -> println("for:" + item.p.s)
                E.B -> println("for:b")
            }
        } else {
            println("for:null")
        }
    }

    val r = mk_res()
    if (r != null) {
        when (r) {
            is Res.Ok -> println("res:" + r.v.s)
            is Res.Err -> println("res:" + r.msg)
        }
    }
}
"#,
        b"local:opt\nlocal2:b\nlocal_and:opt\nparam:p1\ndrop:p1\nparam:b\nparam:null\nand:p2\ndrop:p2\nand:no\nand:no\nfor:l1\nfor:null\nfor:b\nres:gen\ndrop:gen\ndrop:l1\ndrop:opt\ndrop:opt\n",
    );
}

#[test]
fn owned_move_only_enum_moved_inside_case_branch() {
    assert_both_native_entries(
        r#"
class Payload(val s: String) {
    deinit() { println("drop:" + this.s) }
}

enum class E {
    A(p: Payload),
    B
}

enum class Res<T> {
    Ok(v: T),
    Err(msg: String)
}

fun take(own e: E): Unit {
    when (e) {
        is E.A -> println("took:" + e.p.s)
        E.B -> println("took:b")
    }
}

fun keep_a(own e: E): E {
    when (e) {
        is E.A -> return e
        E.B -> return E.A(Payload("fallback"))
    }
}

fun consume_res(own r: Res<Payload>): Unit {
    when (r) {
        is Res.Ok -> println("ok:" + r.v.s)
        is Res.Err -> println("err:" + r.msg)
    }
}

fun run_when_take(): Unit {
    val e1: E = E.A(Payload("m1"))
    when (e1) {
        is E.A -> take(e1)
        E.B -> println("b")
    }
}

fun run_when_rebind(): Unit {
    val e2: E = keep_a(E.A(Payload("kept")))
    when (e2) {
        is E.A -> {
            val moved: E = e2
            when (moved) {
                is E.A -> println("rebound:" + moved.p.s)
                E.B -> println("b")
            }
        }
        E.B -> println("b")
    }
}

fun run_if_both_take(): Unit {
    val e3: E = E.A(Payload("if_m"))
    if (e3 is E.A) {
        take(e3)
    } else {
        take(e3)
    }
}

fun run_generic_when_take(): Unit {
    val r = Res.Ok<Payload>(Payload("gm"))
    when (r) {
        is Res.Ok -> consume_res(r)
        is Res.Err -> println(r.msg)
    }
}

fun main(): Unit {
    run_when_take()
    run_when_rebind()
    run_if_both_take()
    run_generic_when_take()
}
"#,
        b"took:m1\ndrop:m1\nrebound:kept\ndrop:kept\ntook:if_m\ndrop:if_m\nok:gm\ndrop:gm\n",
    );
}

#[test]
fn box_value_move_only_enum_when_and_is() {
    assert_both_native_entries(
        r#"
class Payload(val s: String) {
    deinit() { println("drop:" + this.s) }
}

enum class E {
    A(p: Payload),
    B
}

class Holder(val b: Box<E>)

fun check_param(b: Box<E>): String = when (b.value) {
    is E.A -> "param:a"
    is E.B -> "param:b"
}

fun check_param_is(b: Box<E>): Boolean = b.value is E.A

fun check_nullable_box(b: Box<E>?): String =
    if (b != null && b.value is E.A) "opt:a" else "opt:no"

fun main(): Unit {
    val b1: Box<E> = Box(E.A(Payload("local1")))
    when (b1.value) {
        is E.A -> println("when:a")
        is E.B -> println("when:b")
    }
    if (b1.value is E.A) { println("is:a") }
    if (b1.value !is E.B) { println("not_is:b") }

    val b2: Box<E> = Box(E.B)
    when (b2.value) {
        is E.A -> println("when2:a")
        is E.B -> println("when2:b")
    }

    println(check_param(b1))
    println(check_param(b2))
    if (check_param_is(b1)) { println("param_is:true") }
    if (!check_param_is(b2)) { println("param_is:false") }

    val h = Holder(Box(E.A(Payload("field"))))
    when (h.b.value) {
        is E.A -> println("holder:a")
        is E.B -> println("holder:b")
    }
    if (h.b.value is E.A) { println("holder_is:a") }

    if (Box<E>(E.A(Payload("tmp"))).value is E.A) { println("tmp:a") }

    val opt: Box<E>? = Box(E.A(Payload("opt")))
    println(check_nullable_box(opt))
    println(check_nullable_box(null))
}
"#,
        b"when:a\nis:a\nnot_is:b\nwhen2:b\nparam:a\nparam:b\nparam_is:true\nparam_is:false\nholder:a\nholder_is:a\ndrop:tmp\ntmp:a\nopt:a\nopt:no\ndrop:opt\ndrop:field\ndrop:local1\n",
    );
}

#[test]
fn rc_value_move_only_enum_when_and_is() {
    assert_both_native_entries(
        r#"
class Payload(val s: String) {
    deinit() { println("drop:" + this.s) }
}

enum class E {
    A(p: Payload),
    B
}

class Holder(val r: Rc<E>)

fun check_param(r: Rc<E>): String = when (r.value) {
    is E.A -> "param:a"
    is E.B -> "param:b"
}

fun check_param_is(r: Rc<E>): Boolean = r.value is E.A

fun check_nullable_rc(r: Rc<E>?): String =
    if (r != null && r.value is E.A) "opt:a" else "opt:no"

fun main(): Unit {
    val r1: Rc<E> = Rc(E.A(Payload("local1")))
    val r1_shared: Rc<E> = r1.share()
    when (r1.value) {
        is E.A -> println("when:a")
        is E.B -> println("when:b")
    }
    if (r1.value is E.A) { println("is:a") }
    if (r1_shared.value !is E.B) { println("not_is:b") }

    val r2: Rc<E> = Rc(E.B)
    when (r2.value) {
        is E.A -> println("when2:a")
        is E.B -> println("when2:b")
    }

    println(check_param(r1))
    println(check_param(r2))
    if (check_param_is(r1)) { println("param_is:true") }
    if (!check_param_is(r2)) { println("param_is:false") }

    val h = Holder(Rc(E.A(Payload("field"))))
    when (h.r.value) {
        is E.A -> println("holder:a")
        is E.B -> println("holder:b")
    }
    if (h.r.value is E.A) { println("holder_is:a") }

    if (Rc<E>(E.A(Payload("tmp"))).value is E.A) { println("tmp:a") }

    val opt: Rc<E>? = Rc(E.A(Payload("opt")))
    println(check_nullable_rc(opt))
    println(check_nullable_rc(null))
}
"#,
        b"when:a\nis:a\nnot_is:b\nwhen2:b\nparam:a\nparam:b\nparam_is:true\nparam_is:false\nholder:a\nholder_is:a\ndrop:tmp\ntmp:a\nopt:a\nopt:no\ndrop:opt\ndrop:field\ndrop:local1\n",
    );
}

#[test]
fn rc_nullable_payload_construction_and_checks() {
    assert_both_native_entries(
        r#"
class Payload(val s: String) {
    deinit() { println("drop:" + this.s) }
}

enum class E {
    A(p: Payload),
    B
}

fun main(): Unit {
    val r1: Rc<E?> = Rc(E.A(Payload("e1")))
    when (r1.value) {
        is E.A -> println("r1:a")
        is E.B -> println("r1:b")
        null -> println("r1:null")
    }
    if (r1.value is E.A) { println("r1:is_a") }
    if (r1.value !is E.B) { println("r1:not_b") }

    val r2: Rc<E?> = Rc(null)
    when (r2.value) {
        is E.A -> println("r2:a")
        is E.B -> println("r2:b")
        null -> println("r2:null")
    }

    val r3: Rc<Payload?> = Rc(Payload("p1"))
    if (r3.value != null) { println("r3:non_null") }

    val r4: Rc<String?> = Rc("hi")
    if (r4.value != null) { println("r4:non_null") }
}
"#,
        b"r1:a\nr1:is_a\nr1:not_b\nr2:null\nr3:non_null\nr4:non_null\ndrop:p1\ndrop:e1\n",
    );
}

#[test]
fn tested_field_and_wrapper_enum_value_case_when() {
    assert_both_native_entries(
        r#"
class Payload(val s: String) {
    deinit() { println("drop:" + this.s) }
}

enum class E {
    A(p: Payload),
    B
}

class Holder(val e: E)

fun main(): Unit {
    val h1 = Holder(E.B)
    when (h1.e) {
        is E.A -> println("h1:a")
        E.B -> println("h1:b")
    }
    val h2 = Holder(E.A(Payload("hp")))
    when (h2.e) {
        is E.A -> println("h2:a")
        E.B -> println("h2:b")
    }

    val b1: Box<E> = Box(E.B)
    when (b1.value) {
        is E.A -> println("b1:a")
        E.B -> println("b1:b")
    }

    val r1: Rc<E> = Rc(E.B)
    when (r1.value) {
        is E.A -> println("r1:a")
        E.B -> println("r1:b")
    }

    val r2: Rc<E?> = Rc(E.B)
    when (r2.value) {
        is E.A -> println("r2:a")
        E.B -> println("r2:b")
        null -> println("r2:null")
    }
}
"#,
        b"h1:b\nh2:a\nb1:b\nr1:b\nr2:b\ndrop:hp\n",
    );
}

#[test]
fn rc_nullable_when_and_string_value_equality_concat() {
    assert_both_native_entries(
        r#"
class P(val name: String)

fun main(): Unit {
    val rp1: Rc<P?> = Rc(P("ok"))
    when (rp1.value) {
        null -> println("rp1:null")
        else -> println("rp1:ok")
    }
    val rp2: Rc<P?> = Rc(null)
    when (rp2.value) {
        null -> println("rp2:null")
        else -> println("rp2:ok")
    }

    val rs1: Rc<String?> = Rc("hi")
    when (rs1.value) {
        null -> println("rs1:null")
        else -> println("rs1:ok")
    }
    val rs2: Rc<String?> = Rc("hi")
    when (rs2.value) {
        null -> println("rs2:null")
        "hi" -> println("rs2:hi")
        else -> println("rs2:other")
    }
    val rs3: Rc<String?> = Rc(null)
    when (rs3.value) {
        null -> println("rs3:null")
        "hi" -> println("rs3:hi")
        else -> println("rs3:other")
    }
    val rs4: Rc<String?> = Rc("hi")
    when (rs4.value) {
        "hi" -> println("rs4:hi")
        else -> println("rs4:other")
    }
    val rs5: Rc<String?> = Rc("hi")
    val out1 = when (rs5.value) {
        null -> "null"
        "hi" -> "hi"
        else -> "other"
    }
    val out2 = when (rs5.value) {
        null -> "null"
        else -> "ok"
    }
    println("rs5:" + out1 + ":" + out2)

    val r: Rc<String> = Rc("hi")
    when (r.value) {
        "hi" -> println("rw:hi")
        else -> println("rw:other")
    }
    if (r.value == "hi") { println("eq:l") } else { println("eq:no") }
    if ("hi" == r.value) { println("eq:r") } else { println("eq:no") }
    if (r.value != "bye") { println("neq:ok") } else { println("neq:no") }
    println("cat:" + r.value + "!")
}
"#,
        b"rp1:ok\nrp2:null\nrs1:ok\nrs2:hi\nrs3:null\nrs4:hi\nrs5:hi:ok\nrw:hi\neq:l\neq:r\nneq:ok\ncat:hi!\n",
    );
}

#[test]
fn rc_nullable_copyable_value_elvis() {
    assert_both_native_entries(
        r#"
value class Score(val n: Int)

enum class Mode {
    A,
    B
}

fun main(): Unit {
    val ri1: Rc<Int?> = Rc(42)
    val ri2 = ri1.share()
    val xi1: Int = ri1.value ?: 0
    val xi2 = ri2.value ?: 0
    println("i1:" + xi1.toString() + ":" + xi2.toString())

    val ri_null: Rc<Int?> = Rc(null)
    val xi_null: Int = ri_null.value ?: 99
    println("i_null:" + xi_null.toString())

    val rb1: Rc<Boolean?> = Rc(false)
    val xb1: Boolean = rb1.value ?: true
    println(if (xb1) "b1:t" else "b1:f")

    val rb_null: Rc<Boolean?> = Rc(null)
    val xb_null: Boolean = rb_null.value ?: true
    println(if (xb_null) "b_null:t" else "b_null:f")

    val rs1: Rc<Score?> = Rc(Score(7))
    val xs1: Score = rs1.value ?: Score(0)
    println("s1:" + xs1.n.toString())

    val rs_null: Rc<Score?> = Rc(null)
    val xs_null: Score = rs_null.value ?: Score(9)
    println("s_null:" + xs_null.n.toString())

    val rm1: Rc<Mode?> = Rc(Mode.B)
    val xm1: Mode = rm1.value ?: Mode.A
    println(if (xm1 == Mode.B) "m1:b" else "m1:a")

    val rm_null: Rc<Mode?> = Rc(null)
    val xm_null: Mode = rm_null.value ?: Mode.A
    println(if (xm_null == Mode.B) "m_null:b" else "m_null:a")
}
"#,
        b"i1:42:42\ni_null:99\nb1:f\nb_null:t\ns1:7\ns_null:9\nm1:b\nm_null:a\n",
    );
}

#[test]
fn rc_nullable_move_only_value_elvis_rejected_l0132() {
    let source = std::env::temp_dir().join(format!(
        "koven_rc_move_only_elvis_{}_{}.kv",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("time")
            .as_nanos()
    ));
    std::fs::write(
        &source,
        "fun main(): Unit {\n    val r: Rc<String?> = Rc(\"hi\")\n    val x = r.value ?: \"none\"\n    println(x)\n}\n",
    )
    .expect("write source");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_koven"))
        .args(["run", source.to_str().expect("utf8 path")])
        .output()
        .expect("run koven");
    let _ = std::fs::remove_file(&source);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("L0132") && stderr.contains("cannot move a non-Copyable payload out of Rc"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn rc_nullable_string_equality_and_interpolation() {
    assert_both_native_entries(
        r#"
fun main(): Unit {
    val r1: Rc<String?> = Rc("hi")
    val r2: Rc<String?> = Rc("hi")
    val rn1: Rc<String?> = Rc(null)
    val rn2: Rc<String?> = Rc(null)

    if (r1.value == "hi") { println("eq:hit") } else { println("eq:no") }
    if (r1.value == "bye") { println("eq:bad") } else { println("eq:miss") }
    if (rn1.value == "hi") { println("eq:bad") } else { println("eq:null") }
    if (r1.value != "bye") { println("neq:hit") } else { println("neq:no") }
    if (rn1.value != "hi") { println("neq:null") } else { println("neq:no") }
    if (r1.value != null && r1.value == "hi") { println("and:ok") } else { println("and:no") }
    if ("hi" == r1.value) { println("rev:ok") } else { println("rev:no") }
    if (r1.value == r2.value) { println("rc:eq") } else { println("rc:no") }
    if (rn1.value == rn2.value) { println("rc:nn") } else { println("rc:no") }

    val rs1: Rc<String> = Rc("hi")
    val rs2: Rc<String> = Rc("!")
    println("v=${rs1.value}")
    println("${rs1.value}${rs2.value}")
    println("${rs1.value}:${rs1.value}")
}
"#,
        b"eq:hit\neq:miss\neq:null\nneq:hit\nneq:null\nand:ok\nrev:ok\nrc:eq\nrc:nn\nv=hi\nhi!\nhi:hi\n",
    );
}

#[test]
fn rc_nullable_safe_member_size_and_call() {
    assert_both_native_entries(
        r#"
class H(val x: Int, val ok: Boolean, val name: String) {
    fun get(): Int = this.x
    fun add(d: Int): Int = this.x + d
    fun label(): String = "h:${this.name}"
    fun log(): Unit { println("log:${this.x}") }
    deinit() { println("drop:${this.x}") }
}

class W(val h: Rc<H?>)

fun fmt(r: Rc<String>): String = "v=${r.value}"

fun main(): Unit {
    val rs: Rc<String?> = Rc("hi")
    val rs2 = rs.share()
    val rs_empty: Rc<String?> = Rc("")
    val rs_null: Rc<String?> = Rc(null)
    val len_opt: Int? = rs.value?.length
    println(if (len_opt != null) "len:some" else "len:none")
    println("len:${rs.value?.length ?: 0}:${rs2.value?.length ?: 0}:${rs_empty.value?.length ?: -1}:${rs_null.value?.length ?: 0}")
    println("empty:${rs_empty.value?.isEmpty() ?: false}:${rs.value?.isEmpty() ?: true}:${rs_null.value?.isEmpty() ?: true}")

    val ru: Rc<String?> = Rc("你好")
    println("u8:${ru.value?.length ?: -1}")
    println("eqs:${rs.value == "hi"}:${rs2.value == "hi"}")
    val ws = when {
        rs.value == "hi" -> "hit"
        rs.value == null -> "null"
        else -> "other"
    }
    println("when:${ws}")
    val rf: Rc<String> = Rc("ok")
    println(fmt(rf))

    val rh: Rc<H?> = Rc(H(5, true, "a"))
    val rh2 = rh.share()
    val rh_null: Rc<H?> = Rc(null)
    val x_opt: Int? = rh.value?.x
    println(if (x_opt != null) "x:some" else "x:none")
    println("x:${rh.value?.x ?: 0}:${rh2.value?.x ?: 0}:${rh_null.value?.x ?: 0}")
    println(if (rh.value?.ok ?: false) "ok:y" else "ok:n")
    println("get:${rh.value?.get() ?: 0}:${rh_null.value?.get() ?: 9}")
    println("add:${rh.value?.add(3) ?: 0}")
    val l1: String? = rh.value?.label()
    val l2: String? = rh_null.value?.label()
    println("lbl:${l1 ?: "none"}:${l2 ?: "none"}")
    rh.value?.log()
    rh_null.value?.log()

    val w: Rc<W> = Rc(W(Rc(H(9, false, "n"))))
    println("nest:${w.value.h.value?.x ?: 0}")
}
"#,
        b"len:some\nlen:2:2:0:0\nempty:true:false:true\nu8:6\neqs:true:true\nwhen:hit\nv=ok\nx:some\nx:5:5:0\nok:y\nget:5:9\nadd:8\nlbl:h:a:none\nlog:5\nnest:9\ndrop:9\ndrop:5\n",
    );
}

#[test]
fn rc_list_size_and_box_value_string_interpolation() {
    assert_both_native_entries(
        r#"
value class V(val s: String)

fun main(): Unit {
    val xs: List<Int> = listOf(1, 2, 3)
    val r: Rc<List<Int>> = Rc(xs)
    val r2 = r.share()
    val empty: Rc<List<Int>> = Rc(listOf())
    println("sz:${r.value.size}:${r2.value.size}:${empty.value.size}")

    val b: Box<V> = Box(V("hi"))
    println("v=${b.value.s}")
    println("${b.value.s}:${b.value.s}")
}
"#,
        b"sz:3:3:0\nv=hi\nhi:hi\n",
    );
}

#[test]
fn rc_string_value_length_and_is_empty() {
    assert_both_native_entries(
        r#"
fun main(): Unit {
    val r: Rc<String> = Rc("hello")
    val r2 = r.share()
    val empty: Rc<String> = Rc("")
    val empty2 = empty.share()
    val utf8: Rc<String> = Rc("你好")

    println("len:${r.value.length}:${r2.value.length}:${empty.value.length}:${utf8.value.length}")
    println("empty:${empty.value.isEmpty()}:${empty2.value.isEmpty()}:${r.value.isEmpty()}")
}
"#,
        b"len:5:5:0:6\nempty:true:true:false\n",
    );
}

#[test]
fn rc_list_value_index_and_get_or_null() {
    assert_both_native_entries(
        r#"
fun get_at(r: Rc<List<Int>>, i: Int): Int = r.value[i]

fun main(): Unit {
    val r: Rc<List<Int>> = Rc(listOf(10, 20, 30))
    val r2 = r.share()
    val a: Int = r.value[0]
    val b: Int = r2.value[1]
    val c: Int = get_at(r, 2)
    println("idx:${a}:${b}:${c}")

    val g0: Int = r.value.getOrNull(0) ?: -1
    val g1: Int = r2.value.getOrNull(1) ?: -1
    val g5: Int = r.value.getOrNull(5) ?: -1
    println("get:${g0}:${g1}:${g5}")
}
"#,
        b"idx:10:20:30\nget:10:20:-1\n",
    );
}

#[test]
fn rc_list_value_index_call_arguments() {
    assert_both_native_entries(
        r#"
fun show_int(x: Int): Unit { println("i:${x}") }

fun main(): Unit {
    val ri: Rc<List<Int>> = Rc(listOf(10, 20, 30))
    println(ri.value[1].toString())
    show_int(ri.value[2])

    val rs: Rc<List<String>> = Rc(listOf("alpha", "beta"))
    val rs2 = rs.share()
    println(rs.value[0])
    println(rs2.value[1])
}
"#,
        b"20\ni:30\nalpha\nbeta\n",
    );
}

#[test]
fn generic_rc_null_check_and_share() {
    assert_both_native_entries(
        r#"
fun <T> isNull(r: Rc<T?>): Boolean = r.value == null
fun <T> isNotNull(r: Rc<T?>): Boolean = r.value != null
fun <T> dup(r: Rc<T>): Rc<T> = r.share()

fun main(): Unit {
    val ri_null: Rc<Int?> = Rc(null)
    val ri_val: Rc<Int?> = Rc(7)
    val rs_null: Rc<String?> = Rc(null)
    val rs_val: Rc<String?> = Rc("hi")

    println("i:${isNull(ri_null)}:${isNull(ri_val)}:${isNotNull(ri_val)}")
    println("s:${isNull(rs_null)}:${isNull(rs_val)}:${isNotNull(rs_val)}")

    val r: Rc<Int> = Rc(42)
    val r2 = dup(r)
    println("dup:${r2.value}")
}
"#,
        b"i:true:false:true\ns:true:false:true\ndup:42\n",
    );
}

#[test]
fn rc_list_value_iteration() {
    let source = r#"
fun sumAll(r: Rc<List<Int>>): Int {
    var total = 0
    for (x in r.value) {
        total = total + x
    }
    return total
}

fun main() {
    val nums: Rc<List<Int>> = Rc(listOf(10, 20, 30))
    var sum = 0
    for (x in nums.value) {
        sum = sum + x
    }
    val words: Rc<List<String>> = Rc(listOf("hi", "bye"))
    var chars = 0
    for (s in words.value) {
        chars = chars + s.length
    }
    val shared = nums.share()
    println((sum + chars + sumAll(shared)).toString())
}
"#;
    assert_both_native_entries(source, b"125\n");
}

#[test]
fn rc_map_value_size_get_and_contains() {
    let source = r#"
fun lookup(m: Rc<Map<String, Int>>): Int {
    if (m.value.contains("b") && "a" in m.value) {
        return (m.value.get("b") ?: 0) + m.value.size
    }
    return -1
}

fun main() {
    val m: Rc<Map<String, Int>> = Rc(mapOf(Pair("a", 1), Pair("b", 20)))
    val m2 = m.share()
    val v = m.value.get("b") ?: -1
    println((v + lookup(m) + lookup(m2)).toString())
}
"#;
    assert_both_native_entries(source, b"64\n");
}

#[test]
fn rc_map_value_with_value_and_iteration() {
    let source = r#"
fun check(m: Rc<Map<String, Int>>): Int {
    var out = 0
    m.value.withValue("a") { v ->
        out = v + 5
    }
    return out
}

fun main() {
    val m: Rc<Map<String, Int>> = Rc(mapOf(Pair("a", 10), Pair("b", 20)))
    var out = 0
    val hit = m.value.withValue("a") { v ->
        out = v + 5
    }
    val miss = m.value.withValue("z") { v ->
        out = v + 99
    }
    var sum = 0
    for ((k, v) in m.value) {
        sum = sum + v + k.length
    }
    val m2 = m.share()
    println(hit.toString() + ":" + miss.toString() + ":" + (out + sum + check(m2)).toString())
}
"#;
    assert_both_native_entries(source, b"true:false:62\n");
}

#[test]
fn rc_list_string_interpolation_and_nested_rc_element() {
    let source = r#"
fun total(r: Rc<List<Rc<Int>>>): Int = r.value[0].value + r.value[1].value

fun main() {
    val words: Rc<List<String>> = Rc(listOf("hello", "world"))
    val nums: Rc<List<Rc<Int>>> = Rc(listOf(Rc(10), Rc(20)))
    val nums2 = nums.share()
    println("${words.value[0]} ${words.value[1]} ${(total(nums) + total(nums2)).toString()}")
}
"#;
    assert_both_native_entries(source, b"hello world 60\n");
}

#[test]
fn rc_container_in_class_field_iteration() {
    let source = r#"
class Holder(val data: Rc<List<Int>>) {
    fun total(): Int {
        var sum = 0
        for (x in this.data.value) {
            sum = sum + x
        }
        return sum
    }
}

class Cache(val m: Rc<Map<String, Int>>)

fun main() {
    val h = Holder(Rc(listOf(5, 10, 15)))
    var sum = 0
    for (x in h.data.value) {
        sum = sum + x
    }
    val c = Cache(Rc(mapOf(Pair("a", 7), Pair("b", 3))))
    var mapSum = 0
    for ((k, v) in c.m.value) {
        mapSum = mapSum + v + k.length
    }
    println((h.data.value.size + h.data.value[1] + sum + h.total() + mapSum).toString())
}
"#;
    assert_both_native_entries(source, b"85\n");
}

#[test]
fn generic_class_rc_and_array_fields() {
    let source = r#"
class Wrap<T>(val inner: Rc<T>)
class WrapList<T>(val inner: Rc<List<T>>)
value class VWrap<T>(val inner: Rc<T>)
class WrapArr<T>(val inner: Array<T>)

fun main() {
    val wi = Wrap(Rc(42))
    val ws = Wrap(Rc("hello"))
    val wl = WrapList(Rc(listOf(10, 20, 30)))
    var sum = 0
    for (x in wl.inner.value) {
        sum = sum + x
    }
    val vw = VWrap(Rc(7))
    val wa = WrapArr(arrayOf(1, 2))
    println((wi.inner.value + ws.inner.value.length + sum + wl.inner.value.size + vw.inner.value + wa.inner.size).toString())
}
"#;
    assert_both_native_entries(source, b"119\n");
}

#[test]
fn generic_class_rc_map_fields() {
    let source = r#"
class Cache<K: Hashable, V: Copyable>(val m: Rc<Map<K, V>>)
class Bi<T: Hashable>(val m: Rc<Map<T, T>>)
value class VCache<K: Hashable, V: Copyable>(val m: Rc<Map<K, V>>)

fun main() {
    val c = Cache(Rc(mapOf(Pair("a", 10), Pair("b", 20))))
    var sum = 0
    for ((k, v) in c.m.value) {
        sum = sum + v + k.length
    }
    val b = Bi(Rc(mapOf(Pair(1, 10), Pair(2, 20))))
    val vc = VCache(Rc(mapOf(Pair("x", 5))))
    val total = c.m.value.size + (c.m.value.get("a") ?: 0) + sum +
        b.m.value.size + (b.m.value.get(2) ?: 0) +
        vc.m.value.size + (vc.m.value.get("x") ?: 0)
    println(total.toString())
}
"#;
    assert_both_native_entries(source, b"72\n");
}

#[test]
fn generic_class_nested_multi_arg_nominal_fields() {
    let source = r#"
class PairBox<A, B>(val p: Pair<A, B>)
value class VPairBox<A, B>(val p: Pair<A, B>)
class SamePair<T>(val p: Pair<T, T>)
class Two<A, B>(val a: A, val b: B)
class WrapTwo<A, B>(val t: Two<A, B>)

fun main() {
    val pb = PairBox(Pair(10, "hi"))
    val vb = VPairBox(Pair(10, "hi"))
    val sp = SamePair(Pair(7, 8))
    val wt = WrapTwo(Two(20, "abc"))
    val total = pb.p.first + pb.p.second.length +
        vb.p.first + vb.p.second.length +
        sp.p.first + sp.p.second +
        wt.t.a + wt.t.b.length
    println(total.toString())
}
"#;
    assert_both_native_entries(source, b"62\n");
}

#[test]
fn rc_generic_move_only_value_class_fields() {
    let source = r#"
class RcPairBox<A, B>(val p: Rc<Pair<A, B>>)
value class VTwo<A, B>(val a: A, val b: B)

fun main() {
    val p = Rc(Pair(10, "hi"))
    val b = RcPairBox(Rc(Pair(10, "hi")))
    val first = b.p.value.first
    val q = Rc(Pair("hi", 10))
    val eq = if (q.value.first == "hi") 1 else 0
    val v = Rc(VTwo("hello", 7))
    val total = p.value.first + p.value.second.length +
        b.p.value.first + b.p.value.second.length +
        first + q.value.first.length + q.value.second +
        eq + v.value.a.length + v.value.b
    println(total.toString())
}
"#;
    assert_both_native_entries(source, b"59\n");
}

#[test]
fn rc_value_field_string_interpolation() {
    let source = r#"
class Label(val text: String)

fun main() {
    val p = Rc(Pair("hi", 10))
    val nested = Rc(Pair(Pair("a", "b"), 3))
    val lbl = Rc(Label("ok"))
    println("${p.value.first}:${p.value.second} ${nested.value.first.first}-${nested.value.first.second}-${nested.value.second} ${lbl.value.text}")
}
"#;
    assert_both_native_entries(source, b"hi:10 a-b-3 ok\n");
}
