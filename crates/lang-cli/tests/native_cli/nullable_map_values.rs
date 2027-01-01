use super::assert_both_native_entries;

#[test]
fn nullable_map_with_value_keeps_checked_failure_distinct_from_missing() {
    assert_both_native_entries(
        r#"
fun visit(table: Map<Int, Int?>, key: Int): Unit {
    if (table.withValue(key, { item ->
        if (item == null) { println("null") }
        else if (item == 42) { println("42") }
        else { error("incorrect value") }
    })) { println("found") } else { println("missing") }
}
fun main(): Unit {
    var plain = mutableMapOf<Int, Int>()
    plain.put(0, 42)
    val lookedUp = plain[0]
    if (lookedUp != 42) { error("plain query") }

    var table = mutableMapOf<Int, Int?>()
    table.put(0, 2147483647.checkedPlus(1))
    table.put(1, 40.checkedPlus(2))
    table.put(2, null)
    if (!table.withValue(2, { item ->
        if (item != null) { error("null literal") }
        println("null literal")
    })) {
        error("null literal key")
    }
    table.put(2, 42)
    val source = table.consume()
    visit(source, -1)
    visit(source, 0)
    visit(source, 1)
    visit(source, 2)
}
"#,
        b"null literal\nmissing\nnull\nfound\n42\nfound\n42\nfound\n",
    );
}

#[test]
fn nullable_map_with_value_keeps_float_payloads_and_occupancy_independent() {
    assert_both_native_entries(
        r#"
fun main(): Unit {
    var plain = mutableMapOf<Int, Double>()
    plain.put(4, -0.0)
    val query = plain[4]
    if (query != 0.0 || plain[7] != null) { error("plain Double query") }

    var table = mutableMapOf<Int, Double?>()
    table.put(0, null)
    table.put(1, -0.0)
    val zero = 0.0
    table.put(2, zero / zero)
    if (table.withValue(-1, { item -> error("called for missing key") })) { error("missing key") }
    if (!table.withValue(0, { item ->
        if (item != null) { error("null payload") }
        println("null")
    })) {
        error("present null key")
    }
    if (!table.withValue(1, { item ->
        if (item == null) { error("negative zero absent") }
        if (item != 0.0 || !(1.0 / item < 0.0)) { error("negative zero lost") }
        println("negative zero")
    })) { error("negative zero key") }
    if (!table.withValue(2, { item ->
        if (item == null) { error("NaN absent") }
        if (item == item) { error("NaN lost") }
        println("NaN")
    })) { error("NaN key") }
}
"#,
        b"null\nnegative zero\nNaN\n",
    );
}

#[test]
fn map_tuple_string_presence_keeps_both_literal_null_polarities_in_both_entries() {
    assert_both_native_entries(
        r#"
fun main(): Unit {
    var table = mutableMapOf<Int, String?>()
    table.put(0, null)
    table.put(1, "present".clone())
    val frozen = table.consume()
    for ((key, value) in frozen) {
        if (value == null) { println("eq null") } else { println("eq present") }
        if (null != value) { println("ne present") } else { println("ne null") }
    }
    println("done")
}
"#,
        b"eq null\nne null\neq present\nne present\ndone\n",
    );
}

#[test]
fn map_tuple_string_presence_continue_advances_past_only_null_values() {
    assert_both_native_entries(
        r#"
fun main(): Unit {
    var table = mutableMapOf<Int, String?>()
    table.put(0, null)
    table.put(1, "one".clone())
    table.put(2, null)
    table.put(3, "three".clone())
    val frozen = table.consume()
    for ((key, value) in frozen) {
        if (value == null) { continue }
        println("keep:${key}")
    }
    println("done")
}
"#,
        b"keep:1\nkeep:3\ndone\n",
    );
}

#[test]
fn map_tuple_string_presence_short_circuits_before_break_in_both_entries() {
    assert_both_native_entries(
        r#"
fun stop(key: Int): Boolean {
    println("gate:${key}")
    return key == 3
}

fun main(): Unit {
    var table = mutableMapOf<Int, String?>()
    table.put(0, null)
    table.put(1, "one".clone())
    table.put(2, null)
    table.put(3, "three".clone())
    table.put(4, "unreached".clone())
    val frozen = table.consume()
    for ((key, value) in frozen) {
        if (null != value && stop(key)) { break }
        println("visit:${key}")
    }
    println("${frozen.size}")
}
"#,
        b"visit:0\ngate:1\nvisit:1\nvisit:2\ngate:3\n5\n",
    );
}

