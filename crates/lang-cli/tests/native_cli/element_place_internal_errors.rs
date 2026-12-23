//! SPEC-0961：Guide 合法程序不得以内部错误结束原生编译。
//!
//! 1. 以字段投影作 Borrow 方法 receiver（`h.tag.show()`、`r.error.describe()`）须就地借出字段，
//!    不得把 MoveOnly 字段按值读出再借用；单文件与 `package app` 两入口原生运行并输出正确。
//! 2. 顺序容器元素之后的字段作调用实参（`println(entries[1].name)`）在所有权 place 模型中尚无
//!    表示（归 E3）；准入边界以结构化诊断拒绝，不再报 `invalid compilation-unit argument place`。
use super::*;

#[path = "element_place_internal_errors/field_index_branch.rs"]
mod field_index_branch;
#[path = "element_place_internal_errors/indexed_compound_rhs.rs"]
mod indexed_compound_rhs;

/// 写出同一程序的单文件与 `package app` project 两种入口，返回两次 `kovenc <command>` 的输出。
fn run_single_and_project(command: &str, program: &str) -> [Output; 2] {
    let directory = TestDirectory::create();
    let single = directory.join("single.ko");
    fs::write(&single, program).expect("single source write");
    fs::create_dir_all(directory.join("src/app")).expect("project source root");
    fs::write(
        directory.join("src/app/Main.ko"),
        format!("package app\n{program}"),
    )
    .expect("project source write");
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"element-place\"\nsource-roots = [\"src\"]\n",
    )
    .expect("project manifest write");
    let single_output = run([OsStr::new(command), single.as_os_str()]);
    let project_output = if command == "check" {
        run([
            OsStr::new("check"),
            OsStr::new("--project"),
            manifest.as_os_str(),
        ])
    } else {
        run([
            OsStr::new(command),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("app.main"),
        ])
    };
    [single_output, project_output]
}

fn assert_checks(program: &str) {
    for output in run_single_and_project("check", program) {
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
    }
}

fn assert_index_abort(program: &str, stdout: &[u8], invalid: i32) {
    assert_checks(program);
    for output in run_single_and_project("run", program) {
        assert_eq!(output.status.code(), Some(134), "{output:?}");
        assert_eq!(output.stdout, stdout, "{output:?}");
        assert!(
            output.stderr.starts_with(
                format!("abort: index {invalid} out of bounds for size 1\n").as_bytes()
            ),
            "{output:?}"
        );
    }
}

fn assert_null_assertion_abort(program: &str, stdout: &[u8], line: usize, column: usize) {
    assert_checks(program);
    let locations = [
        format!("single.ko:{line}:{column}\n"),
        format!("src/app/Main.ko:{}:{column}\n", line + 1),
    ];
    for (output, location) in run_single_and_project("run", program)
        .into_iter()
        .zip(locations)
    {
        assert_eq!(output.status.code(), Some(134), "{output:?}");
        assert_eq!(output.stdout, stdout, "{output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.starts_with("abort: null assertion failed\n  at "),
            "{stderr}"
        );
        assert!(stderr.ends_with(&location), "{stderr}");
    }
}

