//! SPEC-0321：原 p38 的单文件公开 build/run 正例。

use super::{Command, OsStr, TestDirectory, assert_both_native_entries, fs, run};

#[path = "../support/mutable_list_delivery.rs"]
mod support;
use support::{BuildRunCase, P38_SOURCE, assert_success, remaining_temporaries};

#[test]
fn single_p38_string_add_then_for_builds_and_runs() {
    let directory = TestDirectory::create();
    let source = directory.join("p38_list_of_strings.ko");
    let executable = directory.join("list-of-strings");
    fs::write(&source, P38_SOURCE.as_bytes()).expect("write original p38 fixture bytes");
    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        executable.as_os_str(),
    ]);
    let executed = run([OsStr::new("run"), source.as_os_str()]);
    let executable_exists = executable.is_file();
    let artifact = (built.status.success() && executable_exists).then(|| {
        Command::new(&executable)
            .output()
            .expect("ordinary built artifact starts")
    });
    assert_success(BuildRunCase {
        context: "p38 single",
        built,
        executed,
        artifact,
        executable_exists,
        source_unchanged: fs::read(&source).expect("read original p38 source")
            == P38_SOURCE.as_bytes(),
        remaining_temporaries: remaining_temporaries(&directory.0),
    });
}

#[test]
fn generic_mutable_list_field_layout_preserves_lengths() {
    assert_both_native_entries(
        r#"
class Stack<T>(var items: MutableList<T>)
fun main(): Unit {
    val empty = Stack<Int>(mutableListOf<Int>())
    val populated = Stack<String>(mutableListOf("one", "two"))
    if (empty.items.size != 0) { error("empty storage") }
    if (populated.items.size != 2) { error("populated storage") }
    println("generic list fields")
}
"#,
        b"generic list fields\n",
    );
}

#[test]
fn generic_mutable_list_field_append_writes_back() {
    assert_both_native_entries(
        include_str!("../../../../conformance/probes/p40_nested_generic_class.ko"),
        b"stack\n",
    );
    assert_both_native_entries(
        r#"
class Stack<T>(var items: MutableList<T>) {
    inout fun push(own value: T): Unit { items.add(value) }
    inout fun pushExplicit(own value: T): Unit { (this.items).add(value) }
}

fun main(): Unit {
    var stack = Stack<String>(mutableListOf<String>())
    stack.push("one")
    stack.pushExplicit("two")
    stack.push("three")
    stack.pushExplicit("four")
    stack.push("five" + "!")
    if (stack.items.size != 5) { error("field length") }
    println("outside")
}
"#,
        b"outside\n",
    );
}

#[test]
fn mutable_list_field_append_activates_after_its_argument() {
    assert_both_native_entries(
        r#"
class Counter(var items: MutableList<Int>) {
    inout fun record(skip: Boolean): Unit {
        (this.items).add(if (skip) { return } else { this.items.size })
    }
}

fun main(): Unit {
    var counter = Counter(mutableListOf(7))
    counter.record(true)
    if (counter.items.size != 1) { error("early return changed field") }
    counter.record(false)
    if (counter.items.size != 2) { error("record did not grow field") }
    if (counter.items[1] != 1) { error("argument read wrong field") }
    println("activation")
}
"#,
        b"activation\n",
    );
}
