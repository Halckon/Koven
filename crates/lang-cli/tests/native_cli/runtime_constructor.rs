//! Public single-file build/run preserves all three concrete initializer environments.
use super::*;

#[test]
fn runtime_constructor_public_single_build_and_run_reuse_named_callbacks() {
    for container in ["Array", "List"] {
        for (literal, last, first) in [
            ("{ index -> index }", 2, 0),
            ("{ index -> index + scale }", 9, 7),
            ("move { index -> index + scale }", 9, 7),
        ] {
            let directory = TestDirectory::create();
            let source = directory.join("runtime.ko");
            let executable = directory.join("runtime");
            fs::write(&source, format!("fun entry(): Unit {{ val scale = 7\nval callback: (Int)->Int = {literal}\nval items = {container}<Int>(3, callback)\nif (items[2] != {last}) {{ error(\"generated value\") }}\nval reused = {container}<Int>(1, callback)\nif (reused[0] != {first}) {{ error(\"callback reuse\") }}\nprintln(\"runtime-ok\") }}")).expect("fixture write");
            let built = build(source.as_os_str(), "entry", executable.as_os_str());
            assert!(built.status.success(), "{built:?}");
            assert!(
                built.stdout.is_empty() && built.stderr.is_empty(),
                "{built:?}"
            );
            let artifact = Command::new(&executable).output().expect("artifact runs");
            let executed = run([
                OsStr::new("run"),
                source.as_os_str(),
                OsStr::new("--entry"),
                OsStr::new("entry"),
            ]);
            for output in [artifact, executed] {
                assert!(output.status.success(), "{output:?}");
                assert_eq!(output.stdout, b"runtime-ok\n");
                assert!(output.stderr.is_empty(), "{output:?}");
            }
            assert!(
                fs::read_dir(&directory.0)
                    .expect("directory read")
                    .filter_map(Result::ok)
                    .all(|entry| !entry.file_name().to_string_lossy().contains(".kovenc-")),
                "public build must clean sibling temporaries"
            );
        }
    }
}

#[test]
fn runtime_initializer_reborrows_the_actual_function_parameter() {
    assert_both_native_entries(
        r#"
fun <R> generate(transform: (Int) -> R): List<R> = List<R>(3, { index -> transform(index) })
fun main(): Unit {
    val offset = 7
    val plus: (Int) -> Int = { n -> n + offset }
    val a = generate<Int>(plus)
    val b = generate<Int>({ n -> n * 2 })
    val c = generate<Int>(plus)
    println("${a[2]}")
    println("${b[2]}")
    println("${c[0]}")
}
"#,
        b"9\n4\n7\n",
    );
}

#[test]
fn synchronous_runtime_references_dispatch_on_hits_only_and_reuse_under_loop_exits() {
    assert_both_native_entries(
        r#"
fun emit(value: String): Unit { println(value) }
fun visit(table: Map<Int, String>): Unit {
    var key = 0
    while (key < 4) {
        val hit = table.withValue(key, ::emit)
        key = key + 1
        if (!hit) { println("miss"); continue }
        if (key == 3) { break }
        println("next")
    }
}
fun square(i: Int): Int = i * i
fun main(): Unit {
    var table = mutableMapOf<Int, String>()
    table.put(0, "first".clone())
    table.put(2, "third".clone())
    table.put(3, "unexpected".clone())
    visit(table.consume())
    val values = List<Int>(3, ::square)
    if (values[2] == 4) { println("four") }
}
"#,
        b"first\nnext\nmiss\nthird\nfour\n",
    );
}

#[test]
fn native_direct_conditional_holder_lends_only_the_selected_environment() {
    assert_both_native_entries(
        r#"
fun emit(xs: List<Int>) {
    if (xs[0] == 7) { println("left") } else { println("right") }
}

fun invoke(action: () -> Unit) {
    val once = action()
    val twice = action()
}

fun probe(own xs: List<Int>, own ys: List<Int>, flag: Boolean) {
    val selected: () -> Unit = if (flag) ({ emit(xs) }) else ({ emit(ys) })
    val used = invoke(selected)
}

fun main(): Unit {
    probe(listOf(7), listOf(9), true)
    probe(listOf(7), listOf(9), false)
    probe(listOf(9), listOf(7), true)
    probe(listOf(9), listOf(7), false)
}
"#,
        b"left\nleft\nright\nright\nright\nright\nleft\nleft\n",
    );
}

#[test]
fn native_preformed_conditional_holder_lends_only_the_selected_environment() {
    assert_both_native_entries(
        r#"
fun emit(xs: List<Int>) {
    if (xs[0] == 7) { println("left") } else { println("right") }
}
fun invoke(action: () -> Unit) {
    val once = action()
    val twice = action()
}
fun probe(own xs: List<Int>, own ys: List<Int>, flag: Boolean) {
    val one: () -> Unit = { emit(xs) }
    val two: () -> Unit = { emit(ys) }
    val selected = if (flag) one else two
    val used = invoke(selected)
}
fun main(): Unit {
    probe(listOf(7), listOf(9), true)
    probe(listOf(7), listOf(9), false)
    probe(listOf(9), listOf(7), true)
    probe(listOf(9), listOf(7), false)
}
"#,
        b"left\nleft\nright\nright\nright\nright\nleft\nleft\n",
    );
}

