//! SPEC-1341：非 `Equatable` 枚举的单元 case 值条件 `E.N ->` 端到端 native 验收。
use std::{ffi::OsStr, fs};

use super::{TestDirectory, assert_both_native_entries, run};

#[test]
fn non_equatable_enum_unit_case_when_runs_end_to_end() {
    let source = r#"
class Boxed(val n: Int)

enum class E {
    Empty,
    Hold(b: Boxed)
}

enum class Multi {
    A,
    B,
    Hold(b: Boxed)
}

enum class Opt<T> {
    None,
    Some(value: T)
}

fun ownedMatch(own e: E): Int = when (e) {
    E.Empty -> 0
    is E.Hold -> e.b.n
}

fun ownedSnapshotDrop(own e: E): Int = when (e) {
    E.Empty -> 10
    is E.Hold -> 20
}

fun borrowedMatch(e: E): Int = when (e) {
    E.Empty -> 100
    is E.Hold -> e.b.n + 100
}

fun commaMatch(own m: Multi): Int = when (m) {
    Multi.A, Multi.B -> 1
    is Multi.Hold -> m.b.n
}

fun genericOwned(own o: Opt<Boxed>): Int = when (o) {
    Opt.None -> -1
    is Opt.Some -> o.value.n
}

fun genericBorrowed(o: Opt<Boxed>): Int = when (o) {
    Opt.None -> -2
    is Opt.Some -> o.value.n + 1
}

fun main(): Unit {
    println("${ownedMatch(E.Empty)} ${ownedMatch(E.Hold(Boxed(7)))}")
    println("${ownedSnapshotDrop(E.Empty)} ${ownedSnapshotDrop(E.Hold(Boxed(9)))}")
    val keepEmpty = E.Empty
    val keepHold = E.Hold(Boxed(5))
    println("${borrowedMatch(keepEmpty)} ${borrowedMatch(keepHold)}")
    val tempEmpty = when (E.Empty) {
        E.Empty -> 31
        is E.Hold -> 32
    }
    val tempHold = when (E.Hold(Boxed(1))) {
        E.Empty -> 41
        is E.Hold -> 42
    }
    println("${tempEmpty} ${tempHold}")
    println("${commaMatch(Multi.A)} ${commaMatch(Multi.B)} ${commaMatch(Multi.Hold(Boxed(8)))}")
    println("${genericOwned(Opt.None)} ${genericOwned(Opt.Some(Boxed(12)))}")
    val optNone: Opt<Boxed> = Opt.None
    val optSome = Opt.Some(Boxed(13))
    println("${genericBorrowed(optNone)} ${genericBorrowed(optSome)}")
}
"#;
    assert_both_native_entries(source, b"0 7\n10 20\n100 105\n31 42\n1 1 8\n-1 12\n-2 14\n");
}

#[test]
fn non_equatable_enum_variable_selector_still_rejected() {
    let directory = TestDirectory::create();
    let source = directory.join("reject.ko");
    let executable = directory.join("reject");
    fs::write(
        &source,
        r#"
class Boxed(val n: Int)

enum class E {
    Empty,
    Hold(b: Boxed)
}

fun bad(e: E, other: E): Int = when (e) {
    other -> 1
    else -> 2
}

fun main(): Unit {
    println("${bad(E.Empty, E.Empty)}")
}
"#,
    )
    .expect("source write");

    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        executable.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(1), "{built:?}");
    let stderr = String::from_utf8_lossy(&built.stderr);
    assert!(
        stderr.contains("L0107"),
        "expected INVALID_WHEN_CONDITION (L0107), got:\n{stderr}"
    );
}

