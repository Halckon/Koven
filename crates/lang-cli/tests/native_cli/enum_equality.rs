//! SPEC-1390：枚举判等按存储逐层展开，收窄后的整值读取仍比较整个枚举。
use std::{ffi::OsStr, fs};

use super::{TestDirectory, assert_both_native_entries, run};

#[test]
fn enum_equality_compares_variant_before_ordered_payload_fields() {
    assert_both_native_entries(
        r#"
enum class Token {
    Empty,
    Number(number: Int),
    Pair(first: Long, second: Boolean),
    Closed;

    fun samePair(other: Token): Boolean = when (this) {
        is Pair -> this == other
        else -> false
    }
}

fun same(left: Token, right: Token): Boolean = left == right
fun different(left: Token, right: Token): Boolean = left != right

fun sameNarrowedPair(left: Token, right: Token): Boolean = when (left) {
    is Token.Pair -> when (right) {
        is Token.Pair -> left == right
        else -> false
    }
    else -> false
}

fun left(): Token { println("left"); return Token.Pair(1L, true) }
fun right(): Token { println("right"); return Token.Pair(1L, true) }

fun snapshot(): Boolean {
    var token: Token = Token.Pair(1L, true)
    val same = token == if (true) { token = Token.Number(1); Token.Pair(1L, true) } else { Token.Empty }
    if (different(token, Token.Number(1))) { error("right operand did not reassign") }
    return same
}

fun main(): Unit {
    if (!same(Token.Empty, Token.Empty)) { error("same empty variant") }
    if (same(Token.Empty, Token.Closed)) { error("different empty variants") }
    if (!different(Token.Empty, Token.Number(0))) { error("empty and data variants") }
    if (same(Token.Number(1), Token.Pair(1L, true))) { error("different active layouts") }
    if (different(Token.Number(7), Token.Number(7))) { error("same single field") }
    if (!different(Token.Number(7), Token.Number(8))) { error("different single field") }
    if (same(Token.Pair(1L, true), Token.Pair(2L, true))) { error("different first field") }
    if (same(Token.Pair(1L, true), Token.Pair(1L, false))) { error("different second field") }
    if (!sameNarrowedPair(Token.Pair(1L, true), Token.Pair(1L, true))) { error("narrowed operands") }
    if (!Token.Pair(1L, true).samePair(Token.Pair(1L, true))) { error("narrowed receiver") }
    if (left() != right()) { error("equal dynamic operands") }
    if (!snapshot()) { error("left value was reread") }
    println("variants and payloads")
}
"#,
        b"left\nright\nvariants and payloads\n",
    );
}

#[test]
fn nullable_nominal_equality_compares_present_values_and_snapshots_the_left_operand() {
    assert_both_native_entries(
        r#"
enum class Reading { Point(x: Int, weight: Double), Alternate(x: Int, weight: Double), Empty }
value class Position(val x: Int, val y: Int)

fun sameReading(left: Reading?, right: Reading?): Boolean = left == right
fun differentPosition(left: Position?, right: Position?): Boolean = left != right

fun compare(change: Boolean, initial: Position?, other: Position?): Boolean {
    var current: Position? = initial
    val same = current == if (change) { current = Position(7, 8); initial } else { other }
    if (change && !differentPosition(current, initial) && initial != null) {
        error("right operand did not replace the binding")
    }
    return same
}

fun main(): Unit {
    val zero: Double = 0.0
    val nan = zero / zero
    if (!sameReading(null, null) || sameReading(null, Reading.Empty) ||
        sameReading(Reading.Empty, null) || !sameReading(Reading.Empty, Reading.Empty) ||
        !sameReading(Reading.Point(1, zero), Reading.Point(1, -zero)) ||
        sameReading(Reading.Point(1, nan), Reading.Point(1, nan)) ||
        sameReading(Reading.Point(1, zero), Reading.Point(2, zero)) ||
        sameReading(Reading.Point(1, zero), Reading.Alternate(1, zero))) {
        error("nullable enum presence, discriminant or active payload")
    }
    if (differentPosition(null, null) || !differentPosition(Position(1, 2), null) ||
        !differentPosition(null, Position(1, 2)) || differentPosition(Position(1, 2), Position(1, 2)) ||
        !differentPosition(Position(1, 2), Position(1, 3)) ||
        !compare(true, Position(1, 2), null) || !compare(true, null, null) ||
        compare(false, Position(1, 2), Position(1, 3))) {
        error("nullable value class presence, fields or evaluation order")
    }
    println("nullable nominal equality")
}
"#,
        b"nullable nominal equality\n",
    );
}

