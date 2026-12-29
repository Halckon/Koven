//! SPEC-0946：普通类的可空 Copyable 标量字段沿 ADR-0033 内联可空布局原生构建运行。
use super::*;

/// 与 `koven.io.DirectoryEntry` 同形（owned 名称、枚举 kind、`size: Long?`），并覆盖
/// 构造传值/传 null、字段读取、判空收窄、函数参数与返回值、多种标量宽度及 `var` 字段重新赋值。
const PROGRAM: &str = r#"enum class EntryKind { File, Directory }
class Entry(val name: String, val kind: EntryKind, val size: Long?)
class Flags(val count: Int?, val ready: Boolean?, val ratio: Double?, val mark: Char?)
class Counter(var hits: Int?)

fun sizeOf(entry: Entry): Long? = entry.size
fun describe(entry: Entry): String {
    val size = entry.size
    if (size == null) { return entry.name + ":none" }
    return entry.name + ":" + size.toString()
}
fun make(own name: String, size: Long?): Entry = Entry(name, EntryKind.File, size)
fun total(size: Long?, extra: Long): Long {
    if (size != null) { return size + extra }
    return extra
}

fun main(): Unit {
    val file = Entry("a.txt", EntryKind.File, 7L)
    val dir = Entry("docs", EntryKind.Directory, null)
    if (file.size != null) { println("has") }
    if (dir.size == null) { println("absent") }
    println(describe(file))
    println(describe(dir))
    println(describe(make("b.bin", 42L)))
    println(describe(make("c.tmp", null)))
    println(total(sizeOf(file), 1L).toString())
    println(total(sizeOf(dir), 1L).toString())
    when (dir.kind) {
        EntryKind.File -> println("file")
        EntryKind.Directory -> println("directory")
    }
    val flags = Flags(3, true, null, 'k')
    val count = flags.count
    if (count != null && count + 1 == 4) { println("count") }
    if (flags.ready == true) { println("ready") }
    if (flags.ratio == null) { println("no ratio") }
    if (flags.mark == 'k') { println("mark") }
    val counter = Counter(null)
    if (counter.hits == null) { println("no hits") }
    counter.hits = 5
    val hits = counter.hits
    if (hits != null) { println(hits.toString()) }
    counter.hits = null
    if (counter.hits == null) { println("cleared") }
}
"#;

const EXPECTED: &[u8] = b"has\nabsent\na.txt:7\ndocs:none\nb.bin:42\nc.tmp:none\n8\n1\ndirectory\n\
count\nready\nno ratio\nmark\nno hits\n5\ncleared\n";

#[test]
fn nullable_scalar_class_fields_build_and_run_in_single_file_and_package_project() {
    let directory = TestDirectory::create();
    let source = directory.join("entry.ko");
    fs::write(&source, PROGRAM).expect("source write");
    let single = directory.join("single");
    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        single.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(0), "single: {built:?}");
    let launched = bounded_iteration_run::run(&single);
    assert_eq!(launched.status.code(), Some(0), "single: {launched:?}");
    assert_eq!(launched.stdout, EXPECTED, "single: {launched:?}");

    let root = directory.join("project");
    fs::create_dir_all(root.join("src/app")).expect("project source root");
    fs::write(
        root.join("src/app/Main.ko"),
        format!("package app\n{PROGRAM}"),
    )
    .expect("project source write");
    let manifest = root.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"nullable-field\"\nsource-roots = [\"src\"]\n",
    )
    .expect("project manifest write");
    let packaged = directory.join("packaged");
    let built = run([
        OsStr::new("build"),
        OsStr::new("--project"),
        manifest.as_os_str(),
        OsStr::new("--entry"),
        OsStr::new("app.main"),
        OsStr::new("-o"),
        packaged.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(0), "project: {built:?}");
    let launched = bounded_iteration_run::run(&packaged);
    assert_eq!(launched.status.code(), Some(0), "project: {launched:?}");
    assert_eq!(launched.stdout, EXPECTED, "project: {launched:?}");
}