#[test]
fn nullable_move_only_enum_unit_case_when_runs_end_to_end() {
    let source = r#"
class Boxed(val n: Int) {
    deinit() {
        println("drop:${n}")
    }
}

enum class E {
    Empty,
    Hold(b: Boxed)
}

fun probe(own e: E?): Int = when (e) {
    null -> 0
    E.Empty -> 1
    else -> 2
}

fun probeCaseFirst(own e: E?): Int = when (e) {
    E.Empty -> 11
    null -> 10
    else -> 12
}

fun probeExhaustive(own e: E?): Int = when (e) {
    null -> 20
    E.Empty -> 21
    is E.Hold -> 22
}

fun probeBorrowed(e: E?): Int = when (e) {
    null -> 30
    E.Empty -> 31
    else -> 32
}

fun makeNullable(kind: Int): E? = when (kind) {
    0 -> null
    1 -> E.Empty
    else -> E.Hold(Boxed(kind))
}

fun main(): Unit {
    println("${probe(null)} ${probe(E.Empty)} ${probe(E.Hold(Boxed(7)))}")
    println("${probeCaseFirst(null)} ${probeCaseFirst(E.Empty)} ${probeCaseFirst(E.Hold(Boxed(8)))}")
    println("${probeExhaustive(null)} ${probeExhaustive(E.Empty)} ${probeExhaustive(E.Hold(Boxed(9)))}")
    val bNull: E? = null
    val bEmpty: E? = E.Empty
    val bHold: E? = E.Hold(Boxed(5))
    println("${probeBorrowed(bNull)} ${probeBorrowed(bEmpty)} ${probeBorrowed(bHold)}")
    val t0 = when (makeNullable(0)) {
        null -> 40
        E.Empty -> 41
        else -> 42
    }
    val t1 = when (makeNullable(1)) {
        null -> 40
        E.Empty -> 41
        else -> 42
    }
    val t2 = when (makeNullable(6)) {
        null -> 40
        E.Empty -> 41
        else -> 42
    }
    println("${t0} ${t1} ${t2}")
}
"#;
    assert_both_native_entries(
        source,
        b"drop:7\n0 1 2\ndrop:8\n10 11 12\ndrop:9\n20 21 22\n30 31 32\ndrop:6\n40 41 42\ndrop:5\n",
    );
}

#[test]
fn nullable_move_only_enum_when_reads_payload_end_to_end() {
    let source = r#"
enum class E {
    A(n: Int, s: String),
    B
}

fun readBorrow(e: E?): Int = when (e) {
    null -> -1
    E.B -> 0
    is E.A -> e.n + e.s.length
}

fun readOwn(own e: E?): Int = when (e) {
    null -> -1
    E.B -> 0
    is E.A -> e.s.length
}

fun readInout(inout e: E?): Int = when (e) {
    null -> -1
    E.B -> 0
    is E.A -> e.n + e.s.length
}

fun matchStr(e: E?): Boolean = when (e) {
    null -> false
    E.B -> false
    is E.A -> e.s == "abc"
}

fun main(): Unit {
    val a: E? = E.A(7, "abc")
    val b: E? = E.B
    val c: E? = null
    println("${readBorrow(a)}:${readBorrow(b)}:${readBorrow(c)}")
    println("${readOwn(E.A(7, "abc"))}:${readOwn(null)}")
    var x: E? = E.A(7, "abc")
    var y: E? = null
    println("${readInout(&x)}:${readInout(&y)}")
    println("${matchStr(a)}:${matchStr(E.A(7, "xyz"))}:${matchStr(c)}")
    val localR = when (a) {
        null -> -1
        E.B -> 0
        is E.A -> a.n + a.s.length
    }
    println("${localR}")
    val xs: List<E?> = listOf(E.A(3, "hi"), null, E.B)
    var sum = 0
    for (e in xs) {
        sum += when (e) {
            null -> -1
            E.B -> 0
            is E.A -> e.n + e.s.length
        }
    }
    println("${sum}")
}
"#;
    assert_both_native_entries(source, b"10:0:-1\n3:-1\n10:-1\ntrue:false:false\n10\n4\n");
}

