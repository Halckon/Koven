//! BR-04: Map `requireValue` 合法借用与同根写入冲突边界验收。
use super::*;

#[test]
fn map_borrow_return_allows_valid_reads_forwarding_and_post_end_writes() {
    let dir = TestProject::create("br04-map-valid");
    let source = dir.join("map_valid.ko");
    dir.write(
        "map_valid.ko",
        r#"fun peekMut(borrow m: MutableMap<String, String>, borrow k: String): borrow String from m =
    m.requireValue(k)
fun peekRo(borrow m: Map<String, String>, borrow k: String): borrow String from m =
    m.requireValue(k)
fun readOnlyCheck(borrow m: Map<String, String>): Unit {
    borrow val ro = peekRo(m, "a")
    println(ro)
}
fun straightLineWriteAfterBorrow(): Unit {
    var m = mutableMapOf<String, String>()
    m.put("a", "hello")
    borrow val v1 = m.requireValue("a")
    println(v1)
    m.put("b", "world")
    borrow val v2 = peekMut(m, "b")
    println(v2)
}
fun blockScopedRemoveAfterBorrow(): Unit {
    var m = mutableMapOf<String, String>()
    m.put("a", "hello")
    block {
        borrow val v3 = m.requireValue("a")
        println(v3)
    }
    val removed = m.remove("a")
    if (removed != null) { println(removed) }
}
fun main(): Unit {
    straightLineWriteAfterBorrow()
    blockScopedRemoveAfterBorrow()
}
"#,
    );
    let check = run([OsStr::new("check"), source.as_os_str()]);
    assert!(check.status.success(), "{check:?}");
    let executed = run([OsStr::new("run"), source.as_os_str()]);
    assert!(executed.status.success(), "{executed:?}");
    assert_eq!(
        executed.stdout, b"hello\nworld\nhello\nhello\n",
        "{executed:?}"
    );
    assert!(executed.stderr.is_empty(), "{executed:?}");
}

#[test]
fn map_borrow_return_rejects_same_root_writes_owned_escape_and_unproven_continuation() {
    let cases = [
        (
            "put-while-live",
            r#"fun main(): Unit {
    var m = mutableMapOf<String, String>()
    m.put("a", "hello")
    borrow val v = m.requireValue("a")
    m.put("b", "world")
    println(v)
}
"#,
            "error[L0135]",
        ),
        (
            "index-assign-while-live",
            r#"fun main(): Unit {
    var m = mutableMapOf<String, String>()
    m.put("a", "hello")
    borrow val v = m.requireValue("a")
    m["b"] = "world"
    println(v)
}
"#,
            "error[L0135]",
        ),
        (
            "remove-while-live",
            r#"fun main(): Unit {
    var m = mutableMapOf<String, String>()
    m.put("a", "hello")
    borrow val v = m.requireValue("a")
    m.remove("a")
    println(v)
}
"#,
            "error[L0135]",
        ),
        (
            "wrapper-put-while-live",
            r#"fun peek(borrow m: MutableMap<String, String>, borrow k: String): borrow String from m =
    m.requireValue(k)
fun main(): Unit {
    var m = mutableMapOf<String, String>()
    m.put("a", "hello")
    borrow val v = peek(m, "a")
    m.put("b", "world")
    println(v)
}
"#,
            "error[L0135]",
        ),
        (
            "consume-direct-field-owner-while-live",
            r#"class Table(val values: MutableMap<String, String>)
fun consumeTable(own table: Table): Unit {}
fun main(): Unit {
    val table = Table(mutableMapOf("key" to "left"))
    val key = "key"
    borrow val item = table.values.requireValue(key)
    consumeTable(table)
    println(item)
}
"#,
            "error[L0135]",
        ),
        (
            "same-call-owned-escape",
            r#"fun main(): Unit {
    var m = mutableMapOf<String, String>()
    m.put("a", "hello")
    m.put("b", m.requireValue("a"))
}
"#,
            "error[L0163]",
        ),
        (
            "direct-two-formal-unproven-continuation",
            r#"fun pair(borrow first: String, borrow second: String): Unit {}
fun main(): Unit {
    var m = mutableMapOf<String, String>()
    m.put("a", "hello")
    pair(m.requireValue("a"), "b")
}
"#,
            "error[L0164]",
        ),
        (
            "direct-borrow-from-exclusive-formal-unproven",
            r#"fun inspect(inout m: MutableMap<String, String>): Unit {
    println(m.requireValue("a"))
}
fun main(): Unit {
    var m = mutableMapOf<String, String>()
    m.put("a", "hello")
    inspect(&m)
}
"#,
            "error[L0164]",
        ),
    ];

    for (label, source_text, expected_code) in cases {
        let dir = TestProject::create(&format!("br04-refusal-{label}"));
        let source = dir.join("case.ko");
        dir.write("case.ko", source_text);
        let output = run([OsStr::new("check"), source.as_os_str()]);
        assert_eq!(output.status.code(), Some(1), "{label}: {output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains(expected_code),
            "{label}: expected {expected_code}, got:\n{stderr}"
        );
    }
}