#[test]
fn mixed_nullable_nominal_equality_keeps_constructor_fields_in_their_own_context() {
    assert_both_native_entries(
        r#"
value class Position(val x: Int?)
enum class Reading { Sample(number: Int?), Empty }

fun sameLeft(left: Position?, right: Position): Boolean = left == right
fun sameRight(left: Position, right: Position?): Boolean = left == right
fun isPresent(value: Position?): Boolean = value != null
fun sameReadingLeft(left: Reading?, right: Reading): Boolean = left == right
fun sameReadingRight(left: Reading, right: Reading?): Boolean = left == right
fun isReadingPresent(value: Reading?): Boolean = value != null

fun main(): Unit {
    val present: Position? = Position(null)
    if (present == null || !isPresent(Position(null)) || isPresent(null)) {
        error("outer presence must be distinct from an empty field")
    }
    if (!sameLeft(Position(null), Position(null)) || sameLeft(Position(null), Position(0)) ||
        sameLeft(null, Position(null)) || !sameRight(Position(null), Position(null)) ||
        sameRight(Position(0), Position(null)) || sameRight(Position(null), null)) {
        error("wrong nested presence or field payload")
    }
    val tagged: Reading? = Reading.Sample(null)
    if (tagged == null || !isReadingPresent(Reading.Sample(null)) || isReadingPresent(null) ||
        !sameReadingLeft(Reading.Sample(null), Reading.Sample(null)) ||
        sameReadingLeft(Reading.Sample(null), Reading.Sample(0)) ||
        sameReadingLeft(null, Reading.Sample(null)) ||
        !sameReadingRight(Reading.Sample(null), Reading.Sample(null)) ||
        sameReadingRight(Reading.Empty, Reading.Sample(null)) ||
        sameReadingRight(Reading.Sample(null), null)) {
        error("wrong tagged payload or outer presence")
    }
    println("nullable constructor field equality")
}
"#,
        b"nullable constructor field equality\n",
    );
}

#[test]
fn enum_equality_compares_repeated_and_nested_enum_layouts() {
    assert_both_native_entries(
        r#"
enum class Inner { Number(number: Int), Weight(weight: Float), Empty }
enum class Middle { Nested(value: Inner), Pair(left: Inner, right: Inner?), Empty }
value class Wrapped(val inner: Inner, val optional: Middle?)
enum class Outer { First(first: Inner), Second(second: Inner), Deep(middle: Middle), Held(item: Wrapped) }

fun equal(left: Outer, right: Outer): Boolean = left == right
fun deep(inner: Inner, optional: Inner?): Outer = Outer.Deep(Middle.Pair(inner, optional))

fun main(): Unit {
    val zero = 0f
    if (equal(Outer.First(Inner.Number(1)), Outer.Second(Inner.Number(1)))) { error("outer tag") }
    if (!equal(Outer.Second(Inner.Number(1)), Outer.Second(Inner.Number(1)))) { error("second layout") }
    if (equal(Outer.Second(Inner.Number(1)), Outer.Second(Inner.Number(2)))) { error("second payload") }
    if (equal(Outer.First(Inner.Number(0)), Outer.First(Inner.Weight(zero)))) { error("inner tag") }
    if (!equal(Outer.First(Inner.Weight(zero)), Outer.First(Inner.Weight(-zero)))) { error("signed zero") }
    if (equal(Outer.First(Inner.Weight(zero / zero)), Outer.First(Inner.Weight(zero / zero)))) { error("NaN") }
    if (!equal(deep(Inner.Number(1), null), deep(Inner.Number(1), null))) { error("absent nested enum") }
    if (equal(deep(Inner.Number(1), null), deep(Inner.Number(1), Inner.Empty))) { error("nested presence") }
    if (equal(deep(Inner.Number(1), Inner.Number(2)), deep(Inner.Number(1), Inner.Number(3)))) { error("last field") }
    val held = Outer.Held(Wrapped(Inner.Empty, Middle.Nested(Inner.Number(4))))
    if (!equal(held, held) || equal(held, Outer.Held(Wrapped(Inner.Empty, null)))) { error("wrapped enum") }
    println("nested enum layouts")
}
"#,
        b"nested enum layouts\n",
    );
}

