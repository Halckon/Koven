//! SPEC-1338：同一 package 不同文件的同名顶层 `private` 声明各自使用自己的身份。
//!
//! 两个文件的声明刻意同名、同序，使文件局部编号逐一相同；任何只按名称或局部编号区分的环节都会
//! 用错布局、析构或函数体。
use super::{Command, OsStr, TestDirectory, fs, run};

const FIRST: &str = r#"package app
private const val LIMIT: Int = 1
private fun helper(): String = "first"
private class Res(val tag: Int) {
    fun show(): Unit { println("first res ${tag}") }
    deinit() { println("first drop ${tag}") }
    companion { fun make(): Res = Res(LIMIT) }
}
private value class Point(val x: Int) { fun sum(): Int = x }
private enum class Kind { One, Two(v: Int) }
private object Tool { fun name(): String = "first tool" }
private class Cell<T>(val v: T) { fun text(): String = "first cell" }
private fun <T> wrap(own value: T): Cell<T> = Cell(value)
private fun kind(k: Kind): Int = when (k) { is Kind.One -> 1
is Kind.Two -> k.v }
internal fun leak(): Res = Res(7)
fun runFirst(): Unit {
    val res = Res.make()
    res.show()
    println("${helper()} ${Point(3).sum()} ${kind(Kind.Two(4))} ${Tool.name()}")
    val cell = wrap(Res(2))
    println("${cell.text()} ${cell.v.tag}")
    app.helper()
}
"#;

const SECOND: &str = r#"package app
private const val LIMIT: String = "one"
private fun helper(): String = "second"
private class Res(val tag: String, val extra: Long) {
    fun show(): Unit { println("second res ${tag} ${extra}") }
    deinit() { println("second drop ${tag}") }
    companion { fun make(): Res = Res(app.LIMIT, 9L) }
}
private value class Point(val x: Int, val y: Int) { fun sum(): Int = x + y }
private enum class Kind { One, Two(v: String) }
private object Tool { fun name(): String = "second tool" }
private class Cell<T>(val v: T) { fun text(): String = "second cell" }
private fun <T> wrap(own value: T): Cell<T> = Cell(value)
private fun kind(k: Kind): Int = when (k) { is Kind.One -> 1
is Kind.Two -> k.v.length }
fun runSecond(): Unit {
    val res = Res.make()
    res.show()
    println("${helper()} ${Point(3, 5).sum()} ${kind(Kind.Two("abc"))} ${Tool.name()}")
    val cell = wrap(Res("two", 8L))
    println("${cell.text()} ${cell.v.tag}")
    val other = leak()
    other.show()
}
"#;

const MAIN: &str = "package app\nfun main(): Unit {\n    runFirst()\n    runSecond()\n}\n";

const OUTPUT: &str = "first res 1\nfirst 3 4 first tool\nfirst cell 2\nfirst drop 2\nfirst drop 1\n\
second res one 9\nsecond 8 3 second tool\nsecond cell two\nfirst res 7\nfirst drop 7\nsecond drop two\nsecond drop one\n";

/// 以 `(文件名, 源码)` 建立 `app` package 的项目，返回 manifest 路径。
fn project(directory: &TestDirectory, files: &[(&str, &str)]) -> std::path::PathBuf {
    fs::create_dir_all(directory.join("src/app")).unwrap();
    for (name, text) in files {
        fs::write(directory.join(&format!("src/app/{name}")), text).unwrap();
    }
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"private-names\"\nsource-roots = [\"src\"]\n",
    )
    .unwrap();
    manifest
}

