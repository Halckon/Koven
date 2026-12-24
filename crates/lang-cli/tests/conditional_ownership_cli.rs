//! SPEC-1330：条件路径上的 owner 交接。前端接受的程序必须能构建，每个 owner 在所有路径上恰好释放一次；
//! 读取期间改写或移走被读取的值必须报 L0135，而不是求出错误结果或在后端失败。
//! 每个程序都走单文件与项目两个入口。
use std::{
    ffi::OsStr,
    fs,
    path::PathBuf,
    process::{Command, Output},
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
            let checked = Command::new("/usr/bin/leaks")
                .args([
                    OsStr::new("--atExit"),
                    OsStr::new("--"),
                    executable.as_os_str(),
                ])
                .output()
                .unwrap();
            let report = String::from_utf8_lossy(&checked.stdout);
            assert!(
                report.contains(" 0 leaks for 0 total leaked bytes"),
                "{label}: {source}\n{report}"
            );
        }
        #[cfg(not(target_os = "macos"))]
        let _ = OsStr::new("");
    }
}

/// `check` 就必须拒绝，且诊断是读取期间的借用冲突。
fn assert_conflict(source: &str) {
    let directory = TempDir::with_program(source);
    for (label, _, checked) in directory.entries("check") {
        let text = [checked.stdout.as_slice(), checked.stderr.as_slice()].concat();
        let text = String::from_utf8_lossy(&text);
        assert_eq!(checked.status.code(), Some(1), "{label}: {source}\n{text}");
        assert!(text.contains("error[L0135]"), "{label}: {source}\n{text}");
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
fun guard(own o: R?): R { if (o == null) { return R("def") }; return o }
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