#[test]
fn nullable_move_only_enum_when_moves_payload_end_to_end() {
    let source = r#"
class Res(val id: Int) {
    deinit() {
        println("drop:${this.id}")
    }
}

enum class E {
    A(r1: Res, r2: Res, s: String),
    B
}

fun takeFirst(own e: E?): Res? = when (e) {
    null -> null
    E.B -> null
    is E.A -> e.r1
}

fun takeStr(own e: E?): String = when (e) {
    null -> "none"
    E.B -> "b"
    is E.A -> e.s
}

fun nestedIfWhen(own e: E?): Res? {
    if (e != null) {
        return when (e) {
            E.B -> null
            is E.A -> e.r2
        }
    }
    return null
}

fun localMove(): String {
    val e: E? = E.A(Res(10), Res(11), "local")
    return when (e) {
        null -> "none"
        E.B -> "b"
        is E.A -> e.s
    }
}

fun main(): Unit {
    val n = takeFirst(null)
    println(if (n == null) { "n:null" } else { "n:${n.id}" })
    val b = takeFirst(E.B)
    println(if (b == null) { "b:null" } else { "b:${b.id}" })
    val a = takeFirst(E.A(Res(1), Res(2), "x"))
    println(if (a == null) { "a:null" } else { "a:${a.id}" })
    println(takeStr(null))
    println(takeStr(E.B))
    println(takeStr(E.A(Res(3), Res(4), "ok")))
    println(localMove())
    val r2 = nestedIfWhen(E.A(Res(5), Res(6), "z"))
    println(if (r2 == null) { "r2:null" } else { "r2:${r2.id}" })
}
"#;
    assert_both_native_entries(
        source,
        b"n:null\nb:null\ndrop:2\na:1\nnone\nb\ndrop:3\ndrop:4\nok\ndrop:10\ndrop:11\nlocal\ndrop:5\nr2:6\ndrop:6\ndrop:1\n",
    );
}

#[test]
fn nullable_move_only_enum_when_elvis_payload_runs_end_to_end() {
    let source = r#"
class Res(val id: Int) {
    deinit() {
        println("drop:${this.id}")
    }
}

enum class ES {
    A(r: Res, s: String?),
    B
}

enum class ER {
    A(r: Res?),
    B
}

fun pickStr(own e: ES?): String = when (e) {
    null -> "none"
    ES.B -> "b"
    is ES.A -> e.s ?: "empty"
}

fun pickRes(own e: ER?): Res = when (e) {
    null -> Res(0)
    ER.B -> Res(1)
    is ER.A -> e.r ?: Res(2)
}

fun main(): Unit {
    println(pickStr(ES.A(Res(1), "hi")))
    println(pickStr(ES.A(Res(2), null)))
    println(pickStr(ES.B))
    println(pickStr(null))
    val localE: ES? = ES.A(Res(3), "ok")
    println(when (localE) {
        null -> "none"
        ES.B -> "b"
        is ES.A -> localE.s ?: "empty"
    })
    val a = pickRes(ER.A(Res(10)))
    val b = pickRes(ER.A(null))
    val c = pickRes(ER.B)
    val d = pickRes(null)
    println("${a.id}:${b.id}:${c.id}:${d.id}")
}
"#;
    assert_both_native_entries(
        source,
        b"drop:1\nhi\ndrop:2\nempty\nb\nnone\ndrop:3\nok\n10:2:1:0\ndrop:0\ndrop:1\ndrop:2\ndrop:10\n",
    );
}