fn check(files: &[(&str, &str)]) -> (Option<i32>, String) {
    let directory = TestDirectory::create();
    let manifest = project(&directory, files);
    let output = run([
        OsStr::new("check"),
        OsStr::new("--project"),
        manifest.as_os_str(),
    ]);
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// 文件名决定稳定源码顺序；两种顺序都须得到同一输出。
fn assert_output(first: &str, second: &str, expected: &str) {
    for names in [["a.ko", "b.ko"], ["z.ko", "b.ko"]] {
        let directory = TestDirectory::create();
        let manifest = project(
            &directory,
            &[(names[0], first), (names[1], second), ("main.ko", MAIN)],
        );
        let executable = directory.join("program");
        let built = run([
            OsStr::new("build"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("app.main"),
            OsStr::new("-o"),
            executable.as_os_str(),
        ]);
        assert!(built.status.success(), "{names:?}: {built:?}");
        let output = Command::new(&executable).output().unwrap();
        assert!(output.status.success(), "{names:?}: {output:?}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected,
            "{names:?}"
        );
        assert!(output.stderr.is_empty(), "{names:?}: {output:?}");
    }
}

#[test]
fn same_named_private_declarations_keep_their_own_identity() {
    assert_output(FIRST, SECOND, OUTPUT);
}

/// 经接口默认体、泛型上界、Map 键、lambda、容器和泛型 enum 间接到达的声明也须属于本文件。
#[test]
fn indirectly_reached_private_declarations_keep_their_own_identity() {
    let file = |run: &str, tag: &str, ty: &str, value: &str| {
        format!(
            r#"package app
private interface Named {{ fun id(): String
    fun hello(): String = "{tag} hi ${{id()}}" }}
private class Res(val v: {ty}) : Named {{
    override fun id(): String = "{tag}:${{v}}"
    deinit() {{ println("{tag} drop ${{v}}") }}
}}
private class Wrap(val inner: Res) {{ deinit() {{ println("{tag} wrap drop") }} }}
private value class Key(val k: {ty})
private enum class Slot<T> {{ Empty, Full(v: T) }}
private object Reg {{ const val TAG: String = "{tag}-tag" }}
private fun <T: Named> greet(n: T): String = n.hello()
private fun describe(s: Slot<Res>): String = when (s) {{ is Slot.Empty -> "{tag} empty"
is Slot.Full -> "{tag} full ${{s.v.id()}}" }}
fun {run}(): Unit {{
    println(greet(Res({value})))
    val w = Wrap(Res({value}))
    var m = mutableMapOf<Key, Int>()
    m.put(Key({value}), 5)
    println("${{Key({value}) in m}} ${{app.Reg.TAG}}")
    val full: Slot<Res> = Slot.Full(Res({value}))
    println(describe(full))
    val f: (Res) -> Unit = {{ r -> println("{tag} lambda ${{r.id()}}") }}
    f(Res({value}))
    var list = mutableListOf<Res>()
    list.add(Res({value}))
}}
"#
        )
    };
    let output = |tag: &str, value: &str| {
        format!(
            "{tag} drop {value}\n{tag} hi {tag}:{value}\ntrue {tag}-tag\n{tag} full {tag}:{value}\n\
             {tag} lambda {tag}:{value}\n{tag} drop {value}\n{tag} drop {value}\n{tag} drop {value}\n\
             {tag} wrap drop\n{tag} drop {value}\n"
        )
    };
    assert_output(
        &file("runFirst", "A", "Int", "11"),
        &file("runSecond", "B", "String", "\"bee\""),
        &(output("A", "11") + &output("B", "bee")),
    );
}

/// 只放宽互不可见的声明：与可见同名声明仍冲突，第三个文件仍看不见它们。
#[test]
fn private_names_still_conflict_with_visible_ones_and_stay_hidden() {
    for visibility in ["", "public ", "internal "] {
        let visible = format!("package app\n{visibility}class R(val a: Int)\n");
        let (code, stderr) = check(&[
            ("a.ko", "package app\nprivate class R(val a: Int)\n"),
            ("b.ko", &visible),
        ]);
        assert_eq!(code, Some(1), "{visibility}: {stderr}");
        assert_eq!(stderr.matches("error[L0147]").count(), 1, "{stderr}");

        let visible = format!("package app\n{visibility}fun f(a: Int): Unit {{}}\n");
        let (code, stderr) = check(&[
            ("a.ko", "package app\nprivate fun f(a: Int): Unit {}\n"),
            ("b.ko", &visible),
        ]);
        assert_eq!(code, Some(1), "{visibility}: {stderr}");
        assert_eq!(stderr.matches("error[L0097]").count(), 1, "{stderr}");
    }
    // 类型、值与 object 适用同一规则；文件顺序不改变结论。
    for declaration in [
        "value class R(val a: Int)",
        "enum class R { One }",
        "interface R { fun f(): Int }",
        "object R { fun f(): Int = 1 }",
        "const val R: Int = 1",
    ] {
        let private = format!("package app\nprivate {declaration}\n");
        let visible = format!("package app\ninternal {declaration}\n");
        let (code, stderr) = check(&[("a.ko", &private), ("b.ko", &private)]);
        assert_eq!(code, Some(0), "{declaration}: {stderr}");
        for files in [[&private, &visible], [&visible, &private]] {
            let (code, stderr) = check(&[("a.ko", files[0]), ("b.ko", files[1])]);
            assert_eq!(code, Some(1), "{declaration}: {stderr}");
            assert!(stderr.contains("error[L0147]"), "{declaration}: {stderr}");
        }
    }
    let hidden = "package app\nprivate class R(val a: Int)\nprivate fun f(): Unit {}\n";
    let (code, stderr) = check(&[
        ("a.ko", hidden),
        ("b.ko", hidden),
        (
            "c.ko",
            "package app\nfun g(): Unit { app.f()\n    val r = app.R(1) }\n",
        ),
    ]);
    assert_eq!(code, Some(1), "{stderr}");
    assert_eq!(stderr.matches("error[L0149]").count(), 2, "{stderr}");
}
