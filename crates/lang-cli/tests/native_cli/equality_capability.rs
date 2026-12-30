//! SPEC-0897：Guide 03 的 `==`/`!=` 要求操作数满足 Equatable。确定不满足的类型（普通 class、
//! 无 Equatable/Hashable 上界的类型参数、Rc、Map、函数类型）报 L0085；与 `null` 比较始终允许。
use super::{OsStr, TestDirectory, assert_both_native_entries, fs, run};

/// `check` 单文件，返回 (退出码, stderr)。
pub(super) fn check(text: &str) -> (Option<i32>, String) {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    fs::write(&source, text).unwrap();
    let output = run([OsStr::new("check"), source.as_os_str()]);
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[test]
fn equality_rejects_operands_that_are_never_equatable() {
    for source in [
        "class Plain(val x: Int)\nfun main(): Unit { val a = Plain(1)\n val b = Plain(1)\n if (a == b) { println(\"same\") } }\n",
        "class Plain(val x: Int)\nfun main(): Unit { val a = Plain(1)\n val b = Plain(2)\n if (a != b) { println(\"diff\") } }\n",
        "fun <T> same(left: T, right: T): Boolean = left == right\nfun main(): Unit { println(\"${same(1, 1)}\") }\n",
        "fun <T : Copyable> same(left: T, right: T): Boolean = left == right\nfun main(): Unit { println(\"${same(1, 1)}\") }\n",
    ] {
        let (code, stderr) = check(source);
        assert_eq!(code, Some(1), "{source}\n{stderr}");
        assert!(stderr.contains("error[L0085]"), "{source}\n{stderr}");
    }
}

#[test]
fn equality_keeps_equatable_operands_and_null_comparisons() {
    assert_both_native_entries(
        r#"
class Plain(val x: Int)
value class Point(val x: Int, val y: Int)

fun <T : Equatable> same(left: T, right: T): Boolean = left == right

fun find(flag: Boolean): Plain? = if (flag) Plain(1) else null

fun main(): Unit {
    val missing = find(false)
    val present = find(true)
    println("${missing == null} ${present != null}")
    println("${Point(1, 2) == Point(1, 2)} ${same(3, 3)} ${same("a", "b")}")
}
"#,
        b"true true\ntrue true false\n",
    );
}

#[test]
fn equatable_bound_preserves_nullable_scalar_presence_and_payload() {
    assert_both_native_entries(
        r#"
fun <T : Equatable> same(left: T, right: T): Boolean = left == right
fun <T : Equatable> different(left: T, right: T): Boolean = left != right

fun inferred(left: Int?, right: Int?): Boolean = same(left, right)
fun token(id: Int): String? = "token${id}"

fun main(): Unit {
    if (!inferred(null, null) || inferred(null, 0) || !inferred(1, 1) || inferred(1, 2)) {
        error("inferred Int? presence or payload")
    }
    if (same<Byte?>(null, 0) || !same<Short?>(-32768, -32768) ||
        !different<Int?>(0, null) || !different<Long?>(0L, 4294967296L) ||
        !same<UByte?>(255u, 255u) || !different<UShort?>(65535u, null) ||
        !different<UInt?>(0u, 4294967295u) || !same<ULong?>(null, null)) {
        error("nullable integer width")
    }
    if (same<Boolean?>(false, null) || !different<Char?>('𐀀', '𠀀') ||
        !same<Float?>(0.0f, -0.0f) || !different<Double?>(null, 0.0)) {
        error("nullable scalar equality")
    }
    val word = token(7)
    if (!same(word, token(7)) || !different(word, token(8)) || !different<String?>(word, null)) {
        error("nullable text equality")
    }
    println("nullable scalar equality")
}
"#,
        b"nullable scalar equality\n",
    );
}

/// SPEC-1220 (L1)：`Unit` 直接与泛型 `<T : Equatable>` 等值比较均按 `ValueEquality::Always` 降级，并按序求值两侧。
#[test]
fn equatable_unit_equality_and_generic_bound_work() {
    super::assert_both_native_entries(
        r#"
fun mark(tag: String): Unit {
    println(tag)
}

fun <T : Equatable> same(a: T, b: T): Boolean = a == b

fun <T : Equatable> diff(a: T, b: T): Boolean = a != b

fun main(): Unit {
    val a = same(mark("L"), mark("R"))
    println("${a}")
    val b = diff(mark("A"), mark("B"))
    println("${b}")
    val c = mark("X") == mark("Y")
    val d = mark("P") != mark("Q")
    println("${c} ${d}")
}
"#,
        b"L\nR\ntrue\nA\nB\nfalse\nX\nY\nP\nQ\ntrue false\n",
    );
}

/// SPEC-1221 (L1)：`IntRange` 与 `LongRange` 支持泛型 `<T : Equatable>` 与直接 `==` / `!=` 降级（含半开与空区间）。
#[test]
fn equatable_integer_range_equality_and_generic_bound_work() {
    super::assert_both_native_entries(
        r#"
fun <T : Equatable> same(a: T, b: T): Boolean = a == b

fun <T : Equatable> diff(a: T, b: T): Boolean = a != b

fun main(): Unit {
    println("${same(1..3, 1..3)} ${same(1..3, 1..<4)} ${same(1..3, 1..4)} ${diff(1..3, 1..4)}")
    println("${same(1L..3L, 1L..3L)} ${same(1L..3L, 1L..<4L)} ${same(1L..3L, 1L..4L)}")
    println("${same(3..1, 5..2)} ${same(3L..1L, 5L..2L)}")
}
"#,
        b"true true false true
true true false
true true
",
    );
}

/// SPEC-1222 (L1/N03)：可空 Copyable `value class` 与 `enum class` 的直接 `==` / `!=` 降级。
#[test]
fn nullable_copyable_value_and_enum_direct_equality_work() {
    super::assert_both_native_entries(
        r#"
value class Point(val x: Int, val y: Int)

enum class Color { Red, Green, Blue }

fun main(): Unit {
    val p0: Point? = null
    val p1: Point? = Point(1, 2)
    val p2: Point? = Point(1, 2)
    val p3: Point? = Point(1, 3)
    println("${p0 == p0} ${p1 == p2} ${p1 == p3} ${p0 == p1} ${p1 != p3}")

    val c0: Color? = null
    val c1: Color? = Color.Red
    val c2: Color? = Color.Red
    val c3: Color? = Color.Blue
    println("${c0 == c0} ${c1 == c2} ${c1 == c3} ${c0 == c1}")
}
"#,
        b"true true false false true\ntrue true false false\n",
    );
}

/// SPEC-1223 (L1/N03)：可空 Copyable `value class` 与 `enum class` 满足泛型 `<T : Equatable>` 上界并支持 `==` / `!=`。
#[test]
fn nullable_copyable_value_and_enum_satisfy_equatable_bound() {
    super::assert_both_native_entries(
        r#"
value class Point(val x: Int, val y: Int)

enum class Color { Red, Green, Blue }

fun <T : Equatable> same(a: T, b: T): Boolean = a == b

fun <T : Equatable> diff(a: T, b: T): Boolean = a != b

fun main(): Unit {
    val p0: Point? = null
    val p1: Point? = Point(1, 2)
    val p2: Point? = Point(1, 2)
    val p3: Point? = Point(1, 3)
    println("${same(p0, p0)} ${same(p1, p2)} ${same(p1, p3)} ${same(p0, p1)} ${diff(p1, p3)}")

    val c0: Color? = null
    val c1: Color? = Color.Red
    val c2: Color? = Color.Red
    val c3: Color? = Color.Blue
    println("${same(c0, c0)} ${same(c1, c2)} ${same(c1, c3)} ${same(c0, c1)}")
}
"#,
        b"true true false false true\ntrue true false false\n",
    );
}

/// SPEC-1224 (N03/L1)：`IntRange?` 与 `LongRange?` 局部变量初始化、判空比较与 smart-cast。
#[test]
fn nullable_integer_range_local_and_null_check_work() {
    super::assert_both_native_entries(
        r#"
fun main(): Unit {
    val r0: IntRange? = null
    val r1: IntRange? = 1..3
    val l0: LongRange? = null
    val l1: LongRange? = 10L..20L
    println("${r0 == null} ${r1 != null} ${null == r0} ${null != r1}")
    println("${l0 == null} ${l1 != null} ${null == l0} ${null != l1}")
    val hitInt = if (r1 != null) { 2 in r1 } else { false }
    val hitLong = if (l1 != null) { 15L in l1 } else { false }
    println("${hitInt} ${hitLong}")
}
"#,
        b"true true true true\ntrue true true true\ntrue true\n",
    );
}

/// SPEC-1225 (L1/N03)：`IntRange?` 与 `LongRange?` 的直接 `==`/`!=` 与泛型 `<T : Equatable>` 上界。
#[test]
fn nullable_integer_range_equality_and_equatable_bound_work() {
    super::assert_both_native_entries(
        r#"
fun <T : Equatable> same(a: T, b: T): Boolean = a == b

fun <T : Equatable> diff(a: T, b: T): Boolean = a != b

fun main(): Unit {
    val r0: IntRange? = null
    val r1: IntRange? = 1..3
    val r2: IntRange? = 1..3
    val r3: IntRange? = 1..4
    println("${r0 == r0} ${r1 == r2} ${r1 == r3} ${r0 == r1} ${r1 != r3}")
    println("${same(r0, r0)} ${same(r1, r2)} ${same(r1, r3)} ${diff(r0, r1)}")

    val l0: LongRange? = null
    val l1: LongRange? = 10L..20L
    val l2: LongRange? = 10L..20L
    val l3: LongRange? = 10L..21L
    println("${l0 == l0} ${l1 == l2} ${l1 == l3} ${l0 == l1} ${l1 != l3}")
    println("${same(l0, l0)} ${same(l1, l2)} ${same(l1, l3)} ${diff(l0, l1)}")
}
"#,
        b"true true false false true\ntrue true false true\ntrue true false false true\ntrue true false true\n",
    );
}

/// SPEC-1270 (L1)：封闭泛型 Copyable `value class` 作为枚举载荷的构造与直接相等性。
#[test]
fn enum_generic_value_class_payload_equality_on_both_entries() {
    super::assert_both_native_entries(
        r#"
value class Box1<T>(val v: T)
enum class Tok { B(b: Box1<Int>), P(p: Box1<IntRange?>), N(n: Box1<Box1<Int>>), End }

fun main(): Unit {
    val a = Tok.B(Box1(1))
    val b = Tok.B(Box1(1))
    val c = Tok.B(Box1(2))
    if (a != b || a == c || a == Tok.End) { error("Box1<Int>") }

    val pa = Tok.P(Box1(1..3))
    val pb = Tok.P(Box1(1..3))
    val pn = Tok.P(Box1(null))
    if (pa != pb || pa == pn || pn != Tok.P(Box1(null))) { error("Box1<IntRange?>") }

    val na = Tok.N(Box1(Box1(7)))
    val nb = Tok.N(Box1(Box1(7)))
    val nc = Tok.N(Box1(Box1(8)))
    if (na != nb || na == nc) { error("Box1<Box1<Int>>") }

    println("enum generic value class ok")
}
"#,
        b"enum generic value class ok\n",
    );
}

/// SPEC-1271 (L1)：Copyable 枚举载荷与内联值类字段支持可空值类 `P?` 的构造与直接相等性。
#[test]
fn enum_nullable_value_class_payload_equality_on_both_entries() {
    super::assert_both_native_entries(
        r#"
value class P(val x: Int)
value class Wrap(val p: P?, val flag: Boolean)
enum class Tok { Opt(p: P?), W(w: Wrap), End }

fun main(): Unit {
    val a = Tok.Opt(P(1))
    val b = Tok.Opt(P(1))
    val c = Tok.Opt(P(2))
    val n = Tok.Opt(null)
    val n2 = Tok.Opt(null)
    if (a != b || a == c || a == n || n != n2 || a == Tok.End) { error("Tok.Opt") }

    val wa = Tok.W(Wrap(P(7), true))
    val wb = Tok.W(Wrap(P(7), true))
    val wc = Tok.W(Wrap(P(8), true))
    val wn = Tok.W(Wrap(null, true))
    if (wa != wb || wa == wc || wa == wn || wn != Tok.W(Wrap(null, true))) { error("Tok.W") }

    println("enum nullable value class ok")
}
"#,
        b"enum nullable value class ok\n",
    );
}

/// SPEC-1272 (L1)：Copyable 枚举载荷与内联值类字段的可空 `IntRange?`/`LongRange?` 满足 `<T: Equatable>` 上界。
#[test]
fn enum_nullable_range_payload_satisfies_equatable_bound() {
    super::assert_both_native_entries(
        r#"
value class Span(val r: IntRange?)
enum class Tok { R(r: IntRange?), L(r: LongRange?), S(s: Span), End }

fun <T : Equatable> same(a: T, b: T): Boolean = a == b

fun main(): Unit {
    if (!same(Tok.R(1..3), Tok.R(1..3)) || same(Tok.R(1..3), Tok.R(null)) || !same(Tok.R(null), Tok.R(null))) {
        error("Tok.R")
    }
    if (!same(Tok.L(1L..3L), Tok.L(1L..3L)) || same(Tok.L(1L..3L), Tok.L(null))) {
        error("Tok.L")
    }
    if (!same(Tok.S(Span(2..5)), Tok.S(Span(2..5))) || same(Tok.S(Span(2..5)), Tok.S(Span(null)))) {
        error("Tok.S")
    }
    println("enum nullable range equatable ok")
}
"#,
        b"enum nullable range equatable ok\n",
    );
}

/// SPEC-1273 (L1)：Copyable 枚举载荷中的嵌套非泛型值类与可空值类满足 `<T: Equatable>` 上界。
#[test]
fn enum_nested_and_nullable_value_class_satisfy_equatable_bound() {
    super::assert_both_native_entries(
        r#"
value class Inner(val x: Int, val y: Int)
value class Outer(val inner: Inner, val opt: Inner?)
enum class Tok { Nest(o: Outer), Opt(p: Inner?), End }

fun <T : Equatable> same(a: T, b: T): Boolean = a == b

fun main(): Unit {
    val o1 = Tok.Nest(Outer(Inner(1, 2), Inner(3, 4)))
    val o2 = Tok.Nest(Outer(Inner(1, 2), Inner(3, 4)))
    val o3 = Tok.Nest(Outer(Inner(1, 2), null))
    if (!same(o1, o2) || same(o1, o3) || !same(o3, Tok.Nest(Outer(Inner(1, 2), null)))) {
        error("Tok.Nest")
    }
    if (!same(Tok.Opt(Inner(5, 6)), Tok.Opt(Inner(5, 6))) || same(Tok.Opt(Inner(5, 6)), Tok.Opt(null))) {
        error("Tok.Opt")
    }
    if (!same(Tok.Opt(null), Tok.Opt(null)) || same(o1, Tok.End)) {
        error("Tok.Opt null")
    }
    println("enum nested nullable value class equatable ok")
}
"#,
        b"enum nested nullable value class equatable ok\n",
    );
}

/// SPEC-1274 (L1)：Copyable 枚举载荷中的封闭泛型值类满足 `<T: Equatable>` 上界。
#[test]
fn enum_generic_value_class_payload_satisfies_equatable_bound() {
    super::assert_both_native_entries(
        r#"
value class Box1<T>(val v: T)
enum class Tok { B(b: Box1<Int>), P(p: Box1<IntRange?>), N(n: Box1<Box1<Int>>), End }

fun <T : Equatable> same(a: T, b: T): Boolean = a == b

fun main(): Unit {
    if (!same(Tok.B(Box1(1)), Tok.B(Box1(1))) || same(Tok.B(Box1(1)), Tok.B(Box1(2))) || same(Tok.B(Box1(1)), Tok.End)) {
        error("Box1<Int>")
    }
    if (!same(Tok.P(Box1(1..3)), Tok.P(Box1(1..3))) || same(Tok.P(Box1(1..3)), Tok.P(Box1(null)))) {
        error("Box1<IntRange?>")
    }
    if (!same(Tok.N(Box1(Box1(7))), Tok.N(Box1(Box1(7)))) || same(Tok.N(Box1(Box1(7))), Tok.N(Box1(Box1(8))))) {
        error("Box1<Box1<Int>>")
    }
    println("enum generic value class equatable ok")
}
"#,
        b"enum generic value class equatable ok\n",
    );
}

/// SPEC-1275 (L1)：值类内嵌 Copyable 枚举的 `IntRange`/`LongRange` 与 `IntRange?`/`LongRange?` 载荷满足 `<T: Equatable>`。
#[test]
fn value_class_embedded_enum_range_and_nullable_range_satisfy_equatable() {
    super::assert_both_native_entries(
        r#"
enum class Inner { R(r: IntRange), Opt(r: IntRange?), L(l: LongRange?), End }
value class Wrap(val i: Inner)

fun <T : Equatable> same(a: T, b: T): Boolean = a == b

fun main(): Unit {
    val a = Wrap(Inner.R(1..3))
    val b = Wrap(Inner.R(1..3))
    val c = Wrap(Inner.R(1..4))
    if (!same(a, b) || same(a, c) || same(a, Wrap(Inner.End))) { error("Inner.R") }

    val o1 = Wrap(Inner.Opt(2..5))
    val o2 = Wrap(Inner.Opt(null))
    if (!same(o1, Wrap(Inner.Opt(2..5))) || same(o1, o2) || !same(o2, Wrap(Inner.Opt(null)))) {
        error("Inner.Opt")
    }

    val l1 = Wrap(Inner.L(10L..20L))
    if (!same(l1, Wrap(Inner.L(10L..20L))) || same(l1, Wrap(Inner.L(null)))) {
        error("Inner.L")
    }
    println("embedded enum range equatable ok")
}
"#,
        b"embedded enum range equatable ok\n",
    );
}

/// SPEC-1276 (L1)：闭合泛型 Copyable 枚举的 `IntRange`/`LongRange` 与 `IntRange?`/`LongRange?` 载荷满足 `<T: Equatable>`。
#[test]
fn closed_generic_enum_range_and_nullable_range_satisfy_equatable() {
    super::assert_both_native_entries(
        r#"
enum class BoxE<T> { V(v: T), E }

fun <T : Equatable> same(a: T, b: T): Boolean = a == b

fun main(): Unit {
    val r1: BoxE<IntRange> = BoxE.V(1..3)
    val r2: BoxE<IntRange> = BoxE.V(1..3)
    val r3: BoxE<IntRange> = BoxE.V(1..4)
    val r4: BoxE<IntRange> = BoxE.E
    if (!same(r1, r2) || same(r1, r3) || same(r1, r4)) { error("BoxE<IntRange>") }

    val o1: BoxE<IntRange?> = BoxE.V(2..5)
    val o2: BoxE<IntRange?> = BoxE.V(null)
    val o3: BoxE<IntRange?> = BoxE.V(2..5)
    val o4: BoxE<IntRange?> = BoxE.V(null)
    if (!same(o1, o3) || same(o1, o2) || !same(o2, o4)) {
        error("BoxE<IntRange?>")
    }

    val l1: BoxE<LongRange> = BoxE.V(10L..20L)
    val l2: BoxE<LongRange> = BoxE.V(10L..20L)
    val ln1: BoxE<LongRange?> = BoxE.V(10L..20L)
    val ln2: BoxE<LongRange?> = BoxE.V(null)
    val ln3: BoxE<LongRange?> = BoxE.V(10L..20L)
    if (!same(l1, l2) || !same(ln1, ln3) || same(ln1, ln2)) {
        error("BoxE<LongRange?>")
    }
    println("generic enum range equatable ok")
}
"#,
        b"generic enum range equatable ok\n",
    );
}

/// SPEC-1277 (L1)：闭合泛型 Copyable 枚举携带 Copyable `value class` 与可空 `value class` 载荷满足直接相等与 `<T: Equatable>`。
#[test]
fn closed_generic_enum_value_class_payload_satisfies_equatable() {
    super::assert_both_native_entries(
        r#"
value class P(val x: Int, val y: Int)
enum class BoxE<T> { V(v: T), E }

fun <T : Equatable> same(a: T, b: T): Boolean = a == b

fun main(): Unit {
    val a: BoxE<P> = BoxE.V(P(1, 2))
    val b: BoxE<P> = BoxE.V(P(1, 2))
    val c: BoxE<P> = BoxE.V(P(1, 3))
    val e: BoxE<P> = BoxE.E
    if (a != b || a == c || a == e || !same(a, b) || same(a, c) || same(a, e)) {
        error("BoxE<P>")
    }

    val n1: BoxE<P?> = BoxE.V(P(4, 5))
    val n2: BoxE<P?> = BoxE.V(null)
    val n3: BoxE<P?> = BoxE.V(P(4, 5))
    val n4: BoxE<P?> = BoxE.V(null)
    if (!same(n1, n3) || same(n1, n2) || !same(n2, n4)) {
        error("BoxE<P?>")
    }
    println("generic enum value class equatable ok")
}
"#,
        b"generic enum value class equatable ok\n",
    );
}

/// SPEC-1278 (L1)：含 `String` 字段的 MoveOnly `value class`（含嵌套值类与临时构造）支持直接 `==`/`!=`。
#[test]
fn move_only_value_class_with_string_fields_equality_on_both_entries() {
    super::assert_both_native_entries(
        r#"
value class Tag(val name: String, val id: Int)
value class Outer(val tag: Tag, val label: String)

fun main(): Unit {
    val a = Tag("alpha", 1)
    val b = Tag("alpha", 1)
    val c = Tag("beta", 1)
    val d = Tag("alpha", 2)
    if (a != b || a == c || a == d) { error("Tag local") }
    if (Tag("hi", 3) != Tag("hi", 3) || Tag("hi", 3) == Tag("yo", 3)) { error("Tag temp") }

    val o1 = Outer(Tag("k", 7), "v")
    val o2 = Outer(Tag("k", 7), "v")
    val o3 = Outer(Tag("k", 7), "w")
    val o4 = Outer(Tag("x", 7), "v")
    if (o1 != o2 || o1 == o3 || o1 == o4) { error("Outer nested") }
    println("move value class string eq ok")
}
"#,
        b"move value class string eq ok\n",
    );
}

/// SPEC-1279 (L1)：含 `String` 载荷的 MoveOnly `enum class`（含空 case、混合载荷、嵌套值类与临时构造）支持直接 `==`/`!=`。
#[test]
fn move_only_enum_with_string_payload_equality_on_both_entries() {
    super::assert_both_native_entries(
        r#"
value class Tag(val name: String, val id: Int)
enum class Msg {
    Text(body: String),
    Named(tag: Tag, extra: String),
    Empty
}

fun main(): Unit {
    val a = Msg.Text("hello")
    val b = Msg.Text("hello")
    val c = Msg.Text("world")
    val e = Msg.Empty
    if (a != b || a == c || a == e || e != Msg.Empty) { error("Msg.Text local") }
    if (Msg.Text("hi") != Msg.Text("hi") || Msg.Text("hi") == Msg.Text("yo")) { error("Msg.Text temp") }

    val n1 = Msg.Named(Tag("k", 7), "v")
    val n2 = Msg.Named(Tag("k", 7), "v")
    val n3 = Msg.Named(Tag("k", 7), "w")
    val n4 = Msg.Named(Tag("x", 7), "v")
    if (n1 != n2 || n1 == n3 || n1 == n4 || n1 == a || n1 == e) { error("Msg.Named") }
    println("move enum string eq ok")
}
"#,
        b"move enum string eq ok\n",
    );
}

#[test]
fn move_only_nullable_string_fields_and_payloads_equality_on_both_entries() {
    assert_both_native_entries(
        r#"
value class User(val name: String, val nick: String?)
value class Profile(val user: User, val note: String?)
enum class Entry {
    Label(text: String?),
    Empty
}

fun main(): Unit {
    val u1 = User("a", "b")
    val u2 = User("a", "b")
    val u3 = User("a", null)
    val u4 = User("a", null)
    println("${u1 == u2},${u1 == u3},${u3 == u4},${u1 != u3}")

    val p1 = Profile(User("a", "b"), "n")
    val p2 = Profile(User("a", "b"), "n")
    val p3 = Profile(User("a", null), null)
    val p4 = Profile(User("a", null), null)
    println("${p1 == p2},${p1 == p3},${p3 == p4}")

    val e1: Entry = Entry.Label("hi")
    val e2: Entry = Entry.Label("hi")
    val e3: Entry = Entry.Label(null)
    val e4: Entry = Entry.Label(null)
    println("${e1 == e2},${e1 == e3},${e3 == e4},${e3 == Entry.Empty}")
}
"#,
        b"true,false,true,true\ntrue,false,true\ntrue,false,true,false\n",
    );
}

#[test]
fn move_only_nullable_value_class_fields_equality_on_both_entries() {
    assert_both_native_entries(
        r#"
value class Tag(val name: String)
value class Holder(val tag: Tag?)
value class Outer(val holder: Holder?)

fun main(): Unit {
    val h1 = Holder(Tag("x"))
    val h2 = Holder(Tag("x"))
    val h3 = Holder(Tag("y"))
    val h4 = Holder(null)
    val h5 = Holder(null)
    println("${h1 == h2},${h1 == h3},${h1 == h4},${h4 == h5}")

    val o1 = Outer(Holder(Tag("x")))
    val o2 = Outer(Holder(Tag("x")))
    val o3 = Outer(Holder(null))
    val o4 = Outer(null)
    println("${o1 == o2},${o1 == o3},${o3 == o4},${o4 == Outer(null)}")
}
"#,
        b"true,false,false,true\ntrue,false,false,true\n",
    );
}

#[test]
fn top_level_nullable_move_only_value_class_equality_on_both_entries() {
    assert_both_native_entries(
        r#"
value class Tag(val name: String)
value class Holder(val tag: Tag?)

fun main(): Unit {
    val t1: Tag? = Tag("x")
    val t2: Tag? = Tag("x")
    val t3: Tag? = Tag("y")
    val t4: Tag? = null
    val t5: Tag? = null
    println("${t1 == t2},${t1 == t3},${t1 == t4},${t4 == t5},${t1 != t4}")

    val h1: Holder? = Holder(Tag("x"))
    val h2: Holder? = Holder(Tag("x"))
    val h3: Holder? = Holder(null)
    val h4: Holder? = null
    println("${h1 == h2},${h1 == h3},${h1 == h4},${h4 == null}")
}
"#,
        b"true,false,false,true,true\ntrue,false,false,true\n",
    );
}

#[test]
fn generic_equatable_move_only_value_and_enum_work_on_both_entries() {
    assert_both_native_entries(
        r#"
value class Tag(val name: String)
enum class Msg {
    Text(body: String),
    Empty
}

fun <T: Equatable> eq(a: T, b: T): Boolean = a == b
fun <T: Equatable> neq(a: T, b: T): Boolean = a != b

fun main(): Unit {
    val t1 = Tag("a")
    val t2 = Tag("a")
    val t3 = Tag("b")
    println("${eq(t1, t2)},${eq(t1, t3)},${neq(t1, t3)}")

    val m1: Msg = Msg.Text("hi")
    val m2: Msg = Msg.Text("hi")
    val m3: Msg = Msg.Empty
    println("${eq(m1, m2)},${eq(m1, m3)}")
}
"#,
        b"true,false,true\ntrue,false\n",
    );
}

#[test]
fn move_only_nullable_string_and_value_class_satisfy_equatable_bound() {
    assert_both_native_entries(
        r#"
value class Tag(val name: String)
value class User(val name: String, val nick: String?)
value class Holder(val tag: Tag?)
enum class Entry {
    Label(text: String?),
    Empty
}

fun <T: Equatable> eq(a: T, b: T): Boolean = a == b

fun main(): Unit {
    val u1 = User("a", null)
    val u2 = User("a", null)
    val u3 = User("a", "b")
    println("${eq(u1, u2)},${eq(u1, u3)}")

    val h1 = Holder(Tag("x"))
    val h2 = Holder(Tag("x"))
    val h3 = Holder(null)
    println("${eq(h1, h2)},${eq(h1, h3)}")

    val e1: Entry = Entry.Label("hi")
    val e2: Entry = Entry.Label(null)
    println("${eq(e1, e1)},${eq(e1, e2)},${eq(e2, Entry.Empty)}")
}
"#,
        b"true,false\ntrue,false\ntrue,false,false\n",
    );
}

#[test]
fn top_level_nullable_move_only_value_class_satisfies_equatable_bound() {
    assert_both_native_entries(
        r#"
value class Tag(val name: String)
value class Holder(val tag: Tag?)

fun <T: Equatable> eq(a: T, b: T): Boolean = a == b

fun main(): Unit {
    val t1: Tag? = Tag("x")
    val t2: Tag? = Tag("x")
    val t3: Tag? = null
    val t4: Tag? = null
    println("${eq(t1, t2)},${eq(t1, t3)},${eq(t3, t4)}")

    val h1: Holder? = Holder(Tag("x"))
    val h2: Holder? = Holder(null)
    val h3: Holder? = null
    println("${eq(h1, h1)},${eq(h1, h2)},${eq(h2, h3)}")
}
"#,
        b"true,false,true\ntrue,false,false\n",
    );
}

#[test]
fn move_only_value_class_with_floating_fields_satisfies_equatable_bound() {
    assert_both_native_entries(
        r#"
value class Metric(val name: String, val score: Double, val ratio: Float, val range: IntRange)

fun <T: Equatable> eq(a: T, b: T): Boolean = a == b

fun main(): Unit {
    val m1 = Metric("a", 1.5, 0.5f, 1..3)
    val m2 = Metric("a", 1.5, 0.5f, 1..3)
    val m3 = Metric("a", 2.0, 0.5f, 1..3)
    val m4 = Metric("a", 1.5, 0.25f, 1..3)
    val m5 = Metric("a", 1.5, 0.5f, 1..4)
    println("${m1 == m2},${m1 == m3},${eq(m1, m2)},${eq(m1, m3)},${eq(m1, m4)},${eq(m1, m5)}")
}
"#,
        b"true,false,true,false,false,false\n",
    );
}

#[test]
fn closed_generic_move_only_value_class_satisfies_equatable_bound() {
    assert_both_native_entries(
        r#"
value class Box<T>(val item: T)

fun <T: Equatable> eq(a: T, b: T): Boolean = a == b

fun main(): Unit {
    val b1 = Box("a")
    val b2 = Box("a")
    val b3 = Box("b")
    println("${eq(b1, b2)},${eq(b1, b3)}")

    val o1: Box<String?> = Box("hi")
    val o2: Box<String?> = Box(null)
    val o3: Box<String?> = Box(null)
    println("${eq(o1, o1)},${eq(o1, o2)},${eq(o2, o3)}")

    val n1 = Box(Box("x"))
    val n2 = Box(Box("x"))
    val n3 = Box(Box("y"))
    println("${eq(n1, n2)},${eq(n1, n3)}")
}
"#,
        b"true,false\ntrue,false,true\ntrue,false\n",
    );
}
