//! SPEC-0230: enum payloads behind unique Box handles reach native execution.
use super::{Command, Output, TestDirectory, emit_link_and_run, fs};

#[path = "native_unit_source_test_support.rs"]
pub(crate) mod unit_source;

pub(crate) const SIMPLE_DECLARATIONS: &str = r#"
enum class Token { Number(item: Int), Empty }
fun make(): Box<Token> {
    val token: Token = Token.Number(37)
    return Box(token)
}
fun makeEmpty(): Box<Token> {
    val token: Token = Token.Empty
    return Box(token)
}
fun take(own token: Box<Token>): Unit { println("boxed-enum") }
"#;

const RECURSIVE_DECLARATIONS: &str = r#"
enum class Expr { Num(item: Int), Add(left: Box<Expr>, right: Box<Expr>) }
fun makeNum(item: Int): Box<Expr> {
    val node: Expr = Expr.Num(item)
    return Box(node)
}
fun makeAdd(own left: Box<Expr>, own right: Box<Expr>): Box<Expr> {
    val node: Expr = Expr.Add(left, right)
    return Box(node)
}
fun makePair(): Box<Expr> = makeAdd(makeNum(1), makeNum(2))
fun makeTree(): Box<Expr> = makeAdd(makePair(), makePair())
fun makeDeepTree(): Box<Expr> = makeAdd(makeTree(), makeTree())
fun makeInline(): Expr = Expr.Add(makeDeepTree(), makeDeepTree())
fun takeBox(own tree: Box<Expr>): Unit { println("boxed-tree") }
fun takeInline(own tree: Expr): Unit { println("inline-tree") }
"#;

pub(crate) const SIMPLE_STDOUT: &[u8] = b"boxed-enum\nboxed-enum\n";
pub(crate) const RECURSIVE_STDOUT: &[u8] = b"boxed-tree\ninline-tree\n";

// One boxed tree has 15 allocations; the inline root owns two more such trees.
// The inline enum root must not introduce a forty-sixth allocation.
pub(crate) const RECURSIVE_ALLOCATIONS: usize = 45;

fn simple_source() -> String {
    format!(
        "{SIMPLE_DECLARATIONS}\nfun entry(): Unit {{\n\
         val first = take(make())\n\
         take(makeEmpty())\n\
         }}"
    )
}

pub(crate) fn recursive_declarations(enum_first: bool) -> String {
    if enum_first {
        // An inline enum signature precedes all Box signatures in this source order.
        let inline = "fun makeInline(): Expr = Expr.Add(makeDeepTree(), makeDeepTree())\n";
        let declaration =
            "enum class Expr { Num(item: Int), Add(left: Box<Expr>, right: Box<Expr>) }\n";
        format!(
            "{declaration}{inline}{}",
            RECURSIVE_DECLARATIONS
                .replace(inline, "")
                .replace(declaration, "")
        )
    } else {
        RECURSIVE_DECLARATIONS.to_owned()
    }
}

fn recursive_source(enum_first: bool) -> String {
    let declarations = recursive_declarations(enum_first);
    format!(
        "{declarations}\nfun entry(): Unit {{\n\
         val boxed = makeDeepTree()\n\
         val first = takeBox(boxed)\n\
         val inline = makeInline()\n\
         takeInline(inline)\n\
         }}"
    )
}

#[test]
fn boxed_enum_return_and_value_delivery_run_natively() {
    let run = emit_link_and_run("boxed-enum.ko", &simple_source(), "entry");
    assert_success(&run, SIMPLE_STDOUT);
}

#[test]
fn recursive_boxed_enum_tree_and_inline_root_run_natively() {
    for enum_first in [false, true] {
        let run = emit_link_and_run(
            "recursive-boxed-enum.ko",
            &recursive_source(enum_first),
            "entry",
        );
        assert_success(&run, RECURSIVE_STDOUT);
    }
}

#[test]
fn boxed_enum_cases_allocate_and_free_each_owner_once() {
    let llvm = lower_to_llvm("boxed-enum-counts.ko", &simple_source());
    let run = run_counted_allocations(&llvm, 2);
    assert_success(&run, SIMPLE_STDOUT);
}

