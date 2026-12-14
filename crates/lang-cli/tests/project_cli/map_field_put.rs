//! A projected Map receiver writes through the field instead of moving out the Map owner.
use super::{OsStr, Output, TestProject, run};

fn run_both(types: &str, main: &str) -> [Output; 2] {
    let project = TestProject::create("map-field-put");
    let manifest = project.manifest(&["src"]);
    project.write("single.ko", &format!("{types}\n{main}"));
    project.write("src/app/Model.ko", &format!("package app\n{types}"));
    project.write("src/app/Main.ko", &format!("package app\n{main}"));
    [
        run([OsStr::new("run"), project.join("single.ko").as_os_str()]),
        run([
            OsStr::new("run"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("app.main"),
        ]),
    ]
}

const RESOURCE_TABLE: &str = r#"
class Mark(val id: Int) {
    deinit() { println("drop=${this.id}") }
}
class Table(var slots: MutableMap<Int, Mark>)
"#;

#[test]
fn projected_map_put_preserves_the_updated_field_across_growth_and_replacement() {
    let mut main =
        String::from("fun main(): Unit {\n    val table = Table(mutableMapOf<Int, Mark>())\n");
    for n in 0..20 {
        use std::fmt::Write;
        writeln!(main, "    table.slots.put({n}, Mark({n}))").unwrap();
    }
    main.push_str(
        r#"
    println("replace")
    table.slots.put(3, Mark(100))
    println("after-replace")
}
"#,
    );
    for result in run_both(RESOURCE_TABLE, &main) {
        assert_eq!(result.status.code(), Some(0), "{result:?}");
        assert!(result.stderr.is_empty(), "{result:?}");
        let stdout = std::str::from_utf8(&result.stdout).unwrap();
        let cleanup = stdout
            .strip_prefix("replace\ndrop=3\nafter-replace\n")
            .unwrap();
        let mut dropped: Vec<i32> = cleanup
            .lines()
            .map(|line| line.strip_prefix("drop=").unwrap().parse().unwrap())
            .collect();
        dropped.sort_unstable();
        let expected: Vec<i32> = (0..20).filter(|&id| id != 3).chain([100]).collect();
        assert_eq!(dropped, expected, "{stdout}");
    }
}

#[test]
fn projected_map_put_does_not_activate_when_an_argument_returns() {
    const MAIN: &str = r#"
fun key(): Int { println("key"); return 1 }
fun main(): Unit {
    val table = Table(mutableMapOf<Int, Mark>())
    table.slots.put(0, Mark(10))
    table.slots.put(key(), return)
    println("unreachable")
}
"#;
    for result in run_both(RESOURCE_TABLE, MAIN) {
        assert_eq!(result.status.code(), Some(0), "{result:?}");
        assert_eq!(result.stdout, b"key\ndrop=10\n");
        assert!(result.stderr.is_empty(), "{result:?}");
    }
}

#[test]
fn projected_map_put_requires_a_disjoint_root_while_an_entry_is_borrowed() {
    const TYPES: &str = "class Item(val n: Int)\nclass Table(var slots: MutableMap<Int, Item>)";
    const MAIN: &str = r#"
fun main(): Unit {
    var initial = mutableMapOf<Int, Item>()
    initial.put(1, Item(7))
    val left = Table(initial)
    val right = Table(mutableMapOf<Int, Item>())
    borrow val entry = left.slots.requireValue(1)
    right.slots.put(1, Item(8))
    val n: Int = entry.n
    println("value=${n}")
}
"#;
    for result in run_both(TYPES, MAIN) {
        assert_eq!(result.status.code(), Some(0), "{result:?}");
        assert_eq!(result.stdout, b"value=7\n");
        assert!(result.stderr.is_empty(), "{result:?}");
    }
    let wrong_root = MAIN.replace("right.slots.put", "left.slots.put");
    for result in run_both(TYPES, &wrong_root) {
        assert_eq!(result.status.code(), Some(1), "{result:?}");
        assert!(result.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&result.stderr).contains("L0135"),
            "{result:?}"
        );
    }
}

#[test]
fn terminal_map_if_releases_the_caller_only_after_the_last_read() {
    assert_terminal_map_release("if (first) source.requireValue(a) else source.requireValue(b)");
}

#[test]
fn terminal_map_when_false_first_reads_and_releases_only_the_selected_entry() {
    assert_terminal_map_release(
        "when (first) { false -> source.requireValue(b); true -> source.requireValue(a) }",
    );
}