/// 两入口 `run` 均以 0 退出，stdout 逐字节相等且 stderr 为空。
fn assert_runs(program: &str, stdout: &[u8]) {
    for output in run_single_and_project("run", program) {
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(output.stdout, stdout, "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
    }
}

/// 两入口 `check` 均以 1 退出并给出指定诊断码与措辞，且不出现内部错误文本。
fn assert_check_rejects(program: &str, code: &str, message: &str) {
    for output in run_single_and_project("check", program) {
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(stderr.contains(&format!("error[{code}]")), "{stderr}");
        assert!(stderr.contains(message), "{stderr}");
        assert!(!stderr.contains("argument place"), "{stderr}");
    }
}

#[test]
fn unit_index_out_of_bounds_aborts_before_delivering_the_element() {
    for (index, read) in [
        ("-1", "val item = xs[index()]"),
        ("1", "visit(xs[index()])"),
        ("1", "callback(xs[index()])"),
    ] {
        let program = format!(
            r#"fun index(): Int {{ println("index"); return {index} }}
fun visit(item: Unit) {{ println("unexpected") }}
fun main() {{
    val xs = mutableListOf(println("source"))
    val callback: (Unit) -> Unit = ::visit
    {read}
    println("after")
}}
"#
        );
        for output in run_single_and_project("run", &program) {
            assert_eq!(output.status.code(), Some(134), "{read}: {output:?}");
            assert_eq!(output.stdout, b"source\nindex\n", "{read}");
            assert!(
                output.stderr.starts_with(
                    format!("abort: index {index} out of bounds for size 1\n").as_bytes()
                ),
                "{read}: {output:?}"
            );
        }
    }
}

#[test]
fn nullable_unit_element_replacement_tracks_presence_and_evaluates_both_indices_once() {
    assert_runs(
        r#"fun target(): Int { println("target"); return 0 }
fun index(): Int { println("index"); return 0 }
fun take(x: Unit?) {
    if (x == null) { println("null") } else { println("present") }
}
fun main() {
    val xs = listOf(println("source"))
    var ys = arrayOf<Unit?>(null, xs[index()])
    take(ys[0])
    take(ys[1])
    ys[target()] = xs[index()]
    take(ys[0])
    ys[0] = null
    take(ys[0])
    ys[0] = println("rhs")
    take(ys[0])
}
"#,
        b"source\nindex\nnull\npresent\ntarget\nindex\npresent\nnull\nrhs\npresent\n",
    );
}

#[test]
fn nullable_unit_element_append_keeps_null_and_present_slots_distinct() {
    assert_runs(
        r#"fun index(): Int { println("index"); return 0 }
fun take(x: Unit?) {
    if (x == null) { println("null") } else { println("present") }
}
fun main() {
    val xs = listOf(println("source"))
    var ys = mutableListOf<Unit?>()
    ys.add(xs[index()])
    ys.add(null)
    ys.add(println("rhs"))
    take(ys[0])
    take(ys[1])
    take(ys[2])
    ys[1] = xs[index()]
    take(ys[1])
    ys[3] = ys.add(null)
    take(ys[3])
}
"#,
        b"source\nindex\nrhs\npresent\nnull\npresent\nindex\npresent\npresent\n",
    );
}

#[test]
fn nullable_element_assertion_never_reads_after_the_index_returns() {
    let local = r#"fun main() {
    val xs = listOf<Unit?>(println("source"))
    xs[return]!!
    println("unreachable")
}
"#;
    assert_checks(local);
    assert_runs(local, b"source\n");
}

#[test]
fn nullable_element_assertion_returns_before_lookup_and_cleans_the_active_scope() {
    let borrowed = r#"class Guard() { deinit() { println("drop") } }
fun visit(xs: List<Unit?>) {
    val guard = Guard()
    (xs[return])!!
    println("unreachable")
}
fun main() {
    val xs = listOf<Unit?>(null)
    visit(xs)
    if (xs[0] == null) { println("after") }
}
"#;
    assert_checks(borrowed);
    assert_runs(borrowed, b"drop\nafter\n");
}

#[test]
fn move_only_element_index_returns_before_the_read_or_assertion() {
    for read in ["xs[return]!!", "xs[return]"] {
        let program =
            format!(r#"fun main() {{ val xs = listOf<String?>("a"); {read}; println("bad") }}"#);
        assert_checks(&program);
        assert_runs(&program, b"");
    }
}

#[test]
fn move_only_element_index_returns_before_the_null_comparison() {
    let program = r#"fun main() {
    val xs = listOf<String?>("a")
    if (xs[return] == null) { println("bad") }
    println("bad")
}
"#;
    assert_checks(program);
    assert_runs(program, b"");
}

#[test]
fn move_only_element_index_leaves_the_borrowed_list_and_drops_the_local_guard() {
    let program = r#"class Guard() { deinit() { println("drop") } }
fun visit(xs: List<String?>) {
    val guard = Guard()
    ((xs[(return)]))!!
    println("bad")
}
fun main() {
    val xs = listOf<String?>("a")
    visit(xs)
    println("size ${xs.size}")
}
"#;
    assert_checks(program);
    assert_runs(program, b"drop\nsize 1\n");
}