const ELVIS_AND_BANG_PROGRAM: &str = r#"class Score(val v: Int?) {
    fun withThis(): Int = this.v ?: 0
    fun bare(): Int = v ?: -7
    fun bareBang(): Int = v!!
}
fun <U> logIdentity(own x: U): U {
    println("gen-rhs")
    return x
}
class GScore<T : Copyable>(val v: T?) {
    fun getOr(fallback: T): T = this.v ?: fallback
    fun getOrVia(own fallback: T): T = this.v ?: logIdentity(fallback)
}
value class VDouble(val d: Double?)

fun bump(x: Int): Int {
    println("rhs")
    return x + 1
}

fun makeScore(x: Int?): Score = Score(x)

fun main(): Unit {
    val a = Score(null)
    val b = Score(8)
    val r1 = b.v ?: bump(10)
    val r2 = a.v ?: bump(10)
    val r3 = b.v!!
    val r4 = a.withThis()
    val r5 = b.withThis()
    val r6 = a.bare()
    val r7 = b.bareBang()
    val g1 = GScore<Int>(null)
    val g2 = GScore<Int>(42)
    val r8 = g1.getOr(99)
    val r9 = g2.getOr(99)
    val vd = VDouble(null)
    val r10 = vd.d ?: 2.5
    val r11 = makeScore(null).v ?: -3
    val r12 = makeScore(12).v ?: -3
    val r13 = g2.getOrVia(77)
    val r14 = g1.getOrVia(77)
    if (r1 == 8 && r2 == 11 && r3 == 8 && r4 == 0 && r5 == 8 && r6 == -7
        && r7 == 8 && r8 == 99 && r9 == 42 && r10 == 2.5 && r11 == -3 && r12 == 12
        && r13 == 42 && r14 == 77) {
        println("field-elvis-bang-ok")
    }
}
"#;

#[test]
fn nullable_scalar_field_elvis_and_non_null_assertion_run_in_single_and_project() {
    let directory = TestDirectory::create();
    let source = directory.join("elvis_bang.ko");
    fs::write(&source, ELVIS_AND_BANG_PROGRAM).expect("source write");
    let single = directory.join("single");
    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        single.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(0), "single: {built:?}");
    let launched = bounded_iteration_run::run(&single);
    assert_eq!(launched.status.code(), Some(0), "single: {launched:?}");
    assert_eq!(
        launched.stdout, b"rhs\ngen-rhs\nfield-elvis-bang-ok\n",
        "single: {launched:?}"
    );

    let root = directory.join("project");
    fs::create_dir_all(root.join("src/app")).expect("project source root");
    fs::write(
        root.join("src/app/Main.ko"),
        format!("package app\n{ELVIS_AND_BANG_PROGRAM}"),
    )
    .expect("project source write");
    let manifest = root.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"nullable-field-elvis\"\nsource-roots = [\"src\"]\n",
    )
    .expect("project manifest write");
    let packaged = directory.join("packaged");
    let built = run([
        OsStr::new("build"),
        OsStr::new("--project"),
        manifest.as_os_str(),
        OsStr::new("--entry"),
        OsStr::new("app.main"),
        OsStr::new("-o"),
        packaged.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(0), "project: {built:?}");
    let launched = bounded_iteration_run::run(&packaged);
    assert_eq!(launched.status.code(), Some(0), "project: {launched:?}");
    assert_eq!(
        launched.stdout, b"rhs\ngen-rhs\nfield-elvis-bang-ok\n",
        "project: {launched:?}"
    );
}

#[test]
fn nullable_scalar_field_non_null_assertion_aborts_on_null() {
    let directory = TestDirectory::create();
    let source = directory.join("abort.ko");
    fs::write(
        &source,
        "class Score(val v: Int?)\nfun main(): Unit {\n    val a = Score(null)\n    val x = a.v!!\n    println(\"${x}\")\n}\n",
    )
    .expect("source write");
    let binary = directory.join("abort_bin");
    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        binary.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(0), "build: {built:?}");
    let launched = bounded_iteration_run::run(&binary);
    assert_ne!(launched.status.code(), Some(0), "must abort: {launched:?}");
    let stderr = String::from_utf8_lossy(&launched.stderr);
    assert!(
        stderr.contains("abort: null assertion failed"),
        "expected null assertion abort on stderr, got: {stderr}"
    );
}