fn assert_terminal_map_release(selection: &str) {
    const LOOKUP: &str = r#"class Row(val n: Int) { deinit() { println("drop=${this.n}") } }
fun lookup(borrow source: MutableMap<Int, Row>, a: Int, b: Int, first: Boolean): borrow Row from source {
    return SELECTION
}
"#;
    const CALLER: &str = r#"fun main(): Unit {
    var source = mutableMapOf<Int, Row>()
    source.put(2, Row(20))
    borrow val row = lookup(source, 1, 2, false)
    println("old=${row.n}")
    source.put(2, Row(30))
    borrow val changed = lookup(source, 2, 1, true)
    println("new=${changed.n}")
}
"#;
    let lookup = LOOKUP.replace("SELECTION", selection);
    // Only key 2 exists: a speculative lookup on the other arm would trap.
    for result in run_both(&lookup, CALLER) {
        assert!(result.status.success(), "{result:?}");
        assert_eq!(result.stdout, b"old=20\ndrop=20\nnew=30\ndrop=30\n");
        assert!(result.stderr.is_empty(), "{result:?}");
    }
    let conflict = CALLER.replace(
        "    source.put(2, Row(30))",
        "    source.put(2, Row(30))\n    println(\"late=${row.n}\")",
    );
    for result in run_both(&lookup, &conflict) {
        let messages = String::from_utf8_lossy(&result.stderr);
        assert!(
            !result.status.success()
                && messages.matches("error[").count() == 1
                && messages.contains("error[L0135]"),
            "{result:?}"
        );
    }
}

#[test]
fn terminal_map_short_key_dispatches_once_on_the_selected_arm_then_releases_at_last_read() {
    const MODEL: &str = r#"class Row(val n: Int) { deinit() { println("drop=${this.n}") } }
fun selected(): Int { println("key"); return 2 }
fun unusedKey(): Int { println("unselected"); return 1 }
fun choose(borrow source: MutableMap<Int, Row>, flag: Boolean): borrow Row from source {
    return when (flag) { false -> source.requireValue(selected()); true -> source.requireValue(unusedKey()) }
}
fun after(borrow source: MutableMap<Int, Row>, flag: Boolean): borrow Row from source {
    return if (flag) source.requireValue(2) else source.requireValue(unusedKey())
}
"#;
    const CALLER: &str = r#"fun main(): Unit {
    var source = mutableMapOf<Int, Row>()
    source.put(2, Row(20))
    borrow val row = choose(source, false)
    println("old=${row.n}")
    source.put(2, Row(30))
    borrow val changed = after(source, true)
    println("new=${changed.n}")
}
"#;
    for result in run_both(MODEL, CALLER) {
        assert!(result.status.success(), "{result:?}");
        assert_eq!(result.stdout, b"key\nold=20\ndrop=20\nnew=30\ndrop=30\n");
        assert!(result.stderr.is_empty(), "{result:?}");
    }
    let conflict = CALLER.replace(
        "    source.put(2, Row(30))",
        "    source.put(2, Row(30))\n    println(\"late=${row.n}\")",
    );
    for result in run_both(MODEL, &conflict) {
        let messages = String::from_utf8_lossy(&result.stderr);
        assert!(
            !result.status.success()
                && messages.matches("error[").count() == 1
                && messages.contains("error[L0135]"),
            "{result:?}"
        );
    }
}

#[test]
fn terminal_map_wide_keys_preserve_high_bits_and_last_read() {
    const MODEL: &str = r#"class Row(val n: Int)
fun lookup(borrow source: MutableMap<KEY, Row>, a: KEY, b: KEY, first: Boolean): borrow Row from source {
    return when (first) { false -> source.requireValue(b); true -> source.requireValue(a) }
}
"#;
    const CALLER: &str = r#"fun main(): Unit {
    var source = mutableMapOf<KEY, Row>()
    source.put(LOW, Row(10))
    source.put(HIGH, Row(20))
    borrow val low = lookup(source, LOW, HIGH, true)
    println("low=${low.n}")
    borrow val high = lookup(source, LOW, HIGH, false)
    println("high=${high.n}")
    source.put(HIGH, Row(30))
    borrow val changed = lookup(source, LOW, HIGH, false)
    println("new=${changed.n}")
}
"#;
    // Both entries exist and have identical low 32 bits.
    for (key, low, high) in [
        ("Long", "1L", "4294967297L"),
        ("ULong", "1uL", "4294967297uL"),
    ] {
        let model = MODEL.replace("KEY", key);
        let caller = CALLER
            .replace("KEY", key)
            .replace("LOW", low)
            .replace("HIGH", high);
        for result in run_both(&model, &caller) {
            assert!(result.status.success(), "{key}: {result:?}");
            assert_eq!(result.stdout, b"low=10\nhigh=20\nnew=30\n");
            assert!(result.stderr.is_empty(), "{key}: {result:?}");
        }
        let conflict = caller.replace(
            "    borrow val changed",
            "    println(\"late=${high.n}\")\n    borrow val changed",
        );
        for result in run_both(&model, &conflict) {
            let messages = String::from_utf8_lossy(&result.stderr);
            assert!(result.stdout.is_empty());
            assert!(
                !result.status.success()
                    && messages.matches("error[").count() == 1
                    && messages.contains("error[L0135]"),
                "{key}: {result:?}"
            );
        }
    }
}