#[test]
fn map_borrow_return_project_executes_read_only_wrapper_and_keeps_mutation_boundaries() {
    let project = TestProject::create("br04-map-wrapper-project");
    let manifest = project.manifest(&["src"]);
    project.write(
        "src/app/Queries.ko",
        r#"package app

fun lookupReadOnly(borrow m: Map<String, String>, borrow k: String): borrow String from m =
    m.requireValue(k)
fun lookupMutable(borrow m: MutableMap<String, String>, borrow k: String): borrow String from m =
    m.requireValue(k)
fun readOnlyCheck(borrow m: Map<String, String>): Unit {
    borrow val result = lookupReadOnly(m, "a")
    println(result)
}
"#,
    );
    const MAIN: &str = r#"package app

fun main(): Unit {
    var values = mutableMapOf<String, String>()
    values.put("a", "mutable")
    borrow val result = lookupMutable(values, "a")
    println(result)
    values.put("a", "frozen")
    val frozen: Map<String, String> = values.consume()
    readOnlyCheck(frozen)
}
"#;
    const ENTRY: &str = "src/app/Main.ko";
    project.write(ENTRY, MAIN);
    let executed = run([
        OsStr::new("run"),
        OsStr::new("--project"),
        manifest.as_os_str(),
        OsStr::new("--entry"),
        OsStr::new("app.main"),
    ]);
    assert_eq!(executed.status.code(), Some(0), "{executed:?}");
    assert_eq!(executed.stdout, b"mutable\nfrozen\n", "{executed:?}");
    assert!(executed.stderr.is_empty(), "{executed:?}");

    for (source, code) in [
        (
            MAIN.replace(
                "    println(result)\n    values.put(\"a\", \"frozen\")",
                "    values.put(\"a\", \"frozen\")\n    println(result)",
            ),
            "error[L0135]",
        ),
        (
            format!(
                "{}    pair(values.requireValue(\"a\"), \"b\")\n}}\nfun pair(borrow first: String, borrow second: String): Unit {{}}\n",
                MAIN.split_once("    borrow val result =")
                    .expect("mutable borrow in the positive entry")
                    .0,
            ),
            "error[L0164]",
        ),
    ] {
        assert_ne!(source, MAIN);
        project.write(ENTRY, &source);
        let refused = run([
            OsStr::new("check"),
            OsStr::new("--project"),
            manifest.as_os_str(),
        ]);
        assert_eq!(refused.status.code(), Some(1), "{refused:?}");
        assert!(refused.stdout.is_empty(), "{refused:?}");
        let stderr = String::from_utf8_lossy(&refused.stderr);
        assert!(stderr.contains(code), "{code}: {stderr}");
    }
}