#[test]
fn move_only_element_index_keeps_the_resource_elements_for_container_cleanup() {
    let program = r#"class Item(val id: Int) { deinit() { println("drop ${this.id}") } }
fun main() {
    val xs = listOf<Item?>(Item(1), null, Item(2))
    READ
    println("bad")
}
"#;
    for read in [
        "xs[return]!!",
        r#"if (null != (xs[return])) { println("bad") }"#,
    ] {
        let source = program.replace("READ", read);
        assert_checks(&source);
        assert_runs(&source, b"drop 2\ndrop 1\n");
    }
}

#[test]
fn move_only_element_index_allows_moving_or_replacing_the_parent_before_return() {
    let program = r#"class Item(val id: Int) { deinit() { println("item ${this.id}") } }
class Holder(val xs: List<Item?>) { deinit() { println("holder") } }
fun consume(own h: Holder) { println("size ${h.xs.size}") }
fun take() {
    val h = Holder(listOf<Item?>(Item(1), null, Item(2)))
    val later = Item(3)
    h.xs[if (true) { consume(h); return } else return]!!
    println("bad")
}
fun replace() {
    var h = Holder(listOf<Item?>(Item(1), null, Item(2)))
    val later = Item(3)
    ((h.xs))[if (true) { h = Holder(listOf<Item?>(Item(4))); return } else return]
    println("bad")
}
fun main() { take(); replace() }
"#;
    assert_checks(program);
    assert_runs(
        program,
        b"size 3\nholder\nitem 2\nitem 1\nitem 3\nholder\nitem 2\nitem 1\nitem 3\nholder\nitem 4\n",
    );
}

#[test]
fn move_only_element_index_with_a_reachable_read_still_rejects_extraction() {
    for index in ["0", "if (b) return else 0"] {
        let program = format!(
            r#"fun visit(b: Boolean) {{
    val xs = listOf<String?>("a")
    xs[{index}]!!
}}
fun main() {{ visit(true) }}
"#
        );
        assert_check_rejects(
            &program,
            "L0136",
            "cannot move a non-Copyable element out of a sequential container",
        );
    }
}

#[test]
fn non_null_assertion_respects_loop_exits_and_never_dispatches_an_abandoned_call() {
    let program = r#"fun source(n: Int): String? { println("unreachable"); return null }
fun choose(): String = source(return "early")!!
fun main() {
    val xs = listOf<Int?>(null)
    var running = true
    while (running) { running = false; xs[continue]!!; println("unreachable") }
    while (true) { xs[break]!!; println("unreachable") }
    println(choose())
}
"#;
    assert_checks(program);
    assert_runs(program, b"early\n");
}

#[test]
fn nullable_unit_assertion_checks_the_index_once_before_testing_presence() {
    let program = r#"fun index(): Int { println("index"); return 0 }
fun main() {
    val xs = listOf<Unit?>(println("source"))
    xs[index()]!!
    println("after")
}
"#;
    assert_checks(program);
    assert_runs(program, b"source\nindex\nafter\n");
    let empty = program.replace("println(\"source\")", "null");
    assert_null_assertion_abort(&empty, b"index\n", 4, 5);
    assert_index_abort(&empty.replace("return 0", "return 1"), b"index\n", 1);
}

#[test]
fn copyable_element_assertion_reads_a_borrowed_list_without_consuming_it() {
    let program = r#"fun extract(xs: List<Int?>): Int {
    val value = (xs[0])!!
    if (xs[0] == null) { error("lost value") }
    return value
}
fun main() { println("${extract(listOf<Int?>(42))}") }
"#;
    assert_checks(program);
    assert_runs(program, b"42\n");
    let empty = program.replace("42", "null");
    assert_null_assertion_abort(&empty, b"", 2, 17);
}

#[test]
fn copyable_element_assertion_still_rejects_nonnullable_and_move_only_elements() {
    assert_check_rejects(
        "fun main() { val xs = listOf(1); xs[0]!! }",
        "L0085",
        "non-null assertion requires a nullable operand",
    );
    assert_check_rejects(
        "fun main() { val xs = listOf<String?>(\"item\"); (xs[0])!! }",
        "L0136",
        "cannot move a non-Copyable element out of a sequential container",
    );
}