#[test]
fn nullable_string_map_slots_keep_occupancy_and_key_order_across_growth_and_freeze() {
    assert_both_native_entries(
        r#"
fun main(): Unit {
    var table = mutableMapOf<Int, String?>()
    table.put(0, "old".clone())
    table.put(1, null)
    table.put(2, "two".clone())
    var i = 3
    while (i < 20) {
        table.put(i, null)
        i = i + 1
    }
    table.put(0, null)
    table.put(1, "one".clone())
    table.put(2, "new-two".clone())
    if (!table.contains(0) || table.contains(20) || table.size != 20) {
        error("occupancy")
    }
    val frozen = table.consume()
    for ((k, v) in frozen) {
        if (k < 3) {
            println("${k}")
        }
    }
}
"#,
        b"0\n1\n2\n",
    );
}

#[test]
fn map_tuple_string_presence_when_continue_preserves_exact_iteration_edge() {
    assert_both_native_entries(
        r#"
fun main(): Unit {
    var table = mutableMapOf<Int, String?>()
    table.put(0, null)
    table.put(1, "one".clone())
    table.put(2, null)
    table.put(3, "three".clone())
    val frozen = table.consume()
    for ((key, value) in frozen) {
        if (key != 99) {
            when {
                value == null -> { continue }
                else -> println("${key}")
            }
        }
        println("tail")
    }
    println("${frozen.size}")
}
"#,
        b"1\ntail\n3\ntail\n4\n",
    );
}

#[test]
fn map_tuple_string_presence_inner_while_break_preserves_outer_provider() {
    assert_both_native_entries(
        r#"
fun main(): Unit {
    var table = mutableMapOf<Int, String?>()
    table.put(0, null)
    table.put(1, "one".clone())
    table.put(2, null)
    table.put(3, "three".clone())
    val frozen = table.consume()
    for ((key, value) in frozen) {
        println("visit:${key}")
        val budget = 1
        while (value != null && budget > 0) {
            println("hit:${key}")
            break
        }
        println("tail:${key}")
    }
    println("size:${frozen.size}")
}
"#,
        b"visit:0\ntail:0\nvisit:1\nhit:1\ntail:1\nvisit:2\ntail:2\nvisit:3\nhit:3\ntail:3\nsize:4\n",
    );
}

#[test]
fn map_tuple_string_presence_inner_while_continue_preserves_outer_provider() {
    assert_both_native_entries(
        r#"
fun main(): Unit {
    var table = mutableMapOf<Int, String?>()
    table.put(0, null)
    table.put(1, "one".clone())
    table.put(2, null)
    table.put(3, "three".clone())
    val frozen = table.consume()
    for ((key, value) in frozen) {
        println("visit:${key}")
        var budget = 2
        while (value != null && budget > 0) {
            println("hit:${key}")
            budget = budget - 1
            if (budget > 0) { continue }
            println("inner-tail:${key}")
        }
        println("tail:${key}")
    }
    println("size:${frozen.size}")
}
"#,
        b"visit:0\ntail:0\nvisit:1\nhit:1\nhit:1\ninner-tail:1\ntail:1\nvisit:2\ntail:2\nvisit:3\nhit:3\nhit:3\ninner-tail:3\ntail:3\nsize:4\n",
    );
}