#[test]
fn map_borrow_direct_passes_real_slot_to_print_and_cross_source_borrow() {
    const OBSERVER: &str = r#"
fun observe(borrow value: String): Unit { println(value) }
"#;
    const READER: &str = r#"
fun read(borrow m: Map<String, String>, borrow key: String): Unit {
    observe(m.requireValue(key))
}
"#;
    const MAIN: &str = r#"
fun main(): Unit {
    var m = mutableMapOf<String, String>()
    m.put("a", "before")
    println(m.requireValue("a"))
    m.put("a", "after")
    val frozen: Map<String, String> = m.consume()
    read(frozen, "a")
}
"#;
    for project in [false, true] {
        let dir = TestProject::create("br04-direct-slot");
        let result = if project {
            dir.write("src/app/Observe.ko", &format!("package app\n{OBSERVER}"));
            dir.write("src/app/Read.ko", &format!("package app\n{READER}"));
            dir.write("src/app/Main.ko", &format!("package app\n{MAIN}"));
            let manifest = dir.manifest(&["src"]);
            run([
                OsStr::new("run"),
                OsStr::new("--project"),
                manifest.as_os_str(),
                OsStr::new("--entry"),
                OsStr::new("app.main"),
            ])
        } else {
            dir.write("map.ko", &format!("{OBSERVER}{READER}{MAIN}"));
            run([OsStr::new("run"), dir.join("map.ko").as_os_str()])
        };
        assert!(result.status.success(), "project={project}: {result:?}");
        assert_eq!(
            result.stdout, b"before\nafter\n",
            "project={project}: {result:?}"
        );
        assert!(result.stderr.is_empty(), "project={project}: {result:?}");
    }
}