#[test]
fn move_only_enum_equality_borrows_nested_and_narrowed_operands() {
    assert_both_native_entries(
        r#"
enum class Label { Text(text: String?), Code(code: Int), Empty }
value class Entry(val label: Label, val marker: Unit, val extra: Label?)
enum class Token { One(entry: Entry), Two(entry: Entry, other: Label), Empty }

fun none(): Unit {}
fun text(value: String): Label = Label.Text("${value}!")
fun token(value: String): Token = Token.Two(Entry(text(value), none(), text("x")), text(value))
fun both(left: Token, right: Token): Boolean = when (left) {
    is Token.Two -> when (right) {
        is Token.Two -> left == right
        else -> false
    }
    else -> left == right
}

fun main(): Unit {
    val left = token("a")
    val right = token("a")
    val other = token("b")
    if (!both(left, right) || both(left, other) || both(left, Token.Empty)) { error("narrowed") }
    if (left != right || token("a") != left || left == Token.One(Entry(Label.Empty, none(), null))) { error("direct") }
    if (Label.Text(null) == Label.Text("") || Label.Text(null) != Label.Text(null)) { error("presence") }
    println("move-only enums")
}
"#,
        b"move-only enums\n",
    );
}

#[test]
fn narrowed_enum_equality_accepts_a_nullable_or_generic_other_side() {
    assert_both_native_entries(
        r#"
enum class Token<T> { Item(value: T), Pair(left: T, right: T), Empty }

fun <T : Equatable> narrowed(left: Token<T>, right: Token<T>): Boolean = when (left) {
    is Token.Item -> left == right
    else -> right == left
}
fun optional(left: Token<Int>, right: Token<Int>?): Boolean = when (left) {
    is Token.Item -> left == right
    else -> false
}

fun main(): Unit {
    val item: Token<Int> = Token.Item(1)
    if (!narrowed(item, Token.Item(1)) || narrowed(item, Token.Pair(1, 1))) { error("generic") }
    if (!narrowed(Token.Item("a"), Token.Item("a")) || narrowed(Token.Item("a"), Token.Pair("a", "a"))) { error("String") }
    if (!optional(item, item) || optional(item, null) || optional(item, Token.Item(2))) { error("nullable") }
    val empty: Token<Int> = Token.Empty
    val nested: Token<Token<Int>> = Token.Pair(item, empty)
    val other: Token<Token<Int>> = Token.Pair(empty, empty)
    if (nested != nested || nested == other) { error("nested generic") }
    println("narrowed operands")
}
"#,
        b"narrowed operands\n",
    );
}

#[test]
fn enum_equality_rejects_layouts_beyond_the_plan_budget() {
    // 每层引用下一层两次，展开体量逐层翻倍；超过上限时报不支持，不生成巨大的控制流。
    let mut source = String::from("enum class E0 { Number(number: Int), Empty }\n");
    for level in 1..12 {
        source += &format!(
            "enum class E{level} {{ First(first: E{0}), Second(second: E{0}) }}\n",
            level - 1
        );
    }
    source += "fun equal(left: E11, right: E11): Boolean = left == right\n";
    source += "fun check(value: E11): Boolean = equal(value, value)\n";
    let value = (1..12).fold("E0.Empty".to_owned(), |inner, level| {
        format!("E{level}.First({inner})")
    });
    source += &format!("fun main(): Unit {{ if (check({value})) {{ println(\"equal\") }} }}\n");
    let directory = TestDirectory::create();
    let path = directory.join("main.ko");
    fs::write(&path, source).unwrap();
    let checked = run([OsStr::new("check"), path.as_os_str()]);
    assert_eq!(checked.status.code(), Some(0), "{checked:?}");
    let output = directory.join("main");
    let built = run([
        OsStr::new("build"),
        path.as_os_str(),
        OsStr::new("-o"),
        output.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(2), "{built:?}");
    assert!(
        String::from_utf8_lossy(&built.stderr).contains("UnsupportedNode"),
        "{built:?}"
    );
    assert!(!output.exists());
}