#[test]
fn enum_when_diverging_elvis_payload_runs_end_to_end() {
    let source = r#"
class Res(val id: Int) {
    deinit() {
        println("drop:${this.id}")
    }
}

enum class E {
    A(r: Res?, sib: Res),
    B
}

enum class E1 {
    A(r: Res?),
    B
}

fun fOwn(own e: E1): Int = when (e) {
    E1.B -> 0
    is E1.A -> (e.r ?: return -2).id
}

fun fNull(own e: E1?): Int = when (e) {
    null -> -1
    E1.B -> 0
    is E1.A -> (e.r ?: return -2).id
}

fun fOwnSib(own e: E): Int = when (e) {
    E.B -> 0
    is E.A -> (e.r ?: return -2).id
}

fun fNullSib(own e: E?): Int = when (e) {
    null -> -1
    E.B -> 0
    is E.A -> (e.r ?: return -2).id
}

fun fLocal(): Int {
    val e: E? = E.A(Res(40), Res(41))
    return when (e) {
        null -> -1
        E.B -> 0
        is E.A -> (e.r ?: return -2).id
    }
}

fun main(): Unit {
    println("own:${fOwn(E1.B)}:${fOwn(E1.A(null))}:${fOwn(E1.A(Res(5)))}")
    println("null:${fNull(null)}:${fNull(E1.B)}:${fNull(E1.A(null))}:${fNull(E1.A(Res(6)))}")
    println("sib:${fOwnSib(E.B)}:${fOwnSib(E.A(null, Res(11)))}:${fOwnSib(E.A(Res(12), Res(13)))}")
    println("nsib:${fNullSib(null)}:${fNullSib(E.B)}:${fNullSib(E.A(null, Res(21)))}:${fNullSib(E.A(Res(22), Res(23)))}")
    println("loc:${fLocal()}")
}
"#;
    assert_both_native_entries(
        source,
        b"drop:5\nown:0:-2:5\ndrop:6\nnull:-1:0:-2:6\ndrop:11\ndrop:13\ndrop:12\nsib:0:-2:12\ndrop:21\ndrop:23\ndrop:22\nnsib:-1:0:-2:22\ndrop:41\ndrop:40\nloc:40\n",
    );
}

#[test]
fn nullable_enum_is_cond_runs_end_to_end() {
    let source = r#"
class Res(val id: Int) {
    deinit() {
        println("drop:${this.id}")
    }
}

enum class E {
    A(r: Res),
    B
}

enum class C {
    X(n: Int),
    Y
}

fun testBorrow(e: E?): Int = if (e is E.A) { e.r.id } else { -1 }

fun testBorrowNeg(e: E?): Int = if (e !is E.A) { -1 } else { e.r.id }

fun testBorrowVal(e: E?): Boolean = e is E.A

fun testOwn(own e: E?): Int = if (e is E.A) { e.r.id } else { -1 }

fun testInout(inout e: E?): Int = if (e is E.A) { e.r.id } else { -1 }

fun testCopy(c: C?): Int = if (c is C.X) { c.n } else { -1 }

fun testCopyNeg(c: C?): Boolean = c !is C.X

fun main(): Unit {
    val a: E? = E.A(Res(8))
    val b: E? = E.B
    val n: E? = null
    println("b:${testBorrow(a)}:${testBorrow(b)}:${testBorrow(n)}")
    println("bn:${testBorrowNeg(a)}:${testBorrowNeg(b)}:${testBorrowNeg(n)}")
    println("bv:${testBorrowVal(a)}:${testBorrowVal(b)}:${testBorrowVal(n)}")
    println("o:${testOwn(E.A(Res(10)))}:${testOwn(E.B)}:${testOwn(null)}")
    var x: E? = E.A(Res(12))
    var y: E? = null
    println("io:${testInout(&x)}:${testInout(&y)}")
    println("c:${testCopy(C.X(7))}:${testCopy(C.Y)}:${testCopy(null)}")
    println("cn:${testCopyNeg(C.X(7))}:${testCopyNeg(C.Y)}:${testCopyNeg(null)}")
}
"#;
    assert_both_native_entries(
        source,
        b"b:8:-1:-1\nbn:8:-1:-1\nbv:true:false:false\ndrop:10\no:10:-1:-1\nio:12:-1\nc:7:-1:-1\ncn:false:true:true\ndrop:12\ndrop:8\n",
    );
}