#[test]
fn nullable_unit_assertion_copies_grouped_places_and_returns_present_unit() {
    let program = r#"class Holder(val item: Unit?)
value class Wrapped(val item: Unit?)
fun requireSome(input: Unit?) { input!! }
fun main() {
    val xs = listOf<Unit?>(println("source"))
    val h = Holder(((xs[0]))!!)
    val v = Wrapped(h.item!!)
    val u: Unit? = (v.item)!!
    ((u))!!
    requireSome(u)
    if (xs[0] == null || h.item == null || v.item == null) { error("lost value") }
    println("after")
}
"#;
    assert_checks(program);
    assert_runs(program, b"source\nafter\n");
}

#[test]
fn nullable_unit_assertion_accepts_a_borrowed_unit_from_a_plain_caller() {
    let program = r#"fun requireSome(input: Unit?) { input!! }
fun main() {
    requireSome(println("source"))
    println("after")
}
"#;
    assert_checks(program);
    assert_runs(program, b"source\nafter\n");
}

#[test]
fn nullable_unit_assertion_precedes_a_later_argument_return() {
    let program = r#"class Guard() { deinit() { println("drop") } }
fun index(): Int { println("index"); return 0 }
fun consume(own first: Unit, second: Unit) { println("unexpected") }
fun prefix() {
    val guard = Guard()
    val xs = listOf<Unit?>(println("source"))
    consume(xs[index()]!!, return)
}
fun main() { prefix(); println("after") }
"#;
    assert_checks(program);
    assert_runs(program, b"source\nindex\ndrop\nafter\n");
    let empty = program.replace("println(\"source\")", "null");
    assert_null_assertion_abort(&empty, b"index\n", 7, 13);
}

#[test]
fn nullable_unit_assertion_releases_the_temporary_receiver_once() {
    let program = r#"class Holder(val item: Unit?) { deinit() { println("drop") } }
fun main() {
    (Holder(println("source")).item)!!
    println("after")
}
"#;
    assert_checks(program);
    assert_runs(program, b"source\ndrop\nafter\n");
}

#[test]
fn nullable_unit_constructor_keeps_a_checked_read_present_after_return() {
    let program = r#"class Holder(val item: Unit?)
fun wrap(xs: List<Unit>): Holder = Holder(xs[0])
fun main() {
    val h = wrap(listOf(println("source")))
    if (h.item == null) { error("missing") }
}
"#;
    assert_checks(program);
    assert_runs(program, b"source\n");
}

#[test]
fn nullable_unit_constructor_distinguishes_grouped_reads_from_null() {
    for kind in ["class", "value class"] {
        let program = format!(
            r#"{kind} Holder(val item: Unit?)
fun index(): Int {{ println("index"); return 0 }}
fun main() {{
    val xs = listOf(println("source"))
    val h = Holder((xs[index()]))
    val empty = Holder(null)
    if (h.item == null || empty.item != null) {{ error("wrong presence") }}
    println("after")
}}
"#
        );
        assert_checks(&program);
        assert_runs(&program, b"source\nindex\nafter\n");
    }
}

#[test]
fn nullable_unit_constructor_snapshots_fields_before_later_argument_writes() {
    for kind in ["class", "value class"] {
        let program = r#"TYPE Fields(val a: Unit?, val b: Unit?)
fun fill(inout x: Unit?) { x = println("fill") }
fun clear(inout x: Unit?) { x = null }
fun main() {
    var x: Unit? = null
    val p = Fields(b = (((x))), a = ((fill(&x))))
    if (p.b != null || p.a == null) { error("lost empty field") }
    val q = Fields(((x)), clear(&x))
    if (q.a == null || q.b == null || x != null) { error("lost present field") }
    println("ok")
}
"#
        .replace("TYPE", kind);
        assert_runs(&program, b"fill\nok\n");
    }
}

