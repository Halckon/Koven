//! SPEC-1330、SPEC-1334：条件路径上的 owner 交接。前端接受的程序必须能构建，每个 owner 在所有路径上恰好释放一次；
//! 读取期间改写或移走被读取的值必须报 L0135，而不是求出错误结果或在后端失败。
//! 每个程序都走单文件与项目两个入口。
use std::{
    ffi::OsStr,
    fs,
    path::PathBuf,
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn with_program(source: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "koven-conditional-ownership-{}-{}",
            std::process::id(),
            NEXT_DIR.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(path.join("src")).unwrap();
        fs::write(path.join("src/main.ko"), source).unwrap();
        fs::write(
            path.join("project.toml"),
            "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"conditional-ownership\"\nsource-roots = [\"src\"]\n",
        )
        .unwrap();
        Self(path)
    }

    /// 两个入口依次执行同一命令；`build` 需要产物路径，`check` 不需要。
    fn entries(&self, command: &str) -> [(&'static str, PathBuf, Output); 2] {
        ["single", "project"].map(|label| {
            let executable = self.0.join(label);
            let mut kovenc = Command::new(env!("CARGO_BIN_EXE_kovenc"));
            kovenc.arg(command);
            if label == "single" {
                kovenc.arg(self.0.join("src/main.ko"));
            } else {
                kovenc.arg("--project").arg(self.0.join("project.toml"));
                if command == "build" {
                    kovenc.args(["--entry", "main"]);
                }
            }
            if command == "build" {
                kovenc.arg("-o").arg(&executable);
            }
            (label, executable, kovenc.output().unwrap())
        })
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// 构建并运行，逐字节比较输出；macOS 再用 `leaks` 确认没有遗漏释放。
fn assert_runs(source: &str, expected: &str) {
    let directory = TempDir::with_program(source);
    for (label, executable, built) in directory.entries("build") {
        assert_eq!(built.status.code(), Some(0), "{label}: {source}\n{built:?}");
        let launched = Command::new(&executable).output().unwrap();
        assert_eq!(launched.status.code(), Some(0), "{label}: {launched:?}");
        assert_eq!(
            String::from_utf8_lossy(&launched.stdout),
            expected,
            "{label}: {source}"
        );
        #[cfg(target_os = "macos")]
        {
            // macOS 15 上 `leaks` 退出后被测进程仍可能残留并握着输出端；用管道等 EOF 会永远挂起，
            // 因此报告写入文件，只等 `leaks` 自身退出（与 `native_cli/macos_leaks.rs` 相同）。
            let report_path = directory.0.join(format!("{label}.leaks"));
            Command::new("/usr/bin/leaks")
                .args([
                    OsStr::new("--atExit"),
                    OsStr::new("--"),
                    executable.as_os_str(),
                ])
                .stdin(Stdio::null())
                .stdout(fs::File::create(&report_path).unwrap())
                .stderr(Stdio::null())
                .status()
                .unwrap();
            let report = fs::read(&report_path).unwrap();
            let report = String::from_utf8_lossy(&report);
            assert!(
                report.contains(" 0 leaks for 0 total leaked bytes"),
                "{label}: {source}\n{report}"
            );
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (OsStr::new(""), Stdio::null());
    }
}

/// `check` 就必须拒绝，且诊断是读取期间的借用冲突。
fn assert_conflict(source: &str) {
    assert_rejected(source, "L0135");
}

fn assert_rejected(source: &str, code: &str) {
    let directory = TempDir::with_program(source);
    for (label, _, checked) in directory.entries("check") {
        let text = [checked.stdout.as_slice(), checked.stderr.as_slice()].concat();
        let text = String::from_utf8_lossy(&text);
        assert_eq!(checked.status.code(), Some(1), "{label}: {source}\n{text}");
        assert!(
            text.contains(&format!("error[{code}]")),
            "{label}: {source}\n{text}"
        );
    }
}

/// Guide 06：主体只求值一次。候选改写主体时，后面的候选曾与新值比较，得到错误分支。
#[test]
fn when_candidates_cannot_change_or_move_the_subject() {
    let prelude = "fun ch(inout v: String): String { v = \"zz\" + \"z\"; return \"no\" }\n\
                   fun chn(inout v: String?): String { v = \"zz\" + \"z\"; return \"no\" }\n\
                   fun eat(own v: String): String = v\n\
                   fun eatn(own v: String?): String = \"no\"\n";
    for body in [
        "var v = \"ol\" + \"d\"; val r = when (v) { ch(&v) -> 1; \"zzz\" -> 7; \"old\" -> 3; else -> 2 }",
        "var v = \"ol\" + \"d\"; val r = when (v) { \"a\", ch(&v), \"zzz\" -> 7; \"old\" -> 3; else -> 2 }",
        "var v: String? = \"ol\" + \"d\"; val r = when (v) { chn(&v) -> 1; \"zzz\" -> 7; else -> 2 }",
        "var v = \"ol\" + \"d\"; val r = when (v) { if (v == \"old\") { v = \"zzz\"; \"no\" } else \"no\" -> 1; \"zzz\" -> 7; else -> 2 }",
        "val v = \"ol\" + \"d\"; val r = when (v) { eat(v) -> 1; else -> 2 }",
        "val v: String? = \"ol\" + \"d\"; val r = when (v) { eatn(v) -> 1; else -> 2 }",
    ] {
        assert_conflict(&format!(
            "{prelude}fun main(): Unit {{ {body}; println(\"${{r}}\") }}\n"
        ));
    }
}

/// 保护只覆盖候选求值：读取主体、改写其他变量，以及分支体内移动主体都仍然合法。
#[test]
fn when_subject_is_free_again_inside_the_selected_branch() {
    assert_runs(
        r#"fun ch(inout v: String): String { v = "zz" + "z"; return "no" }
fun eat(own v: String): Int { println("eat ${v}"); return 9 }
fun pick(own v: String): Int {
    var other = "o" + "p"
    val r = when (v) { ch(&other) -> 1; "xy" -> eat(v); else -> 2 }
    println(other)
    return r
}
fun reset(): Unit {
    var v = "a" + "b"
    when (v) { "ab" -> { v = "c" + "d" }; else -> {} }
    println(v)
}
fun main(): Unit { println("${pick("x" + "y")}"); reset() }
"#,
        "eat xy\nzzz\n9\ncd\n",
    );
}

/// 比较只读取两侧；左侧在右侧求值期间不能被移走或改写，与 String 比较一致。
#[test]
fn nominal_comparison_protects_the_left_operand() {
    let prelude = "value class V(val s: String)\n\
                   enum class E { A(s: String), B }\n\
                   class H(var v: V)\n\
                   fun eat(own v: V): V = v\n\
                   fun reset(inout v: V): V { v = V(\"n\"); return V(\"m\") }\n\
                   fun resetE(inout e: E): E { e = E.B; return E.B }\n\
                   fun resetH(inout h: H): V { h.v = V(\"n\"); return V(\"m\") }\n\
                   fun <T : Equatable> same(own a: T): Boolean = a == give(a)\n\
                   fun <T> give(own a: T): T = a\n";
    for body in [
        "val v = V(\"a\" + \"b\"); println(\"${v == eat(v)}\")",
        "val v = V(\"a\" + \"b\"); println(\"${v != eat(v)}\")",
        "var v = V(\"a\" + \"b\"); println(\"${v == reset(&v)}\")",
        "var e = E.A(\"a\" + \"b\"); println(\"${e == resetE(&e)}\")",
        "var h = H(V(\"a\" + \"b\")); println(\"${h.v == resetH(&h)}\")",
    ] {
        let prelude = prelude.replace(
            "fun <T : Equatable> same(own a: T): Boolean = a == give(a)\n",
            "",
        );
        assert_conflict(&format!("{prelude}fun main(): Unit {{ {body} }}\n"));
    }
    assert_conflict(&format!("{prelude}fun main(): Unit {{}}\n"));
}

#[test]
fn nominal_comparison_still_reads_both_sides() {
    assert_runs(
        r#"value class V(val s: String)
enum class E { A(s: String), B }
fun mk(): V = V("a" + "b")
fun <T : Equatable> same(a: T, b: T): Boolean = a == b
fun main(): Unit {
    val v = mk()
    println("${v == mk()} ${v == v} ${v != mk()}")
    val e = E.A("x" + "y")
    println("${e == E.B} ${e == e} ${same("a", "a")} ${same(1, 2)}")
}
"#,
        "true true false\nfalse true true false\n",
    );
}

/// `s = if (c) s else …`：一条分支把旧值移进结果，另一条仍持有旧值，后者必须在出口释放它。
#[test]
fn conditional_self_assignment_releases_the_old_value_once() {
    assert_runs(
        r#"class R(val n: String)
fun mk(): R = R("n" + "ew")
fun text(c: Boolean): Unit { var s = "a" + "b"; s = if (c) s else "x" + "y"; println(s) }
fun owner(c: Boolean): Unit { var r = R("o" + "ld"); r = if (c) r else mk(); println(r.n) }
fun list(c: Boolean): Unit { var l = listOf(1, 2); l = if (c) l else listOf(3); println("${l.size}") }
fun chosen(c: Int): Unit {
    var s = "a" + "b"
    s = when (c) { 0 -> s; 1 -> "one" + ""; else -> if (c == 2) "two" + "" else s }
    println(s)
}
fun subject(k: String): Unit { var s = "a" + "b"; s = when (k) { "keep" -> s; else -> k + "!" }; println(s) }
fun turns(): Unit {
    var s = "s" + ""
    for (i in 0..<4) { s = if (i % 2 == 0) s else s + "${i}" }
    println(s)
}
fun early(c: Int): String { var s = "a" + "b"; s = if (c == 0) s else if (c == 1) "k" + "" else return "out"; return s }
fun main(): Unit {
    text(true); text(false); owner(true); owner(false); list(true); list(false)
    for (c in 0..3) { chosen(c) }
    subject("keep"); subject("k"); turns()
    println(early(0)); println(early(1)); println(early(2))
}
"#,
        "ab\nxy\nold\nnew\n2\n1\nab\none\ntwo\nab\nab\nk!\ns13\nab\nk\nout\n",
    );
}

/// 条件消费 `own this`：未消费的路径（else、隐式落空、短路、循环正常退出）都要释放接收者。
#[test]
fn conditionally_consumed_receiver_is_released_on_every_path() {
    assert_runs(
        r#"class C(val n: String) {
    own fun fin(): Unit { println(this.n) }
    own fun ok(): Boolean { println(this.n); return true }
    own fun ifOnly(c: Boolean): Unit { if (c) { this.fin() }; println("tail") }
    own fun chosen(c: Int): Unit { when (c) { 1 -> this.fin(); 2 -> println("two"); else -> println("e") }; println("tail") }
    own fun bare(c: Boolean): Unit { when { c -> this.fin(); else -> println("e") } }
    own fun flag(c: Boolean): Unit { when (c) { true -> this.fin(); false -> println("no") } }
    own fun short(c: Boolean): Unit { if (c && this.ok()) { println("x") }; println("tail") }
    own fun loops(at: Int): Unit {
        var i = 0
        while (i < 3) { if (i == at) { this.fin(); break }; i = i + 1 }
        println("tail")
    }
    own fun each(at: Int): Unit { for (i in 0..<3) { if (i == at) { this.fin(); break } }; println("tail") }
    own fun nested(a: Boolean, b: Boolean): Unit { if (a) { when (b) { true -> this.fin(); false -> println("mid") } } else { println("out") } }
}
class G<T>(val v: T) {
    own fun fin(): Unit { println("g") }
    own fun go(c: Int): Unit { when (c) { 1 -> this.fin(); else -> println("e") } }
}
fun main(): Unit {
    C("a" + "1").ifOnly(true); C("a" + "2").ifOnly(false)
    for (c in 1..3) { C("b${c}").chosen(c) }
    C("c" + "1").bare(true); C("c" + "2").bare(false)
    C("d" + "1").flag(true); C("d" + "2").flag(false)
    C("e" + "1").short(true); C("e" + "2").short(false)
    C("f" + "1").loops(1); C("f" + "2").loops(9)
    C("h" + "1").each(1); C("h" + "2").each(9)
    C("i" + "1").nested(true, true); C("i" + "2").nested(true, false); C("i" + "3").nested(false, true)
    G<String>("s" + "").go(1); G<Int>(4).go(2)
}
"#,
        "a1\ntail\ntail\nb1\ntail\ntwo\ntail\ne\ntail\nc1\ne\nd1\nno\ne1\nx\ntail\ntail\nf1\ntail\ntail\nh1\ntail\ntail\ni1\nmid\nout\ng\ne\n",
    );
}

/// 收窄后的 class 与 String 一样可以按值返回；空值路径不析构，非空路径恰好析构一次。
#[test]
fn narrowed_owner_moves_out_through_return_and_value_if() {
    assert_runs(
        r#"class R(val n: String) { deinit() { println("drop ${this.n}") } }
class P(val n: String)
fun make(b: Boolean): P? = if (b) P("m" + "k") else null
fun guard(own o: R?): R { if (o != null) { return o }; return R("def") }
fun inside(own o: P?): P { if (o != null) { return o }; return P("d" + "ef") }
fun both(own o: P?): P { if (o == null) { return P("d" + "ef") } else { return o } }
fun local(b: Boolean): P { val o = make(b); if (o == null) { return P("d" + "ef") }; return o }
fun body(own o: P?): P = if (o != null) o else P("d" + "ef")
fun flipped(own o: P?): P = if (o == null) P("d" + "ef") else o
fun text(own o: String?): String = if (o != null) o else "d" + "ef"
fun main(): Unit {
    println(guard(R("a")).n); println(guard(null).n)
    println(inside(P("b" + "")).n); println(inside(null).n)
    println(both(P("c" + "")).n); println(both(null).n)
    println(local(true).n); println(local(false).n)
    println(body(P("d" + "")).n); println(body(null).n)
    println(flipped(P("e" + "")).n); println(flipped(null).n)
    println(text("f" + "")); println(text(null))
}
"#,
        "a\ndrop a\ndef\ndrop def\nb\ndef\nc\ndef\nmk\ndef\nd\ndef\ne\ndef\nf\ndef\n",
    );
}

/// 直接读取临时 value class 的 Copyable 字段，不必先绑定局部。
#[test]
fn copyable_value_class_temporary_field_reads() {
    assert_runs(
        r#"value class D(val n: Long, val ok: Boolean)
fun d(n: Long): D { println("make"); return D(n, n > 1L) }
fun main(): Unit {
    println("${D(5L, true).n}")
    println("${d(7L).n + 1L} ${(d(1L)).ok}")
}
"#,
        "5\nmake\nmake\n8 false\n",
    );
}

/// SPEC-1334 N1：lambda 捕获已收窄为非空的绑定时按内值读取；body 内部才判空的捕获仍接受 null。
#[test]
fn lambda_captures_read_the_narrowed_value() {
    assert_runs(
        r#"class R(val n: Int) { deinit() { println("drop ${this.n}") } }
value class V(val a: Int)
fun add(x: Int?): Int { if (x == null) { return 0 }; val g: (Int) -> Int = { y -> x + y }; return g(2) + g(3) }
fun local(b: Boolean): Int { val x: Int? = if (b) 7 else null; if (x != null) { val g: () -> Int = { -> x * 2 }; return g() }; return -1 }
fun apply(f: (Int) -> Int): Int = f(10)
fun direct(x: Int?): Int = if (x != null) apply({ y -> x + y }) else 0
fun escape(x: Int?): (Int) -> Int { if (x == null) { error("null") }; return move { y -> x + y } }
fun moved(own x: R?): Unit { if (x != null) { val g: () -> Int = move { -> x.n }; println("${g()} ${g()}") }; println("tail") }
fun plain(v: V?, d: Double?): Unit { if (v != null && d != null) { val g: () -> Unit = { -> println("${v.a} ${d}") }; g() } }
fun inner(x: Int?): Int { val g: () -> Int = { -> if (x != null) x else -5 }; return g() }
fun turns(x: Int?): Int { if (x == null) { return 0 }; val g: (Int) -> Int = { n -> var s = 0; for (i in 0..<n) { s = s + x }; s }; return g(3) }
fun owned(own x: R?): Int { if (x == null) { return 0 }; val g: (Int) -> Int = { y -> x.n + y }; return g(2) + g(0) }
fun lent(x: R?): Int { if (x == null) { return 0 }; val g: (Int) -> Int = { y -> x.n + y }; return g(2) }
fun text(own x: String?): Unit { if (x != null) { val g: () -> Unit = { -> println(x) }; g(); g() } }
fun main(): Unit {
    println("${add(3)} ${add(null)} ${local(true)} ${local(false)} ${direct(1)} ${direct(null)}")
    val h = escape(3)
    println("${h(2)} ${inner(4)} ${inner(null)} ${turns(5)}")
    plain(V(1), 2.5); plain(null, 1.0)
    println("${owned(R(4))}"); println("${owned(null)}")
    println("${lent(R(5))}"); println("${lent(null)}")
    text("a" + "b"); text(null)
    moved(R(6)); moved(null)
}
"#,
        "11 0 14 -1 11 0\n5 4 -5 15\n1 2.5\ndrop 4\n10\n0\ndrop 5\n7\n0\nab\nab\n6 6\ndrop 6\ntail\ntail\n",
    );
}

/// SPEC-1334 N2：非空路径把 class 按值交出并恰好析构一次，空值路径不析构，调用后的语句照常执行。
#[test]
fn narrowed_class_is_consumed_by_value_once() {
    assert_runs(
        r#"class R(val n: String) { deinit() { println("drop ${this.n}") } }
class P(val n: String)
fun eat(own r: R): Unit { println("eat"); println(r.n.clone()) }
fun eatp(own r: P): Unit { println("eat"); println(r.n.clone()) }
fun size(own r: R): Int { println("size"); println(r.n.clone()); return 3 }
fun make(b: Boolean): R? = if (b) R("m" + "k") else null
fun plain(own o: P?): Unit { if (o != null) eatp(o) }
fun bare(own o: R?): Unit { if (o != null) eat(o); println("tail") }
fun flipped(own o: R?): Unit { if (o == null) { println("none") } else { println(o.n); eat(o) }; println("tail") }
fun local(b: Boolean): Unit { val o = make(b); if ((o != null)) { eat(o) } else { println("none") }; println("tail") }
fun guard(own o: R?): R { if (o == null) { return R("def") }; return o }
fun after(own o: R?): Unit { if (o == null) { println("none"); return }; println("mid"); eat(o); println("tail") }
fun early(own o: R?): Unit { if (o != null) { eat(o); return }; println("tail") }
fun result(own o: R?): Int { if (o != null) { return size(o) }; return 0 }
fun value(own o: R?): Int { return if (o != null) size(o) else 0 }
fun pair(own a: R, own b: R): Unit { println("pair") }
fun leave(own o: R?, c: Boolean): Unit { if (o != null) { pair(o, if (c) R("z") else return); println("mid") }; println("tail") }
fun some(own o: R?): Unit { if (o != null) { if (o.n == "u") { eat(o); return }; println("keep") } else { println("none"); return }; println("tail") }
fun each(): Unit { for (i in 0..<3) { val o = make(i == 1); if (o != null) { eat(o) }; println("i${i}") } }
fun main(): Unit {
    plain(P("p" + "")); plain(null)
    bare(R("a" + "")); bare(null)
    flipped(R("b")); flipped(null)
    local(true); local(false)
    println(guard(R("c")).n); println(guard(null).n)
    after(R("d")); after(null)
    early(R("e")); early(null)
    println("${result(R("f"))} ${result(null)}")
    println("${value(R("g"))} ${value(null)}")
    leave(R("s"), true); leave(R("t"), false); leave(null, true)
    some(R("u")); some(R("w")); some(null)
    each()
}
"#,
        "eat\np\neat\na\ndrop a\ntail\ntail\nb\neat\nb\ndrop b\ntail\nnone\ntail\neat\nmk\ndrop mk\ntail\nnone\ntail\n\
         c\ndrop c\ndef\ndrop def\nmid\neat\nd\ndrop d\ntail\nnone\neat\ne\ndrop e\ntail\n\
         size\nf\ndrop f\n3 0\nsize\ng\ndrop g\n3 0\n\
         pair\ndrop z\ndrop s\nmid\ntail\ndrop t\ntail\neat\nu\ndrop u\nkeep\ntail\ndrop w\nnone\n\
         i0\neat\nmk\ndrop mk\ni1\ni2\n",
    );
}

/// SPEC-1334 N3：借用枚举的容器载荷可以直接读 `.size`；`in` 接受 `borrow val` 形成的 View。
#[test]
fn borrowed_payload_size_and_view_membership() {
    assert_runs(
        r#"import koven.algorithms.*
enum class E { A(xs: List<Int>), M(m: Map<String, Int>), L(xs: MutableList<String>), D(a: Array<Int>), B }
fun size(e: E): Int = when (e) { is E.A -> e.xs.size; is E.M -> e.m.size; is E.L -> e.xs.size; is E.D -> e.a.size; is E.B -> 0 }
fun owned(own e: E): Unit { when (e) { is E.A -> println("o ${e.xs.size}"); else -> println("else") } }
fun member(xs: List<Int>): Boolean { borrow val w = xs.take(2); return 5 in w }
fun absent(xs: List<Int>): Boolean { borrow val w = xs.take(2); return 5 !in w }
fun main(): Unit {
    println("${size(E.A(listOf(1, 2)))} ${size(E.M(mapOf("a" to 1)))} ${size(E.L(mutableListOf("x" + "y")))} ${size(E.D(arrayOf(1, 2, 3)))} ${size(E.B)}")
    owned(E.A(listOf(1, 2, 3))); owned(E.B)
    println("${member(listOf(1, 5, 2))} ${member(listOf(1, 2, 5))} ${absent(listOf(1, 5, 2))} ${absent(listOf(1, 2, 5))}")
}
"#,
        "2 1 1 3 0\no 3\nelse\ntrue false false true\n",
    );
}

/// 收窄被改写或移动破坏后，捕获与按值消费仍报原诊断，不能沿用旧证明。
#[test]
fn broken_narrowing_keeps_its_diagnostic() {
    let prelude = "class R(val n: Int) { deinit() { println(\"drop\") } }\n\
                   fun eat(own r: R): Unit { println(\"${r.n}\") }\n";
    for (body, code) in [
        (
            "fun f(own o: R?): Unit { if (o != null) { eat(o); println(\"${o.n}\") } }",
            "L0131",
        ),
        (
            "fun f(own o: R?): Unit { if (o != null) { eat(o) }; if (o == null) { println(\"n\") } }",
            "L0131",
        ),
        (
            "fun f(own o: R?): Unit { var p = o; if (p != null) { p = null; eat(p) } }",
            "L0084",
        ),
        (
            "fun f(x: Int?): Unit { var y = x; if (y != null) { y = null; val g: () -> Int = { -> y + 1 }; println(\"${g()}\") } }",
            "L0085",
        ),
        (
            "fun f(x: Int?): Unit { var y = x; if (y != null) { val g: () -> Int = { -> y + 1 }; y = null; println(\"${g()}\") } }",
            "L0085",
        ),
    ] {
        assert_rejected(&format!("{prelude}{body}\nfun main(): Unit {{}}\n"), code);
    }
}

/// SPEC-1408：仅第一条原始两层形状晋级；其余两条仍明确 deferred，不放宽条件所有权。
#[test]
fn asymmetric_consumption_beyond_the_null_edge_stays_deferred() {
    let mut first = true;
    let prelude = "class R(val n: Int) { deinit() { println(\"drop ${this.n}\") } }\n\
                   fun eat(own r: R): Unit { println(\"${r.n}\") }\n";
    for body in [
        "fun f(own o: R?, c: Boolean): Unit { if (o != null) { if (c) eat(o); println(\"mid\") } }",
        "fun f(own o: R?, c: Boolean): Unit { if (o != null && c) { eat(o) }; println(\"tail\") }",
        "fun f(own p: R?): Unit { var o = p; if (o != null) { eat(o) } else { o = R(5) }; println(\"tail\") }",
    ] {
        let source = format!("{prelude}{body}\nfun main(): Unit {{}}\n");
        // Keep this first original literal and empty-main template for the
        // independently source-matched FE/SSA tests. Only replace its entry
        // here to execute every real null/retained/consumed path once.
        if std::mem::take(&mut first) {
            let old = "fun main(): Unit {}";
            assert_eq!(source.matches(old).count(), 1);
            let program = source.replacen(
                old,
                "fun main(): Unit { f(null, false); f(null, true); f(R(1), false); f(R(2), true) }",
                1,
            );
            let directory = TempDir::with_program(&program);
            for (label, executable, checked) in directory.entries("check") {
                assert!(
                    checked.status.success() && checked.stderr.is_empty(),
                    "{label}: {checked:?}"
                );
                assert!(!executable.exists(), "{label}: check created executable");
            }
            for (label, executable, built) in directory.entries("build") {
                assert!(
                    built.status.success() && built.stderr.is_empty(),
                    "{label}: {built:?}"
                );
                let launched = Command::new(executable).output().unwrap();
                assert!(
                    launched.status.success() && launched.stderr.is_empty(),
                    "{label}: {launched:?}"
                );
                assert_eq!(
                    launched.stdout, b"mid\ndrop 1\n2\ndrop 2\nmid\n",
                    "{label}: {program}"
                );
            }
            continue;
        }
        let directory = TempDir::with_program(&source);
        for (label, executable, built) in directory.entries("build") {
            let text = String::from_utf8_lossy(&built.stderr);
            // 单文件与项目入口的失败退出码不同，这里只关心没有产物且原因明确。
            assert!(!built.status.success(), "{label}: {source}\n{text}");
            assert!(text.contains("deferred codegen facts"), "{label}: {text}");
            assert!(!executable.exists(), "{label}: {source}");
        }
    }
}

/// SPEC-1408 must not turn the consumed nested arm into a usable nullable binding.
#[test]
fn nested_nullable_partial_move_keeps_l0131_on_both_entries() {
    let source = r#"class R(val n: Int) { deinit() { println("drop ${this.n}") } }
fun eat(own r: R): Unit { println("${r.n}") }
fun f(own o: R?, c: Boolean): Unit { if (o != null) { if (c) { eat(o); println("${o.n}") }; println("mid") } }
fun main(): Unit {}
"#;
    let directory = TempDir::with_program(source);
    for command in ["check", "build"] {
        for (label, executable, output) in directory.entries(command) {
            let text = [output.stdout.as_slice(), output.stderr.as_slice()].concat();
            let text = String::from_utf8_lossy(&text);
            assert!(
                !output.status.success(),
                "{label}/{command}: {source}\n{text}"
            );
            assert!(
                text.contains("error[L0131]"),
                "{label}/{command}: {source}\n{text}"
            );
            assert!(
                !executable.exists(),
                "{label}/{command}: invalid source created executable"
            );
        }
    }
}