fn lp_sources() -> (String, String) {
    let lp = include_str!(
        "../../../lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/owner_transport/tests/lp01_retained_callback/same_generation.ko"
    ).replace("fun main(): Unit", "fun runLp(): Unit");
    (lp, preformed_with_lp_entry())
}

fn preformed_with_lp_entry() -> String {
    r#"
fun emit(xs: List<Int>) {
    if (xs[0] == 7) { println("left") } else { println("right") }
}
fun invoke(action: () -> Unit) {
    val once = action()
    val twice = action()
}
fun probe(own xs: List<Int>, own ys: List<Int>, flag: Boolean) {
    val one: () -> Unit = { emit(xs) }
    val two: () -> Unit = { emit(ys) }
    val selected = if (flag) one else two
    val used = invoke(selected)
}
fun main(): Unit {
    probe(listOf(7), listOf(9), true)
    probe(listOf(7), listOf(9), false)
    probe(listOf(9), listOf(7), true)
    probe(listOf(9), listOf(7), false)
}
"#
    .replace("fun main(): Unit {", "fun main(): Unit {\n    runLp()")
}

#[test]
fn native_lp01_and_preformed_conditional_callback_share_only_scoped_evidence() {
    let (lp, cb) = lp_sources();
    assert_both_native_entries(&format!("{lp}\n{cb}"), SCOPED_CALLBACK_STDOUT);
}

const SCOPED_CALLBACK_STDOUT: &[u8] =b"callback\ndrop 0\nfallthrough\ndrop 0\ntransfer\ndrop 1\nfallthrough\ncallback\ndrop 2\njump\ndrop 2\ntransfer\ndrop 3\nfallthrough\ndone\noutside\nleft\nleft\nright\nright\nright\nright\nleft\nleft\n";

#[test]
fn native_lp01_and_preformed_conditional_callback_in_distinct_sources() {
    let (lp, cb) = lp_sources();
    // Source order determines the flat drop-table ordinals. Cover both
    // appending the LP rows and shifting the independently accepted CB rows.
    for (loop_path, callback_path) in [
        ("src/loop.ko", "src/callback.ko"),
        ("src/a_loop.ko", "src/z_callback.ko"),
    ] {
        let dir = TestDirectory::create();
        fs::create_dir(dir.join("src")).unwrap();
        let loop_file = dir.join(loop_path);
        fs::write(&loop_file, &lp).unwrap();
        fs::write(dir.join(callback_path), &cb).unwrap();
        let manifest = dir.join("project.toml");
        fs::write(&manifest,"schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"native-entry\"\nsource-roots = [\"src\"]\n").unwrap();
        let execute = || {
            run([
                OsStr::new("run"),
                OsStr::new("--project"),
                manifest.as_os_str(),
                OsStr::new("--entry"),
                OsStr::new("main"),
            ])
        };
        let good = execute();
        assert!(
            good.status.success(),
            "{loop_path}, {callback_path}: {good:?}"
        );
        assert_eq!(
            good.stdout, SCOPED_CALLBACK_STDOUT,
            "{loop_path}, {callback_path}"
        );
        assert!(
            good.stderr.is_empty(),
            "{loop_path}, {callback_path}: {good:?}"
        );

        // The sibling's ordinary CB proof cannot authorize a retained callback
        // that names another LP root, even though it is in the same Project.
        fs::write(
            &loop_file,
            lp.replace("once({ show(item) })", "once({ show(outside) })"),
        )
        .unwrap();
        let refused = execute();
        assert!(
            !refused.status.success(),
            "{loop_path}, {callback_path}: {refused:?}"
        );
        assert!(
            refused.stdout.is_empty(),
            "{loop_path}, {callback_path}: {refused:?}"
        );
        assert!(
            String::from_utf8_lossy(&refused.stderr).contains("deferred codegen facts"),
            "{loop_path}, {callback_path}: {refused:?}"
        );
    }
}

#[test]
fn map_callback_choice_dispatches_only_the_selected_environment_on_hits() {
    // Key 1 misses and must continue; key 2 hits and breaks before key 3.
    // Both captured owners are read again after the loop.
    const NORMAL: &str = r#"fun visit(table: Map<Int, String>, own left: String, own right: String): Unit {
    var step = 0
    while (step < 4) {
        val key = step
        step = step + 1
        val hit = table.withValue(key, if (key == 0) ({ item -> println(left); println(item) }) else ({ item -> println(right); println(item) }))
        if (!hit) { println("miss"); continue }
        if (key == 2) { break }
        println("next")
    }
    println(left)
    println(right)
}
fun main(): Unit {
    var table = mutableMapOf<Int, String>()
    table.put(0, "first".clone())
    table.put(2, "third".clone())
    table.put(3, "unexpected".clone())
    visit(table.consume(), "left".clone(), "right".clone())
}
"#;
    assert_both_native_entries(
        NORMAL,
        b"left\nfirst\nnext\nmiss\nright\nthird\nleft\nright\n",
    );
    let reversed = NORMAL.replace("key == 0", "key != 0");
    assert_both_native_entries(
        &reversed,
        b"right\nfirst\nnext\nmiss\nleft\nthird\nleft\nright\n",
    );
}