#[test]
fn nullable_unit_constructor_bounds_check_precedes_the_next_field() {
    for kind in ["class", "value class"] {
        let program = format!(
            r#"{kind} Pair(val item: Unit?, val other: Int)
fun index(): Int {{ println("index"); return 1 }}
fun later(): Int {{ println("later"); return 0 }}
fun main() {{
    val xs = listOf(println("source"))
    val pair = Pair(xs[index()], later())
    println("after")
}}
"#
        );
        assert_index_abort(&program, b"source\nindex\n", 1);
    }
}

#[test]
fn nullable_unit_constructor_field_can_be_filled_and_cleared() {
    let program = r#"class Holder(var item: Unit?)
fun index(): Int { println("index"); return 0 }
fun main() {
    val xs = listOf(println("source"))
    var h = Holder(null)
    h.item = xs[index()]
    if (h.item == null) { error("missing") }
    h.item = null
    if (h.item != null) { error("not cleared") }
    println("after")
}
"#;
    assert_checks(program);
    assert_runs(program, b"source\nindex\nafter\n");
    let invalid = program.replace("return 0", "return -1");
    assert_index_abort(&invalid, b"source\nindex\n", -1);
}

#[test]
fn nullable_unit_element_insert_evaluates_position_then_source_once() {
    let program = r#"fun position(): Int { println("position"); return 0 }
fun index(): Int { println("index"); return 0 }
fun main() {
    val xs = listOf(println("source"))
    var ys = mutableListOf<Unit?>(null)
    ys.insertAt(position(), xs[index()])
    if (ys[0] == null) { error("missing element") }
    if (ys[1] != null) { error("lost null") }
    println("after")
}
"#;
    assert_checks(program);
    assert_runs(program, b"source\nposition\nindex\nafter\n");
}

#[test]
fn nullable_unit_element_insert_checks_the_source_before_the_position() {
    for (index, invalid) in [(-1, -1), (0, 2)] {
        let program = format!(
            r#"fun position(): Int {{ println("position"); return 2 }}
fun index(): Int {{ println("index"); return {index} }}
fun main() {{
    val xs = listOf(println("source"))
    var ys = mutableListOf<Unit?>(null)
    ys.insertAt(position(), xs[index()])
    println("after")
}}
"#
        );
        assert_index_abort(&program, b"source\nposition\nindex\n", invalid);
    }
}

#[test]
fn nullable_unit_element_replacement_checks_the_source_before_the_destination() {
    for (source, invalid) in [(0, 1), (-1, -1)] {
        let program = format!(
            r#"fun target(): Int {{ println("target"); return 1 }}
fun index(): Int {{ println("index"); return {source} }}
fun main() {{
    val xs = listOf(println("source"))
    var ys = arrayOf<Unit?>(null)
    ys[target()] = xs[index()]
    println("after")
}}
"#
        );
        for output in run_single_and_project("run", &program) {
            assert_eq!(output.status.code(), Some(134), "{output:?}");
            assert_eq!(output.stdout, b"source\ntarget\nindex\n", "{output:?}");
            assert!(
                output.stderr.starts_with(
                    format!("abort: index {invalid} out of bounds for size 1\n").as_bytes()
                ),
                "{output:?}"
            );
        }
    }
}

#[test]
fn nullable_unit_element_early_return_skips_the_write_and_destination_check() {
    assert_runs(
        r#"fun target(): Int { println("target"); return 1 }
fun replace(xs: List<Unit>, stop: Boolean) {
    var ys = arrayOf<Unit?>(null)
    ys[target()] = xs[if (stop) { return } else 0]
    println("unexpected")
}
fun append(xs: List<Unit>, stop: Boolean) {
    var ys = mutableListOf<Unit?>()
    ys.add(if (stop) { return } else xs[0])
    println("unexpected")
}
fun main() {
    val xs = listOf(println("source"))
    replace(xs, true)
    append(xs, true)
    println("after")
}
"#,
        b"source\ntarget\nafter\n",
    );
}

#[test]
fn last_element_write_preserves_cleanup_on_return_and_commit() {
    assert_runs(
        r#"class Item(val id: Int) {
    deinit() { println("drop ${this.id}") }
}
fun replace(stop: Boolean) {
    var items = arrayOf(Item(1))
    var numbers = arrayOf(0)
    numbers[0] = if (stop) { return } else 1
    items[0] = Item(2)
    println("written")
}
fun main() {
    replace(true)
    println("first")
    replace(false)
    println("after")
}
"#,
        b"drop 1\nfirst\ndrop 1\nwritten\ndrop 2\nafter\n",
    );
}

