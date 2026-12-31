//! SPEC-1592：收窄 case 的载荷在 Elvis 左侧与 `borrow val` 来源两处的 native 接线（Guide 10 enum
//! payload 消费式匹配；Guide 09 Elvis）。正例在单文件与项目两个入口各跑一次，反例保持原诊断。
use super::{OsStr, TestDirectory, assert_both_native_streams, fs, run};

/// F1：owned subject 的 MoveOnly 可空载荷作 Elvis 左侧，取出即整体消费 subject；同一 case
/// 的其余资源载荷在取出处析构（先于调用输出），空边求值右侧。
#[test]
fn owned_case_payload_elvis_consumes_subject_in_both_entries() {
    assert_both_native_streams(
        r#"class R(val n: String) { deinit() { println("drop " + this.n) } }
enum class Msg { Text(body: String?, n: Int), Two(a: String?, r: R), Quit }
fun show(own m: Msg): Unit {
    when (m) {
        is Msg.Text -> println(m.body ?: "none")
        is Msg.Two -> println(m.a ?: "d")
        is Msg.Quit -> println("quit")
    }
}
fun bound(own m: Msg): String {
    if (m !is Msg.Two) return "skip"
    val s = (m.a) ?: "fallback"
    println("after")
    return s
}
fun main(): Unit {
    show(Msg.Text("hi", 1))
    show(Msg.Text(null, 2))
    show(Msg.Two("x", R("r1")))
    show(Msg.Two(null, R("r2")))
    show(Msg.Quit)
    println(bound(Msg.Two(null, R("r3"))))
    println(bound(Msg.Quit))
}
"#,
        b"hi\nnone\ndrop r1\nx\ndrop r2\nd\nquit\ndrop r3\nafter\nfallback\nskip\n",
        b"",
    );
}

/// F1 的交接直接例形态：`Result<String?, _>` 的 Ok 载荷在 `when` 分支里直接作 Elvis 实参。
#[test]
fn result_success_payload_elvis_argument_runs_in_both_entries() {
    assert_both_native_streams(
        r#"fun pick(flag: Int): Result<String?, String> =
    if (flag == 0) Ok(null) else if (flag == 1) Ok("xy") else Err("bad")
fun main(): Unit {
    var i = 0
    while (i < 3) {
        val line = pick(i)
        when (line) {
            is Ok -> println(line.success ?: "eof")
            is Err -> println("error")
        }
        i = i + 1
    }
}
"#,
        b"eof\nxy\nerror\n",
        b"",
    );
}

/// F2：借用的 MoveOnly 枚举在 `when` 分支或 `is` 收窄后，以 `borrow val` 命名载荷字段；
/// 借用不转移所有权，载荷仍由调用方的 owner 在其作用域末析构。
#[test]
fn borrowed_case_payload_binding_runs_in_both_entries() {
    assert_both_native_streams(
        r#"class R(val n: String) { deinit() { println("drop " + this.n) } }
enum class Msg { Item(r: R, k: Int), Quit }
fun look(m: Msg): Unit {
    when (m) {
        is Msg.Item -> {
            borrow val r = m.r
            println(r.n)
            println(r.n + "!")
        }
        is Msg.Quit -> println("quit")
    }
}
fun peek(m: Msg): Unit {
    if (m is Msg.Item) {
        borrow val r = m.r
        println("peek " + r.n)
    }
}
fun main(): Unit {
    val a = Msg.Item(R("one"), 1)
    look(a)
    peek(a)
    look(Msg.Quit)
    println("end")
}
"#,
        b"one\none!\npeek one\nquit\nend\ndrop one\n",
        b"",
    );
}

/// 借用 binding 与普通字段不获得 owned 载荷：两入口仍报原有分类，不进入 native。
#[test]
fn borrowed_subject_and_ordinary_field_elvis_keep_move_diagnostics() {
    for (source, code) in [
        (
            "enum class Msg { Text(body: String?), Quit }\nfun f(m: Msg): String = when (m) {\n    is Msg.Text -> m.body ?: \"d\"\n    is Msg.Quit -> \"q\"\n}\nfun main(): Unit { println(f(Msg.Quit)) }\n",
            "error[L0133]",
        ),
        (
            "class C(val s: String?)\nfun f(own c: C): String = c.s ?: \"d\"\nfun main(): Unit { println(f(C(null))) }\n",
            "error[L0132]",
        ),
    ] {
        let directory = TestDirectory::create();
        let single = directory.join("single.ko");
        fs::write(&single, source).unwrap();
        fs::create_dir_all(directory.join("src/app")).unwrap();
        fs::write(
            directory.join("src/app/Main.ko"),
            format!("package app\n{source}"),
        )
        .unwrap();
        let manifest = directory.join("project.toml");
        fs::write(&manifest, "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"payload-negative\"\nsource-roots = [\"src\"]\n").unwrap();
        for checked in [
            run([OsStr::new("check"), single.as_os_str()]),
            run([
                OsStr::new("check"),
                OsStr::new("--project"),
                manifest.as_os_str(),
            ]),
        ] {
            assert_eq!(checked.status.code(), Some(1), "{checked:?}");
            assert!(checked.stdout.is_empty());
            let err = String::from_utf8(checked.stderr).unwrap();
            assert_eq!(err.matches(code).count(), 1, "{err}");
            assert_eq!(err.matches("error[").count(), 1, "{err}");
        }
    }
}