#[test]
fn recursive_boxed_enum_drop_frees_all_descendants_once() {
    for enum_first in [false, true] {
        let llvm = lower_to_llvm(
            "recursive-boxed-enum-counts.ko",
            &recursive_source(enum_first),
        );
        let run = run_counted_allocations(&llvm, RECURSIVE_ALLOCATIONS);
        assert_success(&run, RECURSIVE_STDOUT);
    }
}

pub(crate) fn lower_to_llvm(name: &str, source: &str) -> String {
    unit_source::UnitSource::analyze(name, source)
        .expect("source must pass complete Unit frontend qualification")
        .lower_to_llvm()
}

pub(crate) fn assert_success(run: &Output, stdout: &[u8]) {
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, stdout);
    assert!(run.stderr.is_empty(), "{run:?}");
}

/// Reuse the native owner tests' LLVM-only allocator substitution: libc I/O is not counted.
pub(crate) fn run_counted_allocations(llvm: &str, expected: usize) -> Output {
    let directory = TestDirectory::create();
    run_counted_in(llvm, expected, &directory.0, false, None)
}

/// Assert each release against independently specified allocation identities.
pub(crate) fn run_counted_allocations_in_order(llvm: &str, order: &[usize]) -> Output {
    let directory = TestDirectory::create();
    run_counted_in(llvm, order.len(), &directory.0, false, Some(order))
}

/// The caller owns this directory and decides when retained evidence is removed.
pub(crate) fn run_counted_allocations_with_artifacts(
    llvm: &str,
    expected: usize,
    directory: &std::path::Path,
) -> Output {
    run_counted_in(llvm, expected, directory, true, None)
}

fn run_counted_in(
    llvm: &str,
    expected: usize,
    directory: &std::path::Path,
    retain: bool,
    order: Option<&[usize]>,
) -> Output {
    let ir = directory.join("boxed-enum-counts.ll");
    let counter = directory.join("counter.c");
    let executable = directory.join("boxed-enum-counts");
    write_counted_allocations(llvm, expected, order, &ir, &counter);
    let evidence = retain.then_some(directory);
    if retain {
        let version = counted_output(
            Command::new(crate::test_support::ir_clang()).arg("--version"),
            evidence,
            "version",
        );
        assert!(version.status.success(), "{version:?}");
    }
    let linked = counted_output(
        Command::new(crate::test_support::ir_clang())
            .arg(&ir)
            .arg(&counter)
            .arg(format!("-DEXPECTED_ALLOCATIONS={expected}"))
            .arg("-o")
            .arg(&executable),
        evidence,
        "compile",
    );
    assert!(linked.status.success(), "{linked:?}");
    counted_output(&mut Command::new(&executable), evidence, "run")
}