#[test]
fn element_replacement_and_insert_keep_the_index_evaluated_before_the_value() {
    assert_runs(
        r#"fun change(inout i: Int) { i = 1 }
fun changeAndReturn(inout i: Int): Int { i = 1; return 9 }
fun main() {
    var i = 0
    var xs = arrayOf<Unit?>(null, null)
    xs[(i)] = change(&i)
    if (i != 1 || xs[0] == null || xs[1] != null) { println("bad array") }
    i = 0
    var ys = mutableListOf<Unit?>(null)
    ys.insertAt(i, change(&i))
    if (i != 1 || ys[0] == null || ys[1] != null) { println("bad insert") }
    i = 0
    var nums = mutableListOf(1, 2)
    nums[i] = changeAndReturn(&i)
    if (i != 1 || nums[0] != 9 || nums[1] != 2) { println("bad list") }
    println("done")
}
"#,
        b"done\n",
    );
}

#[test]
fn list_form_snapshots_nullable_unit_presence_before_the_next_argument() {
    assert_runs(
        r#"fun fill(inout x: Unit?) { x = println("fill") }
fun clear(inout x: Unit?) { x = null }
fun show(x: Unit?) {
    if (x == null) { println("null") } else { println("present") }
}
fun main() {
    var x: Unit? = null
    val a = arrayOf<Unit?>(x, fill(&x))
    show(a[0])
    show(a[1])
    val b = listOf<Unit?>((x), clear(&x))
    show(b[0])
    show(b[1])
    val c = mutableListOf<Unit?>(((x)), fill(&x))
    show(c[0])
    show(c[1])
}
"#,
        b"fill\nnull\npresent\npresent\npresent\nfill\nnull\npresent\n",
    );
}

#[test]
fn list_form_snapshots_scalar_names_groups_and_unary_plus() {
    assert_runs(
        r#"fun next(inout x: Int): Int { x = x + 1; return x }
fun main() {
    var x = 3
    val a = arrayOf(x, next(&x))
    val b = listOf((x), next(&x))
    val c = mutableListOf(+(+x), next(&x))
    println("${a[0]} ${a[1]} ${b[0]} ${b[1]} ${c[0]} ${c[1]} ${x}")
}
"#,
        b"3 4 4 5 5 6 6\n",
    );
}

#[test]
fn unary_plus_snapshots_the_index_and_by_value_arguments_before_later_writes() {
    assert_runs(
        r#"fun change(inout i: Int) { i = 1 }
fun report(own n: Int, own u: Unit) { println("direct ${n}") }
fun main() {
    var i = 0
    var xs = arrayOf<Unit?>(null, null)
    xs[+i] = change(&i)
    if (xs[0] == null || xs[1] != null) { println("bad array") }
    i = 0
    var ys = mutableListOf<Unit?>(null)
    ys.insertAt(+(+i), change(&i))
    if (ys[0] == null || ys[1] != null) { println("bad insert") }
    i = 0
    report(+ +i, change(&i))
    i = 0
    val f: (own Int, own Unit) -> Unit = { n, u -> println("lambda ${n}") }
    f((+i), change(&i))
    println("end ${i}")
}
"#,
        b"direct 0\nlambda 0\nend 1\n",
    );
}

#[test]
fn swap_and_compound_assignment_snapshot_the_first_index() {
    assert_runs(
        r#"fun second(inout i: Int): Int { i = 1; return 1 }
fun main() {
    var i = 0
    var xs = arrayOf(5, 6)
    xs.swap((i), second(&i))
    println("${xs[0]} ${xs[1]}")
    i = 0
    var ys = mutableListOf(5, 9)
    ys[i] += second(&i)
    println("${ys[0]} ${ys[1]} ${i}")
}
"#,
        b"6 5\n6 9 1\n",
    );
}

