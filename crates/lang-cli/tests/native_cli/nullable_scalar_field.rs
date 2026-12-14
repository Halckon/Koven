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