/// Export the same identity counter for a caller that owns bounded child execution.
pub(crate) fn write_counted_allocations(
    llvm: &str,
    expected: usize,
    order: Option<&[usize]>,
    ir: &std::path::Path,
    counter: &std::path::Path,
) {
    if let Some(order) = order {
        let mut identities = order.to_vec();
        identities.sort_unstable();
        assert_eq!(
            identities,
            (0..expected).collect::<Vec<_>>(),
            "expected release order must name every allocation exactly once"
        );
    }
    assert!(llvm.contains("@malloc("), "fixture must actually allocate");
    assert!(
        llvm.contains("@free("),
        "fixture must contain owner drop glue"
    );
    let instrumented = llvm
        .replace("@malloc(", "@counted_malloc(")
        .replace("@free(", "@counted_free(");
    fs::write(ir, instrumented).expect("write allocator-instrumented LLVM");
    let order_values = order
        .map(|order| {
            order
                .iter()
                .map(usize::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_else(|| "0".to_owned());
    let prefix = format!(
        "#ifndef EXPECTED_ALLOCATIONS\n#define EXPECTED_ALLOCATIONS {expected}\n#endif\n\
         #define CHECK_ORDER {}\nstatic const int release_order[] = {{{order_values}}};\n",
        u8::from(order.is_some())
    );
    fs::write(
        counter,
        prefix
            + r#"
#include <stdlib.h>
#include <assert.h>
static void *live[EXPECTED_ALLOCATIONS];
static int allocations, releases;
void *counted_malloc(size_t size) {
    assert(allocations < EXPECTED_ALLOCATIONS);
    void *pointer = malloc(size);
    assert(pointer);
    live[allocations++] = pointer;
    return pointer;
}
void counted_free(void *pointer) {
    assert(pointer);
    for (int i = 0; i < allocations; ++i) {
        if (live[i] == pointer) {
            live[i] = 0;
            if (CHECK_ORDER) assert(i == release_order[releases]);
            ++releases;
            free(pointer);
            return;
        }
    }
    /* An untracked or already-freed pointer cannot mask a leaked descendant. */
    abort();
}
__attribute__((destructor)) static void verify_counts(void) {
    assert(allocations == EXPECTED_ALLOCATIONS);
    assert(releases == EXPECTED_ALLOCATIONS);
    for (int i = 0; i < allocations; ++i) assert(!live[i]);
}
"#,
    )
    .expect("write allocator identity counter");
}

/// Keep exact binary argv as well as readable commands; UTF-8 quoting must not
/// change paths. Normal counter callers retain their existing temporary lifetime.
fn counted_output(command: &mut Command, evidence: Option<&std::path::Path>, name: &str) -> Output {
    if let Some(directory) = evidence {
        let mut argv = Vec::new();
        for argument in std::iter::once(command.get_program()).chain(command.get_args()) {
            argv.extend_from_slice(argument.as_encoded_bytes());
            argv.push(0);
        }
        fs::write(directory.join(format!("{name}.argv.nul")), argv).unwrap();
        fs::write(
            directory.join(format!("{name}.command.txt")),
            format!("{command:?}\n"),
        )
        .unwrap();
        fs::write(
            directory.join(format!("{name}.cwd")),
            std::env::current_dir()
                .unwrap()
                .as_os_str()
                .as_encoded_bytes(),
        )
        .unwrap();
    }
    let result = command.output();
    if let Some(directory) = evidence {
        match &result {
            Ok(output) => {
                fs::write(directory.join(format!("{name}.stdout")), &output.stdout).unwrap();
                fs::write(directory.join(format!("{name}.stderr")), &output.stderr).unwrap();
                fs::write(
                    directory.join(format!("{name}.status")),
                    format!("{:?}\n", output.status),
                )
                .unwrap();
            }
            Err(error) => {
                fs::write(
                    directory.join(format!("{name}.status")),
                    format!("spawn failed: {error}\n"),
                )
                .unwrap();
            }
        }
    }
    result.expect("counter child must launch; retained callers preserve its evidence")
}

pub(crate) mod abort_output_tests {
    //! SPEC-0355: Guide v0.46 abort output contract on real native executables.
    use super::super::emit_link_and_run;
    use std::os::unix::process::ExitStatusExt;

    /// Runs `entry` and checks stdout, the exact two-line stderr report and SIGABRT.
    fn assert_abort(case: &str, source: &str, stdout: &str, message: &str, at: &str) {
        let name = format!("{case}.ko");
        let run = emit_link_and_run(&name, source, "entry");
        assert_eq!(run.status.signal(), Some(6), "{case}: {run:?}");
        assert_eq!(String::from_utf8_lossy(&run.stdout), stdout, "{case}");
        let (line, column) = position(source, at);
        assert_eq!(
            String::from_utf8_lossy(&run.stderr),
            format!("abort: {message}\n  at {name}:{line}:{column}\n"),
            "{case}"
        );
    }

    /// 1-based line and Unicode-scalar column of the unique `at` text.
    fn position(source: &str, at: &str) -> (usize, usize) {
        assert_eq!(source.matches(at).count(), 1, "unique anchor {at:?}");
        let offset = source.find(at).unwrap();
        let before = &source[..offset];
        let line = before.matches('\n').count() + 1;
        let line_start = before.rfind('\n').map_or(0, |index| index + 1);
        (line, source[line_start..offset].chars().count() + 1)
    }

    #[test]
    fn error_writes_its_message_verbatim_after_flushed_stdout() {
        assert_abort(
            "error-message",
            "fun entry(): Unit {\n  println(\"before\")\n  /* 界 */ error(\"boom 界 \\\"quoted\\\"\")\n}\n",
            "before\n",
            "boom 界 \"quoted\"",
            "error(",
        );
    }

    #[test]
    fn immediate_lambda_native_abort_does_not_unwind_the_capture() {
        assert_abort(
            "immediate-lambda-abort",
            r#"
class Marker(val label: String) {
    deinit() { println(label) }
}
fun entry(): Unit {
    val owner = Marker("immediate stop".clone())
    (move { -> println("inside"); error(owner.label) })()
    println("unexpected continuation")
}
"#,
            "inside\n",
            "immediate stop",
            "error(",
        );
    }

    #[test]
    fn named_nothing_call_enters_the_callee_and_aborts_during_an_argument_prefix() {
        let check = || {
            assert_abort(
                "named-nothing-prefix",
                r#"
class Ticket { deinit() { println("unexpected drop") } }
fun prefix(): Ticket { println("prefix"); return Ticket() }
fun stop(): Nothing { println("entered stop"); error("from stop") }
fun suffix(): Int { println("unexpected suffix"); return 1 }
fun dormant(own ticket: Ticket, middle: Int, last: Int): Unit { println("unexpected dispatch") }
fun entry(): Unit { dormant(prefix(), stop(), suffix()) }
"#,
                "prefix\nentered stop\n",
                "from stop",
                "error(",
            )
        };
        check();
        // SPEC-0397 retires the legacy function-value fallback; the refinement layer is
        // the only lowering route for an indirect `Nothing` call.
    }

    #[test]
    fn named_nothing_method_evaluates_its_receiver_before_its_arguments() {
        assert_abort(
            "named-nothing-method",
            r#"
class Worker {
    deinit() { println("unexpected drop") }
    fun stop(own value: Int): Nothing { println("entered method"); error("method stop") }
}
fun worker(): Worker { println("receiver"); return Worker() }
fun argument(): Int { println("argument"); return 1 }
fun entry(): Unit { worker().stop(argument()); println("unexpected continuation") }
"#,
            "receiver\nargument\nentered method\n",
            "method stop",
            "error(",
        );
    }

    #[test]
    fn indirect_nothing_function_pointer_has_no_normal_continuation() {
        let check = || {
            assert_abort(
                "indirect-nothing-pointer",
                r#"
fun entry(): Unit {
    val stop: () -> Nothing = { println("pointer"); error("pointer stop") }
    stop()
    println("unexpected continuation")
}
"#,
                "pointer\n",
                "pointer stop",
                "error(",
            );
        };
        check();
        // SPEC-0397 retires the legacy function-value fallback; the refinement layer is
        // the only lowering route for an indirect `Nothing` call.
    }

    #[test]
    fn indirect_nothing_capturing_closure_has_no_normal_continuation() {
        assert_abort(
            "indirect-nothing-capture",
            r#"
fun entry(): Unit {
    val message = "captured stop"
    val stop: () -> Nothing = { println("capture"); error(message) }
    stop()
    println("unexpected continuation")
}
"#,
            "capture\n",
            "captured stop",
            "error(",
        );
    }

    #[test]
    fn indirect_nothing_borrowed_callback_has_no_normal_continuation() {
        assert_abort(
            "indirect-nothing-callback",
            r#"
fun invoke(stop: () -> Nothing): Int {
    println("callback")
    stop()
}
fun entry(): Unit {
    val stop: () -> Nothing = { error("callback stop") }
    val result = invoke(stop)
    println("unexpected continuation")
}
"#,
            "callback\n",
            "callback stop",
            "error(",
        );
    }

    #[test]
    fn indirect_nothing_while_keeps_borrowed_operands_off_the_bypass() {
        assert_indirect_nothing_while_bypass(r#"stop("inner")"#);
        assert_indirect_nothing_while_bypass(r#"sink("outer", stop("inner"))"#);
    }

    #[test]
    fn indirect_nothing_container_prefix_keeps_size_loan_off_the_bypass() {
        assert_indirect_nothing_while_bypass(r#"val xs = List<Int>(1, stop("inner"))"#);
    }

    #[test]
    fn indirect_nothing_map_prefix_keeps_key_and_receiver_loans_off_the_bypass() {
        assert_indirect_nothing_while_bypass(
            r#"val m = mapOf<String, String>(); m.withValue("key", stop("inner"))"#,
        );
    }

    fn assert_indirect_nothing_while_bypass(body: &str) {
        let source = format!(
            r#"
fun sink(outer: String, inner: Int): Unit {{ println("unexpected sink") }}
fun work(flag: Boolean): Unit {{
    val stop: (borrow String) -> Nothing = {{ text -> error(text) }}
    while (flag) {{ {body} }}
    return
}}
fun entry(): Unit {{ work(false); println("done") }}
"#
        );
        super::super::boxed_enum_tests::assert_success(
            &emit_link_and_run("indirect-nothing-while-bypass.ko", &source, "entry"),
            b"done\n",
        );
    }

    #[test]
    fn null_assertion_points_at_the_asserted_expression() {
        assert_abort(
            "null-assertion",
            "class Node(val item: Int)\nfun take(own node: Node): Unit {}\nfun entry(): Unit {\n  val node: Node? = null\n  take(node!!)\n}\n",
            "",
            "null assertion failed",
            "node!!",
        );
    }

    #[test]
    fn checked_arithmetic_names_the_failed_operator() {
        let prelude = "fun one(): Int = 1\nfun zero(): Int = 0\nfun minusOne(): Int = -1\n";
        for (case, expression, message) in [
            ("add", "2147483647 + one()", "integer overflow in +"),
            (
                "subtract",
                "-2147483647 - one() - one()",
                "integer overflow in -",
            ),
            (
                "multiply",
                "1073741824 * (one() + one())",
                "integer overflow in *",
            ),
            ("divide-zero", "10 / zero()", "division by zero"),
            ("remainder-zero", "10 % zero()", "division by zero"),
            (
                "divide-overflow",
                "(-2147483647 - one()) / minusOne()",
                "integer overflow in /",
            ),
        ] {
            let source = format!(
                "{prelude}fun entry(): Unit {{\n  val result = {expression}\n  println(\"unreachable\")\n}}\n"
            );
            let operator_line = source
                .lines()
                .position(|line| line.contains("val result"))
                .unwrap();
            let run = emit_link_and_run(&format!("{case}.ko"), &source, "entry");
            assert_eq!(run.status.signal(), Some(6), "{case}: {run:?}");
            assert!(run.stdout.is_empty(), "{case}");
            let stderr = String::from_utf8_lossy(&run.stderr).into_owned();
            let expected_prefix =
                format!("abort: {message}\n  at {case}.ko:{}:", operator_line + 1);
            assert!(stderr.starts_with(&expected_prefix), "{case}: {stderr:?}");
            assert!(
                stderr.ends_with('\n') && stderr.lines().count() == 2,
                "{case}: {stderr:?}"
            );
        }
    }

    #[test]
    fn checked_conversion_names_the_target_type() {
        assert_abort(
            "conversion",
            "fun wide(): Int = 300\nfun entry(): Unit {\n  val narrow = wide().toByte()\n}\n",
            "",
            "value out of range for Byte",
            "wide().toByte()",
        );
    }

    #[test]
    fn list_index_reports_the_index_and_size() {
        for (case, index, text) in [
            ("index-beyond", "5", "index 5 out of bounds for size 3"),
            ("index-negative", "-1", "index -1 out of bounds for size 3"),
        ] {
            let source = format!(
                "fun pick(): Int = {index}\nfun entry(): Unit {{\n  val items = listOf(1, 2, 3)\n  val item = items[pick()]\n}}\n"
            );
            assert_abort(case, &source, "", text, "items[pick()]");
        }
    }

    #[test]
    fn collection_and_map_aborts_use_the_guide_text() {
        assert_abort(
            "list-empty",
            "fun entry(): Unit {\n  var items = mutableListOf<Int>()\n  val last = items.removeLast()\n}\n",
            "",
            "list is empty",
            "items.removeLast()",
        );
        assert_abort(
            "map-assert",
            "fun entry(): Unit {\n  val ages = mutableMapOf<Int, Int>()\n  val age = ages.get(3)!!\n}\n",
            "",
            "null assertion failed",
            "ages.get(3)!!",
        );
    }
}

#[test]
fn immediate_lambda_native_plain_and_grouped() {
    let source = r#"fun plain(): Unit = { -> println("plain") }()
fun entry(): Unit {
    plain()
    (({ -> println("grouped") }))()
    val text = "shared String".clone()
    ({ -> println(text) })()
}
"#;
    assert_success(
        &emit_link_and_run("immediate-lambda.ko", source, "entry"),
        b"plain\ngrouped\nshared String\n",
    );
}

#[test]
fn immediate_lambda_native_captures_retire_at_call_return() {
    let source = r#"class Marker(val label: String) {
    deinit() { println(label) }
}
fun shared(): Unit {
    val owner = Marker("shared drop".clone())
    ({ -> println(owner.label); println("shared body") })()
    println("shared returned")
}
fun moved(): Unit {
    val owner = Marker("moved drop".clone())
    (move { -> println(owner.label); println("moved body") })()
    println("moved returned")
}
fun entry(): Unit { shared(); moved() }
"#;
    assert_success(
        &emit_link_and_run("immediate-lambda-captures.ko", source, "entry"),
        b"shared drop\nshared body\nshared returned\nshared drop\nmoved drop\nmoved body\nmoved drop\nmoved returned\n",
    );
}

#[test]
fn box_value_copy_and_synchronous_borrow_preserve_payload_and_release_order() {
    use crate::ssa::model::{EntityId, LoanKind, Operation};
    use lang_frontend::name_resolution::SymbolKind;
    let source = r#"
value class Count(val n: Int)
value class Note(val message: String)
fun printNote(note: Note): Unit { println(note.message) }
enum class Expr { Num(n: Int), Add(left: Box<Expr>, right: Box<Expr>) }
fun printTree(tree: Expr): Unit { println("recursive node") }
fun entry(): Unit {
    val count = Box(Count(13))
    val copied = (count.value)
    if (copied.n == 13) { println("box copy") }
    val fresh = (Box(Count(29))).value
    if (fresh.n == 29) { println("temporary copy") }
    val note = Box(Note("owned"))
    printNote((note.value))
    printNote(note.value)
    printNote(Box(Note("temporary")).value)
    val tree = Box(Expr.Add(Box(Expr.Num(1)), Box(Expr.Num(2))))
    printTree(tree.value)
    println("box loans")
}
"#;
    let unit = unit_source::UnitSource::analyze("box-value.ko", source)
        .expect("the frontend validates the exact Box payload place");
    let (program, entry) = unit
        .lower_entry(unit.declaration("entry", SymbolKind::Function))
        .expect("owned Box payload places lower without transferring their owners");
    let function = program
        .module(entry.module())
        .unwrap()
        .function(entry)
        .unwrap();
    let places = function
        .instructions
        .iter()
        .filter_map(
            |instruction| match (&instruction.operation, instruction.results.as_slice()) {
                (Operation::HeapPayloadPlace { .. }, [EntityId::Place(place)]) => Some(*place),
                _ => None,
            },
        )
        .collect::<Vec<_>>();
    assert_eq!(places.len(), 6);
    assert_eq!(
        function
            .instructions
            .iter()
            .filter(|instruction| {
                matches!(instruction.operation,
                Operation::BorrowBegin { place, kind: LoanKind::Shared } if places.contains(&place))
            })
            .count(),
        4
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let run = run_counted_allocations_in_order(&llvm, &[0, 1, 2, 3, 5, 4, 6]);
    assert_success(
        &run,
        b"box copy\ntemporary copy\nowned\nowned\ntemporary\nrecursive node\nbox loans\n",
    );
}

#[test]
fn borrowed_box_value_reborrows_for_calls_and_copies_only_the_payload() {
    use crate::ssa::model::{EntityId, Operation};
    use lang_frontend::name_resolution::SymbolKind;
    let source = r#"
class Guard(val id: Int) { deinit() { println("drop") } }
value class Item(val guard: Guard, val number: Int)
value class Point(val n: Int)
fun inspect(item: Item): Unit { if (item.number == 17) { println("item") } }
fun relay(boxed: Box<Item>): Unit {
    inspect((boxed).value)
    inspect(boxed.value)
}
fun copyPoint(boxed: Box<Point>): Point = boxed.value
fun entry(): Unit {
    val point = Box(Point(13))
    val copied = copyPoint(point)
    val original = point.unbox()
    if (copied.n == 13 && original.n == 13) { println("copy") }
    val boxed = Box(Item(Guard(1), 17))
    relay(boxed)
    println("returned")
    val item = boxed.unbox()
    inspect(item)
    println("done")
}
"#;
    let unit = unit_source::UnitSource::analyze("borrowed-box-value.ko", source).unwrap();
    let (program, entry) = unit
        .lower_entry(unit.declaration("entry", SymbolKind::Function))
        .expect("a shared Box parameter can lend its payload without moving the handle");
    let mut projections = 0;
    for function in &program.module(entry.module()).unwrap().functions {
        for instruction in &function.instructions {
            if let Operation::SharedHeapPayloadLoan { source } = instruction.operation {
                assert_eq!(function.blocks[0].parameters, [EntityId::Loan(source)]);
                projections += 1;
            }
        }
    }
    assert_eq!(projections, 3);
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    // Only the caller's unbox operations free the two shells. Guard stays in the extracted Item.
    let run = run_counted_allocations_in_order(&llvm, &[0, 2, 1]);
    assert_success(&run, b"copy\nitem\nitem\nreturned\nitem\ndone\ndrop\n");
}

#[test]
fn box_unbox_releases_only_the_shell_and_delivers_the_payload() {
    let source = r#"
value class Point(val x: Int)
class Guard(val code: Int) { deinit() { println("drop") } }
value class Item(val guard: Guard)
fun recover(own boxed: Box<Item>): Item = (boxed).unbox()
fun take(own item: Item): Unit { println("owned") }
fun entry(): Unit {
    val guard = Guard(1)
    val item = Item(guard)
    val boxed = Box(item)
    val point: Point = (Box(Point(17))).unbox()
    val extracted = recover(boxed)
    if (point.x == 17) { println("copyable") }
    take(extracted)
}
"#;
    let llvm = lower_to_llvm("box-unbox-release-order.ko", source);
    // Allocated in order: Guard, Item Box shell, Point Box shell.
    // The two unboxes release the shells before take drops the transferred Guard.
    let run = run_counted_allocations_in_order(&llvm, &[2, 1, 0]);
    assert_success(&run, b"copyable\nowned\ndrop\n");
}

#[test]
fn box_unbox_moves_recursive_enum_children_out_of_the_outer_box() {
    let source = format!(
        "{RECURSIVE_DECLARATIONS}\nfun entry(): Unit {{\n\
         val tree = makePair()\n\
         val extracted: Expr = tree.unbox()\n\
         takeInline(extracted)\n\
         }}"
    );
    let llvm = lower_to_llvm("box-unbox-recursive.ko", &source);
    // Both child Boxes remain owned by the extracted enum until takeInline drops it.
    let run = run_counted_allocations_in_order(&llvm, &[2, 1, 0]);
    assert_success(&run, b"inline-tree\n");
}

#[test]
fn narrowed_nullable_value_class_destructuring_runs_natively_with_exact_drops() {
    let source = r#"
class Guard(val id: Int) { deinit() { println("drop:${this.id}") } }
value class PairEntry(val key: String, val guard: Guard)
fun makeEntry(flag: Boolean): PairEntry? {
    if (flag) { return PairEntry("k1", Guard(10)) }
    return null
}
fun entry(): Unit {
    val maybe = makeEntry(true)
    if (maybe != null) {
        val (key, guard) = maybe
        println("got:${key}:${guard.id}")
    }
    println("after")
}
"#;
    let run = emit_link_and_run("narrowed-value-destructure.ko", source, "entry");
    assert_success(&run, b"got:k1:10\ndrop:10\nafter\n");
}

#[test]
fn narrowed_nullable_box_unbox_and_generic_recursive_box_node_run_natively() {
    let source = r#"
class Guard(val id: Int) { deinit() { println("drop:${this.id}") } }
value class BoxNode<T>(val value: T, val next: Box<BoxNode<T>>?)
class BoxStack<T>(var head: Box<BoxNode<T>>?) {
    inout fun push(own item: T): Unit {
        val oldHead = replace(&this.head, null)
        this.head = Box(BoxNode(item, oldHead))
    }
    inout fun pop(): T? {
        val oldHead = replace(&this.head, null)
        if (oldHead == null) return null
        val (value, next) = oldHead.unbox()
        this.head = next
        return value
    }
}
fun entry(): Unit {
    var stack: BoxStack<Guard> = BoxStack(null)
    stack.push(Guard(1))
    stack.push(Guard(2))
    val top = stack.pop()
    if (top != null) { println("top:${top.id}") }
    println("done")
}
"#;
    let run = emit_link_and_run("narrowed-box-unbox-generic.ko", source, "entry");
    assert_success(&run, b"top:2\ndone\ndrop:2\ndrop:1\n");
}

#[test]
fn box_value_borrow_method_receiver_works_for_param_and_recursive_enum_when() {
    let source = r#"
enum class Expr {
    Num(v: Int),
    Add(left: Box<Expr>, right: Box<Expr>);
    borrow fun eval(): Int = when (this) {
        is Num -> v
        is Add -> left.value.eval() + right.value.eval()
    }
}
fun evalBox(b: Box<Expr>): Int = b.value.eval()
fun entry(): Unit {
    val tree = Box(Expr.Add(Box(Expr.Num(13)), Box(Expr.Num(29))))
    println("${evalBox(tree)}:${tree.value.eval()}")
}
"#;
    let run = emit_link_and_run("box-value-method-receiver.ko", source, "entry");
    assert_success(&run, b"42:42\n");
}

#[test]
fn generic_class_nullable_element_mutable_list_field_runs_natively_with_exact_drops() {
    let source = r#"
class Guard(val id: Int) { deinit() { println("drop:${this.id}") } }
class SlotBox<T>(var slots: MutableList<T?>) {
    inout fun initSlots(n: Int): Unit {
        var i = 0
        while (i < n) {
            this.slots.add(null)
            i = i + 1
        }
    }
    inout fun put(idx: Int, own item: T): T? = replace(&this.slots[idx], item)
    inout fun take(idx: Int): T? = replace(&this.slots[idx], null)
}
fun entry(): Unit {
    var ints: SlotBox<Int> = SlotBox(mutableListOf())
    ints.initSlots(2)
    ints.put(0, 42)
    val gotInt = ints.take(0)
    if (gotInt != null) { println("int:${gotInt}") }

    var guards: SlotBox<Guard> = SlotBox(mutableListOf())
    guards.initSlots(2)
    guards.put(0, Guard(1))
    guards.put(1, Guard(2))
    val old0 = guards.put(0, Guard(3))
    if (old0 != null) { println("old:${old0.id}") }
    println("done")
}
"#;
    let run = emit_link_and_run("generic-nullable-list-field.ko", source, "entry");
    assert_success(&run, b"int:42\nold:1\ndone\ndrop:1\ndrop:2\ndrop:3\n");
}

#[test]
fn map_remove_with_sibling_element_field_key_runs_natively() {
    let source = r#"
class Entry(var key: String, var value: Int)
value class ValueEntry(val key: String, val value: Int)
class Cache(
    var nodes: MutableList<Entry>,
    var entries: MutableList<ValueEntry>,
    var index: MutableMap<String, Int>,
    var tail: Int
) {
    inout fun add(own k: String, v: Int): Unit {
        val idx = this.nodes.size
        this.index[k.clone()] = idx
        this.entries.add(ValueEntry(k.clone(), v))
        this.nodes.add(Entry(k, v))
        this.tail = idx
    }
    inout fun evictTail(): Int {
        val removed = this.index.remove(this.nodes[this.tail].key)
        return removed ?: -1
    }
    inout fun evictValueAt(i: Int): Int {
        val removed = this.index.remove(this.entries[i].key)
        return removed ?: -1
    }
}
fun entry(): Unit {
    var cache = Cache(mutableListOf(), mutableListOf(), mutableMapOf(), -1)
    cache.add("alpha", 10)
    cache.add("beta", 20)
    val ev1 = cache.evictTail()
    val ev2 = cache.evictValueAt(0)
    val a = cache.index["alpha"] ?: -1
    val b = cache.index["beta"] ?: -1
    println("${ev1}:${ev2}:${a}:${b}")
}
"#;
    let run = emit_link_and_run("map-remove-sibling-element-field.ko", source, "entry");
    assert_success(&run, b"1:0:-1:-1\n");
}