#[test]
fn nominal_constructors_snapshot_fields_in_evaluation_order() {
    assert_runs(
        r#"value class PairOfNumbers(val first: Int, val second: Int)
class Holder(val first: Int, val second: Int)
enum class Entry { Pair(a: Int, b: Int), Empty }
fun write(inout i: Int): Int { i = 1; return 2 }
fun main() {
    var i = 0
    val p = PairOfNumbers(second = i, first = write(&i))
    println("${p.first} ${p.second}")
    i = 0
    val h = Holder(i, write(&i))
    println("${h.first} ${h.second}")
    i = 0
    val e: Entry = Entry.Pair(i, write(&i))
    if (e != Entry.Pair(0, 2)) { println("bad enum") }
}
"#,
        b"2 0\n0 2\n",
    );
}

#[test]
fn binary_expressions_snapshot_the_left_value_before_rhs_writes() {
    assert_runs(
        r#"fun write(inout i: Int): Int { i = 1; return 1 }
fun main() {
    var i = 0
    val sum = i + write(&i)
    i = 0
    val range = i..write(&i)
    if (!(0 in range)) { println("bad range") }
    i = 0
    val branch = i + if (i == 0) { i = 1; 2 } else 3
    println("${sum} ${branch} ${i}")
}
"#,
        b"1 2 1\n",
    );
}

#[test]
fn snapshots_leave_pending_move_only_arguments_with_one_owner() {
    assert_runs(
        r#"class Marker(val value: Int) { deinit() { println("drop ${this.value}") } }
fun build(stop: Boolean) {
    val item = Marker(1)
    val xs = listOf((item), if (stop) { return } else Marker(2))
    println("size ${xs.size}")
}
fun main() { build(true); println("next"); build(false) }
"#,
        b"drop 1\nnext\nsize 2\ndrop 2\ndrop 1\n",
    );
}

#[test]
fn nullable_unit_element_writes_still_require_a_mutable_target() {
    assert_check_rejects(
        "fun main() { val ys = listOf<Unit?>(null); ys[0] = println(\"rhs\") }",
        "L0129",
        "List element place is read-only",
    );
    assert_check_rejects(
        "fun main() { val ys = mutableListOf<Unit?>(); ys.add(println(\"rhs\")) }",
        "L0134",
        "inout receiver is not an exclusively mutable place",
    );
}

/// 一层与两层字段投影 receiver 调用 Borrow 方法：字段留在 owner 中，各 owner 恰好析构一次。
#[test]
fn field_projection_receiver_lends_the_field_in_place() {
    assert_runs(
        r#"class Tag(val id: Int) {
    fun show(): Int = id
    deinit() { println("drop ${this.id}") }
}
class Holder(val tag: Tag)
class Outer(val holder: Holder)
fun main(): Unit {
    val h = Holder(Tag(1))
    val k = h.tag.show()
    println("k ${k}")
    val o = Outer(Holder(Tag(2)))
    val j = o.holder.tag.show()
    println("j ${j}")
    println("end")
}
"#,
        b"k 1\nj 2\nend\ndrop 2\ndrop 1\n",
    );
}

/// `when` 分支内对 Result 载荷字段直接调用方法（原 w_a 形状，改用确定性的用户错误类型）。
#[test]
fn result_payload_receiver_calls_a_method_inside_when_arms() {
    assert_runs(
        r#"class Failure(val reason: String) {
    fun describe(): String = "failure: " + reason
}
class Payload(val label: String) {
    fun describe(): String = "payload: " + label
}
fun load(k: Int): Result<Payload, Failure> {
    if (k == 0) { return Err(Failure("missing")) }
    return Ok(Payload("ready"))
}
fun main(): Unit {
    val bad = load(0)
    when (bad) {
        is Ok -> println(bad.success.describe())
        is Err -> println(bad.error.describe())
    }
    val good = load(1)
    when (good) {
        is Ok -> println(good.success.describe())
        is Err -> println(good.error.describe())
    }
}
"#,
        b"failure: missing\npayload: ready\n",
    );
}