#[test]
#[cfg(unix)]
fn map_borrow_direct_missing_key_aborts_before_dispatch() {
    use std::os::unix::process::ExitStatusExt;

    const OBSERVER: &str = r#"
fun observe(borrow value: String): Unit { error("observer must not run") }
"#;
    const MAIN: &str = r#"
fun main(): Unit {
    var m = mutableMapOf<String, String>()
    m.put("a", "present")
    observe(m.requireValue("missing"))
}
"#;
    for project in [false, true] {
        let dir = TestProject::create("br04-missing-before-dispatch");
        let executable = dir.join("app");
        let (main_path, main_text) = if project {
            ("src/app/Main.ko", format!("package app\n{MAIN}"))
        } else {
            ("map.ko", format!("{OBSERVER}{MAIN}"))
        };
        let source = dir.join(main_path);
        dir.write(main_path, &main_text);
        let build = if project {
            dir.write("src/app/Observe.ko", &format!("package app\n{OBSERVER}"));
            let manifest = dir.manifest(&["src"]);
            project_build(&manifest, "app.main", &executable, None)
        } else {
            run([
                OsStr::new("build"),
                source.as_os_str(),
                OsStr::new("-o"),
                executable.as_os_str(),
            ])
        };
        assert!(build.status.success(), "project={project}: {build:?}");
        let result = Command::new("bash")
            .args([
                "-c",
                "ulimit -c 0 || exit 125; exec \"$1\"",
                "br04-missing-key",
            ])
            .arg(&executable)
            .current_dir(dir.path())
            .output()
            .unwrap();
        assert_eq!(
            result.status.signal(),
            Some(6),
            "project={project}: {result:?}"
        );
        assert!(result.stdout.is_empty(), "project={project}: {result:?}");
        // The source site distinguishes a failed lookup from the observer's own abort.
        let (line, column) = main_text
            .lines()
            .enumerate()
            .find_map(|(line, text)| {
                text.find(r#"m.requireValue("missing")"#)
                    .map(|column| (line + 1, column + 1))
            })
            .expect("the actual Map lookup site");
        let expected = |path: &str| format!("abort: missing key\n  at {path}:{line}:{column}\n");
        let stderr = std::str::from_utf8(&result.stderr).expect("UTF-8 abort report");
        if project {
            assert_eq!(stderr, expected(main_path), "project={project}: {result:?}");
        } else {
            let canonical = source.canonicalize().expect("canonical fixture path");
            assert!(
                stderr == expected(source.to_str().unwrap())
                    || stderr == expected(canonical.to_str().unwrap()),
                "project={project}: {result:?}"
            );
        }
    }
}

#[test]
fn map_require_value_borrows_a_direct_owned_field_through_a_local_binding() {
    const SOURCE: &str = r#"
class Table(val values: MutableMap<String, String>)
fun main(): Unit {
    val table = Table(mutableMapOf("key" to "left"))
    val key = "key"
    borrow val item = table.values.requireValue(key)
    println(item)
}
"#;
    let dir = TestProject::create("br04-map-field-read");
    dir.write("map.ko", SOURCE);
    dir.write("src/Main.ko", SOURCE);
    let manifest = dir.manifest(&["src"]);
    for result in [
        run([OsStr::new("run"), dir.join("map.ko").as_os_str()]),
        run([
            OsStr::new("run"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("main"),
        ]),
    ] {
        assert!(result.status.success(), "{result:?}");
        assert_eq!(result.stdout, b"left\n", "{result:?}");
        assert!(result.stderr.is_empty(), "{result:?}");
    }
}

// Exercise a child of the actual Map slot borrowed through an owned class
// field, not a new lookup or a child of a plain named Map root. The parent
// name has no use after forming the child; its source must still be live.
const FIELD_CHILD: &str = r#"
class Table(val values: MutableMap<String, String>)
fun consumeTable(own table: Table): Unit { println("consumed") }
fun main(): Unit {
    val table = Table(mutableMapOf("key" to "left"))
    val key = "key"
    block {
        borrow val parent = table.values.requireValue(key)
        borrow val child = parent
        println(child)
    }
    consumeTable(table)
}
"#;

#[test]
fn map_field_result_child_ends_before_consuming_its_owner() {
    let dir = TestProject::create("br04-map-field-child");
    dir.write("map.ko", FIELD_CHILD);
    dir.write("src/Main.ko", FIELD_CHILD);
    let manifest = dir.manifest(&["src"]);
    for result in [
        run([OsStr::new("run"), dir.join("map.ko").as_os_str()]),
        run([
            OsStr::new("run"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("main"),
        ]),
    ] {
        assert!(result.status.success(), "{result:?}");
        assert_eq!(result.stdout, b"left\nconsumed\n", "{result:?}");
        assert!(result.stderr.is_empty(), "{result:?}");
    }
}

#[test]
fn map_field_result_child_prevents_consuming_its_owner_before_child_use() {
    // Move only the consume call into the original child's lifetime, without
    // adding a use of the parent or looking up the key again.
    let source = FIELD_CHILD.replace(
        "        println(child)\n    }\n    consumeTable(table)",
        "        consumeTable(table)\n        println(child)\n    }",
    );
    assert_ne!(source, FIELD_CHILD);
    let dir = TestProject::create("br04-map-field-child-live");
    dir.write("map.ko", &source);
    dir.write("src/Main.ko", &source);
    let manifest = dir.manifest(&["src"]);
    for result in [
        run([OsStr::new("check"), dir.join("map.ko").as_os_str()]),
        run([
            OsStr::new("check"),
            OsStr::new("--project"),
            manifest.as_os_str(),
        ]),
    ] {
        assert_eq!(result.status.code(), Some(1), "{result:?}");
        assert!(result.stdout.is_empty(), "{result:?}");
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(stderr.contains("error[L0135]"), "{stderr}");
    }
}

// Compose the existing direct Map field result with the ordinary projection
// of a stored value-class payload. Do not read the parent again after forming
// the child: the projected loan alone must keep the actual Map owner live.
fn projected_map_field_child() -> String {
    let source = FIELD_CHILD
        .replace(
            "class Table(val values: MutableMap<String, String>)",
            "value class Packet(val text: String)\nclass Table(val values: MutableMap<String, Packet>)",
        )
        .replace(r#"mutableMapOf("key" to "left")"#, r#"mutableMapOf("key" to Packet("left"))"#)
        .replace("borrow val child = parent", "borrow val child = parent.text");
    assert_ne!(source, FIELD_CHILD);
    source
}

#[test]
fn map_field_result_projected_child_ends_before_consuming_its_owner() {
    let source = projected_map_field_child();
    let dir = TestProject::create("br04-map-field-projected-child");
    dir.write("map.ko", &source);
    dir.write("src/Main.ko", &source);
    let manifest = dir.manifest(&["src"]);
    for result in [
        run([OsStr::new("run"), dir.join("map.ko").as_os_str()]),
        run([
            OsStr::new("run"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("main"),
        ]),
    ] {
        assert!(result.status.success(), "{result:?}");
        assert_eq!(result.stdout, b"left\nconsumed\n", "{result:?}");
        assert!(result.stderr.is_empty(), "{result:?}");
    }
}

#[test]
fn map_field_result_projected_child_prevents_consuming_its_owner_before_child_use() {
    let positive = projected_map_field_child();
    let source = positive.replace(
        "        println(child)\n    }\n    consumeTable(table)",
        "        consumeTable(table)\n        println(child)\n    }",
    );
    assert_ne!(source, positive);
    let dir = TestProject::create("br04-map-field-projected-child-live");
    dir.write("map.ko", &source);
    dir.write("src/Main.ko", &source);
    let manifest = dir.manifest(&["src"]);
    for result in [
        run([OsStr::new("check"), dir.join("map.ko").as_os_str()]),
        run([
            OsStr::new("check"),
            OsStr::new("--project"),
            manifest.as_os_str(),
        ]),
    ] {
        assert_eq!(result.status.code(), Some(1), "{result:?}");
        assert!(result.stdout.is_empty(), "{result:?}");
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(stderr.contains("error[L0135]"), "{stderr}");
    }
}

// Keep the already-tested String slot/child loan unchanged, but compose two
// stable, resolved class fields from the actual local Table owner. No second
// lookup, computed receiver, indexing, escape, or use of the parent after
// forming the child is involved.
const NESTED_FIELD_CHILD: &str = r#"
class Bucket(val values: MutableMap<String, String>)
class Table(val bucket: Bucket)
fun consumeTable(own table: Table): Unit { println("consumed") }
fun main(): Unit {
    val table = Table(Bucket(mutableMapOf("key" to "left")))
    val key = "key"
    block {
        borrow val parent = table.bucket.values.requireValue(key)
        borrow val child = parent
        println(child)
    }
    consumeTable(table)
}
"#;

fn run_nested_map_field_case(label: &str, source: &str, expected: &[u8]) {
    let dir = TestProject::create(label);
    dir.write("map.ko", source);
    dir.write("src/Main.ko", source);
    let manifest = dir.manifest(&["src"]);
    for (entry, result) in [
        (
            "single",
            run([OsStr::new("run"), dir.join("map.ko").as_os_str()]),
        ),
        (
            "project",
            run([
                OsStr::new("run"),
                OsStr::new("--project"),
                manifest.as_os_str(),
                OsStr::new("--entry"),
                OsStr::new("main"),
            ]),
        ),
    ] {
        assert!(result.status.success(), "{label} {entry}: {result:?}");
        assert_eq!(result.stdout, expected, "{label} {entry}: {result:?}");
        assert!(result.stderr.is_empty(), "{label} {entry}: {result:?}");
    }
}

#[test]
fn nested_map_field_constructor_and_owner_consumption() {
    // Isolate the nested owner/Map constructor and its cleanup from every
    // borrowed-field operation; a failure here is not a loan-witness result.
    let source = NESTED_FIELD_CHILD.replace(
        "    val key = \"key\"\n    block {\n        borrow val parent = table.bucket.values.requireValue(key)\n        borrow val child = parent\n        println(child)\n    }\n",
        "",
    );
    assert_ne!(source, NESTED_FIELD_CHILD);
    run_nested_map_field_case("br04-nested-map-constructor", &source, b"consumed\n");
}

#[test]
fn nested_map_field_parent_ends_before_consuming_owner() {
    // The same field-path borrow with no child. Distinguish initial provider
    // admission from the subsequent inherited loan lifetime.
    let source = NESTED_FIELD_CHILD.replace(
        "        borrow val child = parent\n        println(child)",
        "        println(parent)",
    );
    assert_ne!(source, NESTED_FIELD_CHILD);
    run_nested_map_field_case("br04-nested-map-parent", &source, b"left\nconsumed\n");
}

#[test]
fn nested_map_field_child_ends_before_consuming_owner() {
    run_nested_map_field_case(
        "br04-nested-map-child",
        NESTED_FIELD_CHILD,
        b"left\nconsumed\n",
    );
}

#[test]
fn nested_map_field_child_rejects_owner_consumption_while_live() {
    // Change only the order of consume versus the child's last read. The
    // actual child loan must keep the same outer Table owner protected.
    let source = NESTED_FIELD_CHILD.replace(
        "        println(child)\n    }\n    consumeTable(table)",
        "        consumeTable(table)\n        println(child)\n    }",
    );
    assert_ne!(source, NESTED_FIELD_CHILD);
    let dir = TestProject::create("br04-nested-map-child-live");
    dir.write("map.ko", &source);
    dir.write("src/Main.ko", &source);
    let manifest = dir.manifest(&["src"]);
    for (entry, result) in [
        (
            "single",
            run([OsStr::new("check"), dir.join("map.ko").as_os_str()]),
        ),
        (
            "project",
            run([
                OsStr::new("check"),
                OsStr::new("--project"),
                manifest.as_os_str(),
            ]),
        ),
    ] {
        assert_eq!(result.status.code(), Some(1), "{entry}: {result:?}");
        assert!(result.stdout.is_empty(), "{entry}: {result:?}");
        let stderr = String::from_utf8_lossy(&result.stderr);
        let first_error = stderr.lines().find(|line| line.starts_with("error["));
        assert!(
            first_error.is_some_and(|line| line.starts_with("error[L0135]")),
            "{entry}: expected overlapping owner consumption L0135, got:\n{stderr}"
        );
    }
}

// Compose the two independently tested stable receiver fields with the
// independently tested value-class result projection. The only live child
// read is parent.text; no second lookup or use of the parent follows it.
fn nested_projected_map_field_child() -> String {
    let mut source = NESTED_FIELD_CHILD.to_owned();
    for (before, after) in [
        (
            "class Bucket(val values: MutableMap<String, String>)",
            "value class Packet(val text: String)\nclass Bucket(val values: MutableMap<String, Packet>)",
        ),
        (
            r#"mutableMapOf("key" to "left")"#,
            r#"mutableMapOf("key" to Packet("left"))"#,
        ),
        (
            "borrow val child = parent",
            "borrow val child = parent.text",
        ),
    ] {
        assert_eq!(source.matches(before).count(), 1);
        source = source.replacen(before, after, 1);
    }
    source
}

#[test]
fn nested_map_field_projected_child_ends_before_consuming_owner() {
    let source = nested_projected_map_field_child();
    run_nested_map_field_case(
        "br04-nested-map-projected-child",
        &source,
        b"left\nconsumed\n",
    );
}

#[test]
fn nested_map_field_projected_child_rejects_owner_consumption_while_live() {
    reject_projected_child_owner_consumption(&nested_projected_map_field_child());
}

fn reject_projected_child_owner_consumption(positive: &str) {
    let before = "        println(child)\n    }\n    consumeTable(table)";
    assert_eq!(positive.matches(before).count(), 1);
    let source = positive.replacen(
        before,
        "        consumeTable(table)\n        println(child)\n    }",
        1,
    );
    // The primary of the move/loan conflict is the actual consumed Name
    // operand, not the whole call. Both entries use the same source bytes.
    let consumed = "consumeTable(table)";
    assert_eq!(source.matches(consumed).count(), 1);
    let start = source.find(consumed).unwrap() + "consumeTable(".len();
    let end = start + "table".len();
    assert_eq!(&source[start..end], "table");
    for project in [false, true] {
        let dir = TestProject::create("br04-nested-map-projected-child-live");
        let input = if project {
            dir.write("src/Main.ko", &source);
            dir.manifest(&["src"])
        } else {
            dir.write("map.ko", &source);
            dir.join("map.ko")
        };
        let source_name = if project {
            "src/Main.ko"
        } else {
            input.to_str().unwrap()
        };
        for command in ["check", "build"] {
            let executable = dir.join(&format!("must-not-exist-{command}"));
            let mut args = vec![OsStr::new("--message-format=json"), OsStr::new(command)];
            if project {
                args.push(OsStr::new("--project"));
            }
            args.push(input.as_os_str());
            if command == "build" {
                if project {
                    args.extend([OsStr::new("--entry"), OsStr::new("main")]);
                }
                args.extend([OsStr::new("-o"), executable.as_os_str()]);
            }
            let result = run(args);
            assert_eq!(
                result.status.code(),
                Some(1),
                "{project}/{command}: {result:?}"
            );
            assert!(result.stdout.is_empty(), "{project}/{command}: {result:?}");
            let stderr = String::from_utf8_lossy(&result.stderr);
            let first_error = stderr
                .lines()
                .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
                .find(|row| row["severity"] == "error")
                .unwrap_or_else(|| panic!("{project}/{command}: no structured error: {stderr}"));
            assert_eq!(first_error["schema"], "koven.diagnostic");
            assert_eq!(first_error["version"], 1);
            assert_eq!(
                first_error["code"], "L0135",
                "{project}/{command}: {stderr}"
            );
            assert_eq!(
                first_error["message"], "move conflicts with an active loan",
                "{project}/{command}: {stderr}"
            );
            let primary = &first_error["primary"];
            assert_eq!(
                primary["source"], source_name,
                "{project}/{command}: {stderr}"
            );
            assert_eq!(primary["byte_start"].as_u64(), Some(start as u64));
            assert_eq!(primary["byte_end"].as_u64(), Some(end as u64));
            assert!(
                !executable.exists(),
                "{project}/{command}: emitted executable"
            );
            assert_no_build_temporaries(dir.path());
        }
    }
}

// BR-X01: one additional stable owner field; no change to the existing two-field fixture.
fn three_field_projected_map_child() -> String {
    let mut source = nested_projected_map_field_child();
    for (before, after) in [
        (
            "fun consumeTable(own table: Table)",
            "class Store(val table: Table)\nfun consumeTable(own table: Store)",
        ),
        (
            r#"val table = Table(Bucket(mutableMapOf("key" to Packet("left"))))"#,
            r#"val table = Store(Table(Bucket(mutableMapOf("key" to Packet("left")))))"#,
        ),
        (
            "table.bucket.values.requireValue(key)",
            "table.table.bucket.values.requireValue(key)",
        ),
    ] {
        assert_eq!(source.matches(before).count(), 1);
        source = source.replacen(before, after, 1);
    }
    source
}

#[test]
#[ignore = "BR-X01 exact additional-field native admission probe; not yet measured"]
fn three_field_projected_map_child_ordinary_entries() {
    let source = three_field_projected_map_child();
    run_nested_map_field_case(
        "brx01-three-field-projected-child",
        &source,
        b"left\nconsumed\n",
    );
}

#[test]
#[ignore = "BR-X01 exact additional-field active-borrow negative probe; not yet measured"]
fn three_field_projected_map_child_keeps_outer_root_frozen() {
    reject_projected_child_owner_consumption(&three_field_projected_map_child());
}