// Guide 12 promises a flattened nullable result for remove, unlike nullable
// get/indexing. Keep this diagnostic opt-in while actual lowering is unknown.
// The existing nullable-remove UnsupportedNode tests remain unmodified.
#[test]
#[ignore = "probe current ordinary nullable Map value remove on both public entries"]
fn nullable_map_owned_resource_remove_flattened_dual_entry_probe() {
    use super::{TestDirectory, bounded_iteration_run, run};
    use std::{ffi::OsStr, fs};

    const SOURCE: &str = r#"
class Token(val n: Int) {
    deinit() { println("drop ${this.n}") }
}
fun show(own item: Token?): Unit {
    if (item == null) { println("none") }
    else { println("value ${item.n}") }
}
fun inspect(inout m: MutableMap<Int, Token?>): Unit {
    val miss: Token? = m.remove(9)
    show(miss)
    println("missing ${m.size}")

    val nullSlot: Token? = m.remove(1)
    show(nullSlot)
    println("null-slot ${m.size}")

    val found: Token? = m.remove(2)
    show(found)
    println("found ${m.size}")
}
fun main(): Unit {
    var m = mutableMapOf<Int, Token?>()
    m.put(1, null)
    val item: Token? = Token(7)
    m.put(2, item)
    inspect(&m)
}
"#;
    const EXPECTED: &[u8] = b"none\nmissing 2\nnone\nnull-slot 1\nvalue 7\ndrop 7\nfound 0\n";

    let directory = TestDirectory::create();
    fs::create_dir(directory.join("src")).unwrap();
    let source = directory.join("src/main.ko");
    fs::write(&source, SOURCE).unwrap();
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        r#"schema = "koven.project"
version = 1
[project]
language-version = "1"
name = "nullable-remove-probe"
source-roots = ["src"]
"#,
    )
    .unwrap();
    let entries = ["single", "project"];
    let checks = [
        run([OsStr::new("check"), source.as_os_str()]),
        run([
            OsStr::new("check"),
            OsStr::new("--project"),
            manifest.as_os_str(),
        ]),
    ];
    // Observe both entries, even if one fails; never claim lowering when
    // the corresponding complete frontend check rejected the source.
    for (label, checked) in entries.iter().zip(&checks) {
        println!("nullable-remove {label}: check {checked:?}");
    }
    let mut failures = Vec::new();
    for (label, checked) in entries.iter().zip(&checks) {
        if checked.status.code() != Some(0) {
            failures.push(format!("{label}: frontend {checked:?}"));
            continue;
        }
        let exe = directory.join(label);
        let built = if *label == "single" {
            run([
                OsStr::new("build"),
                source.as_os_str(),
                OsStr::new("-o"),
                exe.as_os_str(),
            ])
        } else {
            run([
                OsStr::new("build"),
                OsStr::new("--project"),
                manifest.as_os_str(),
                OsStr::new("--entry"),
                OsStr::new("main"),
                OsStr::new("-o"),
                exe.as_os_str(),
            ])
        };
        println!("nullable-remove {label}: build {built:?}");
        if built.status.code() != Some(0) || !built.stdout.is_empty() || !built.stderr.is_empty() {
            failures.push(format!("{label}: build {built:?}"));
            continue;
        }
        let launched = bounded_iteration_run::run(&exe);
        println!("nullable-remove {label}: native {launched:?}");
        if launched.status.code() != Some(0)
            || launched.stdout != EXPECTED
            || !launched.stderr.is_empty()
        {
            failures.push(format!("{label}: native {launched:?}"));
        }
    }
    // Exactly one deinit of the actual removed Token, after observation,
    // before the caller's next size read; neither empty case may drop it.
    assert!(failures.is_empty(), "nullable-remove {failures:#?}");
}

#[test]
#[ignore = "Guide 12 bounded nullable class remove owned-root mirror; pending actual acceptance"]
fn nullable_map_owned_resource_remove_keeps_owned_root_and_residue() {
    assert_both_native_entries(
        r#"class Token(val n: Int) { deinit() { println("drop ${this.n}") } }
fun show(own item: Token?): Unit {
    if (item == null) { println("none") }
    else { println("value ${item.n}") }
}
fun main(): Unit {
    var m = mutableMapOf<Int, Token?>()
    m.put(1, null)
    val first: Token? = Token(7)
    m.put(2, first)
    val residue: Token? = Token(8)
    m.put(3, residue)
    val miss: Token? = m.remove(9)
    show(miss)
    println("missing ${m.size}")
    val empty: Token? = m.remove(1)
    show(empty)
    println("null-slot ${m.size}")
    val present: Token? = m.remove(2)
    show(present)
    println("found ${m.size}")
    val again: Token? = m.remove(2)
    show(again)
    println("again ${m.size}")
    println("done")
}
"#,
        b"none\nmissing 3\nnone\nnull-slot 2\nvalue 7\ndrop 7\nfound 1\nnone\nagain 1\ndone\ndrop 8\n",
    );
}