/// 元素字段作 Borrow 实参（原 q1/q9/p4c 形状）以 L0164 拒绝；Array 与 List、嵌套字段同理。
#[test]
fn element_field_borrow_argument_is_a_structured_diagnostic() {
    assert_check_rejects(
        r#"public class Entry(public val name: String)
fun main(): Unit {
    val entries = Array<Entry>(2, { i -> Entry("n") })
    println(entries[1].name)
}
"#,
        "L0164",
        "borrowing a field of a container element is not yet supported",
    );
    assert_check_rejects(
        r#"public class Inner(public val name: String)
public class Entry(public val inner: Inner)
fun main(): Unit {
    val entries = listOf(Entry(Inner("a")), Entry(Inner("b")))
    println(entries[1].inner.name)
}
"#,
        "L0164",
        "borrowing a field of a container element is not yet supported",
    );
}

/// 元素字段作 `own` 实参：MoveOnly 字段按 Guide 12 报 L0136，Copyable 字段报 L0164。
#[test]
fn element_field_value_argument_is_a_structured_diagnostic() {
    assert_check_rejects(
        r#"public class Entry(public val name: String)
fun take(own s: String): Unit { println(s) }
fun main(): Unit {
    val entries = Array<Entry>(2, { i -> Entry("n") })
    take(entries[1].name)
}
"#,
        "L0136",
        "cannot move a non-Copyable field out of a sequential container element",
    );
    assert_check_rejects(
        r#"public class Entry(public val n: Int)
fun take(own n: Int): Unit { println("${n}") }
fun main(): Unit {
    val entries = Array<Entry>(2, { i -> Entry(i) })
    take(entries[1].n)
}
"#,
        "L0164",
        "passing a field of a container element by value is not yet supported",
    );
}

/// 复审边界对照：字段识别只看形状与类型，这里分别锁定三种根的应有结果。
/// 元素根（Borrow 与 Inout receiver）与调用临时值根在所有权准入以 L0164 拒绝，不报内部错误；
/// 具名 owner 字段作 Inout receiver 不走本片的 Borrow 路由，前端通过、原生构建报结构化
/// UnsupportedNode（既有边界，见 receiver 借用快照）。
const RECEIVER_PRELUDE: &str = r#"class Tag(var id: Int) {
    fun show(): Int = id
    inout fun bump(): Unit { this.id = this.id + 1 }
}
class Holder(var tag: Tag)
fun mk(): Holder = Holder(Tag(7))
"#;

#[test]
fn element_root_field_receiver_is_a_structured_diagnostic() {
    let element = "a field of a container element cannot yet be used as a method receiver";
    assert_check_rejects(
        &format!(
            "{RECEIVER_PRELUDE}fun main(): Unit {{\n    val hs = listOf(Holder(Tag(1)))\n    val v = hs[0].tag.show()\n    println(\"${{v}}\")\n}}\n"
        ),
        "L0164",
        element,
    );
    assert_check_rejects(
        &format!(
            "{RECEIVER_PRELUDE}fun main(): Unit {{\n    val hs = mutableListOf(Holder(Tag(1)))\n    hs[0].tag.bump()\n}}\n"
        ),
        "L0164",
        element,
    );
}

#[test]
fn temporary_root_field_receiver_is_a_structured_diagnostic() {
    assert_check_rejects(
        &format!(
            "{RECEIVER_PRELUDE}fun main(): Unit {{\n    val v = mk().tag.show()\n    println(\"${{v}}\")\n}}\n"
        ),
        "L0164",
        "a field of a temporary value cannot yet be used as a method receiver",
    );
}

#[test]
fn named_field_inout_receiver_stays_outside_the_borrow_route() {
    let program = format!(
        "{RECEIVER_PRELUDE}fun main(): Unit {{\n    var h = Holder(Tag(1))\n    h.tag.bump()\n    val v = h.tag.show()\n    println(\"${{v}}\")\n}}\n"
    );
    for output in run_single_and_project("check", &program) {
        assert_eq!(output.status.code(), Some(0), "{output:?}");
    }
    for output in run_single_and_project("run", &program) {
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_ne!(output.status.code(), Some(0), "{output:?}");
        assert!(stderr.contains("UnsupportedNode"), "{stderr}");
        assert!(!stderr.contains("argument place"), "{stderr}");
        assert!(!stderr.contains("InvalidModel"), "{stderr}");
    }
}
