use crate::test_support::diagnostics::assert_diagnostic;
#[path = "native_entry_tests.rs"]
mod entry_tests;

#[path = "native_rc_share_chain_tests.rs"]
mod rc_share_chain_tests;

#[path = "native_runtime_constructor_tests.rs"]
pub(crate) mod runtime_constructor_tests;

#[allow(unused_imports)]
pub(crate) use string_length_tests::field_replace_tests;

#[allow(unused_imports)]
pub(crate) use runtime_constructor_tests::root_primitive_tests;

#[path = "native_return_control_tests.rs"]
pub(crate) mod return_control_tests;

#[path = "native_string_length_tests.rs"]
pub(crate) mod string_length_tests;

#[allow(unused_imports)]
pub(crate) use scalar_joint_tests::string_clone_tests;

#[path = "native_numeric_literal_tests.rs"]
pub(crate) mod numeric_literal_tests;

#[path = "native_scalar_joint_tests.rs"]
pub(crate) mod scalar_joint_tests;

#[allow(unused_imports)]
pub(crate) use string_length_tests::constant_tests;

#[allow(unused_imports)]
pub(crate) use numeric_literal_tests::non_null_assertion_tests;

#[allow(unused_imports)]
pub(crate) use boxed_enum_tests::abort_output_tests;

#[path = "native_sequential_for_tests.rs"]
pub(crate) mod sequential_for_tests;

#[path = "native_boxed_enum_tests.rs"]
pub(crate) mod boxed_enum_tests;

#[path = "native_map_tests.rs"]
mod map_tests;

#[allow(unused_imports)]
pub(crate) use numeric_literal_tests::map_sibling_route_tests;

#[path = "native_ordered_map_tests.rs"]
pub(crate) mod ordered_map_tests;

#[path = "native_borrow_result_tests.rs"]
pub(crate) mod borrow_result_tests;

use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

use lang_frontend::{
    diagnostic::DiagnosticDetail, lexer::lex, name_resolution::SymbolKind, parser::parse_file,
    source::SourceMap, type_checking::standard_environments,
};

use super::{NativeObjectErrorKind, NativeUnitEntry};
use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
use crate::{
    llvm::{
        LlvmAdapterError,
        layout::{LayoutFailure, LayoutQuantity, TargetLayoutError},
    },
    native::map_backend_error,
    ssa::model::{Program, SsaTypeKind, TypeOrigin},
};

static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

pub(crate) struct TestDirectory(PathBuf);

impl TestDirectory {
    pub(crate) fn create() -> Self {
        let path = std::env::temp_dir().join(format!(
            "koven-native-facade-test-{}-{}",
            std::process::id(),
            NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).expect("test directory must be creatable");
        Self(path)
    }

    pub(crate) fn snapshot(&self) -> std::collections::BTreeMap<String, Vec<u8>> {
        fs::read_dir(&self.0)
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                (
                    entry.file_name().into_string().unwrap(),
                    fs::read(entry.path()).unwrap(),
                )
            })
            .collect()
    }

    pub(crate) fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("owned test directory must be removable");
    }
}

pub(crate) fn emit_link_and_run(source_name: &str, text: &str, entry_name: &str) -> Output {
    let analysis = UnitSource::analyze(source_name, text)
        .expect("original source must pass strict Unit admission");
    analysis.assert_frontend_clean();

    let directory = TestDirectory::create();
    let object = directory.join("program.o");
    let executable = directory.join("program");
    analysis
        .emit(
            analysis.declaration(entry_name, SymbolKind::Function),
            &object,
        )
        .expect("accepted source must emit a native object");
    let linked = Command::new(crate::test_support::clang())
        .arg(&object)
        .arg("-o")
        .arg(&executable)
        .output()
        .expect("system clang must launch");
    assert!(linked.status.success(), "{linked:?}");
    Command::new(&executable)
        .output()
        .expect("linked executable must launch")
}

#[test]
fn long_interpolation_grows_one_accumulator_geometrically() {
    for (fragments, growth_allocations) in [(32, 6), (64, 7)] {
        let parts = "${fragment}".repeat(fragments);
        let source = format!(
            r#"fun assemble(fragment: String): String = "{parts}"
fun entry(): Unit {{
    val fragment = "é".clone()
    println(assemble(fragment))
    println(assemble(""))
}}"#
        );
        let analysis = UnitSource::analyze("long-interpolation.ko", &source)
            .expect("long dynamic interpolation passes frontend admission");
        let (program, entry) = analysis
            .lower_entry(analysis.declaration("entry", SymbolKind::Function))
            .expect("long dynamic interpolation lowers");
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        // One allocation for the source, then one per doubled accumulator capacity.
        // The all-empty call must allocate nothing.
        let run = boxed_enum_tests::run_counted_allocations(&llvm, 1 + growth_allocations);
        let expected = format!("{}\n\n", "é".repeat(fragments));
        boxed_enum_tests::assert_success(&run, expected.as_bytes());
    }
}

#[test]
fn standard_println_links_and_writes_exact_utf8_stdout() {
    let analysis = UnitSource::analyze(
        "println-entry.ko",
        "fun output(): Unit { if (true) { println(\"Hello, World!\") }\nif (true) { println(\"你好\") } }",
    ).expect("original source must pass strict Unit admission");
    analysis.assert_frontend_clean();
    let directory = TestDirectory::create();
    let object = directory.join("println.o");
    let executable = directory.join("println");
    analysis
        .emit(
            analysis.declaration("output", SymbolKind::Function),
            &object,
        )
        .expect("standard println must emit an object");
    let linked = Command::new(crate::test_support::clang())
        .arg(&object)
        .arg("-o")
        .arg(&executable)
        .output()
        .expect("system clang must launch");
    assert!(linked.status.success(), "{linked:?}");
    let run = Command::new(&executable)
        .output()
        .expect("linked executable must launch");
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, "Hello, World!\n你好\n".as_bytes());
    assert!(run.stderr.is_empty(), "{run:?}");

    let unsupported = UnitSource::analyze(
        "interpolated-println.ko",
        "fun output(): Unit { println(\"${1.0}\") }",
    )
    .expect("original source must pass strict Unit admission");
    let rejected = directory.join("interpolated-println.o");
    let error = unsupported
        .emit(
            unsupported.declaration("output", SymbolKind::Function),
            &rejected,
        )
        .expect_err("interpolated println must fail before writing an object");
    assert_eq!(error.kind(), NativeObjectErrorKind::UnsupportedSource);
    assert!(!rejected.exists());
}

#[test]
fn dynamic_strings_cross_borrow_value_and_return_boundaries_with_exact_bytes() {
    let (run, routes) = crate::ssa::observe_routing(|| {
        emit_link_and_run(
            "dynamic-string.ko",
            r#"fun borrowLine(text: String): Unit { println(text) }
        fun takeAndReturn(own text: String): String = text
        fun makeDynamic(): String = "前\0" + "后"
        fun stringEntry(): Unit {
            val emptyOutput = println("")
            val left = "A"
            val borrowed = borrowLine(left)
            val returned = takeAndReturn("B")
            val joined = left + returned
            val joinedOutput = println(joined + "你好\0!")
            if (joined == "AB") { println("equal") }
            if (joined != "AC") { println("different") }
            val dynamicOutput = println(makeDynamic())
            val leftOutput = println(left)
        }"#,
            "stringEntry",
        )
    });
    assert!(
        routes.iter().any(|name| name.contains(".makeDynamic.d")),
        "{routes:?}"
    );

    assert!(run.status.success(), "{run:?}");
    assert_eq!(
        run.stdout,
        b"\nA\nAB\xe4\xbd\xa0\xe5\xa5\xbd\0!\nequal\ndifferent\n\xe5\x89\x8d\0\xe5\x90\x8e\nA\n"
    );
    assert!(run.stderr.is_empty(), "{run:?}");
}

#[test]
fn nested_string_owners_survive_normal_path_and_clean_up_on_early_return() {
    let run = emit_link_and_run(
        "nested-string-owners.ko",
        r#"value class Packet(val text: String)
        class Holder(val text: String)
        enum class Choice { Text(text: String), Empty }
        fun inspect(text: String): Unit { println(text) }
        fun exercise(early: Boolean): Unit {
            val packet = Packet("value")
            val holder = Holder("class")
            val choice: Choice = Choice.Text("enum")
            val boxed = Box(Packet("box"))
            val shared = Rc("rc")
            val retained = shared.share()
            if (early) return
            val normal = println("normal")
            val sharedRead = inspect(shared.value)
            val retainedRead = inspect(retained.value)
        }
        fun ownerEntry(): Unit {
            val early = exercise(true)
            val normal = exercise(false)
        }"#,
        "ownerEntry",
    );

    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, b"normal\nrc\nrc\n");
    assert!(run.stderr.is_empty(), "{run:?}");
}

#[test]
fn string_containers_clean_up_on_normal_path_and_early_return() {
    let run = emit_link_and_run(
        "string-containers.ko",
        r#"fun holdContainers(early: Boolean): Unit {
            val array = arrayOf<String>("array", "数组")
            val list = listOf<String>("list", "\0")
            val mutable = mutableListOf<String>("mutable")
            if (early) return
            val reached = println("containers")
        }
        fun containerEntry(): Unit {
            val early = holdContainers(true)
            val normal = holdContainers(false)
        }"#,
        "containerEntry",
    );

    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, b"containers\n");
    assert!(run.stderr.is_empty(), "{run:?}");
}

#[test]
fn int_container_construction_links_and_runs_with_size_t_header() {
    let run = emit_link_and_run(
        "int-container-header.ko",
        "fun containerEntry(): Unit {\n val values = arrayOf<Int>(1, 2)\n val reached = println(\"done\")\n }",
        "containerEntry",
    );

    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, b"done\n");
    assert!(run.stderr.is_empty(), "{run:?}");
}

#[test]
fn named_construction_inputs_are_not_forwarded_after_value_delivery() {
    let run = emit_link_and_run(
        "named-construction-inputs.ko",
        r#"class Holder(val text: String)
        fun hold(early: Boolean): Unit {
            val field = "field"
            val holder = Holder(field)
            val element = "element"
            val array = arrayOf<String>(element)
            if (early) return
            val reached = println("done")
        }
        fun entry(): Unit {
            val early = hold(true)
            val normal = hold(false)
        }"#,
        "entry",
    );

    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, b"done\n");
    assert!(run.stderr.is_empty(), "{run:?}");
}

#[test]
fn construction_inputs_survive_later_operand_branches() {
    let run = emit_link_and_run(
        "construction-input-branch.ko",
        r#"class Holder(val text: String, val number: Int)
        fun hold(flag: Boolean): Unit {
            val text = "field"
            val holder = Holder(text, if (flag) { 1 } else { 2 })
            val element = "element"
            val array = arrayOf<String>(element, if (flag) { "left" } else { "right" })
            if (holder.number == 0) { error("bad holder") }
        }
        fun entry(): Unit {
            val first = hold(true)
            val second = hold(false)
        }"#,
        "entry",
    );

    assert!(run.status.success(), "{run:?}");
    assert!(run.stdout.is_empty(), "{run:?}");
    assert!(run.stderr.is_empty(), "{run:?}");
}

#[test]
fn copyable_construction_result_keeps_its_source_binding() {
    let run = emit_link_and_run(
        "copyable-construction-source.ko",
        r#"class Holder(val number: Int)
        fun source(flag: Boolean): Int {
            val number = 7
            val holder = Holder(if (flag) { number } else { number })
            return number
        }
        fun entry(): Unit {
            if (source(true) != 7) { error("bad true branch") }
            if (source(false) != 7) { error("bad false branch") }
        }"#,
        "entry",
    );

    assert!(run.status.success(), "{run:?}");
    assert!(run.stdout.is_empty(), "{run:?}");
    assert!(run.stderr.is_empty(), "{run:?}");
}

#[test]
fn construction_inputs_drop_when_later_operand_returns() {
    let run = emit_link_and_run(
        "construction-input-return.ko",
        r#"class Holder(val text: String, val number: Int)
        fun hold(flag: Boolean): Unit {
            val text = "field"
            val holder = Holder(text, if (flag) { return } else { 1 })
            val element = "element"
            val array = arrayOf<String>(element, if (flag) { return } else { "last" })
        }
        fun entry(): Unit {
            val first = hold(true)
            val second = hold(false)
        }"#,
        "entry",
    );

    assert!(run.status.success(), "{run:?}");
    assert!(run.stdout.is_empty(), "{run:?}");
    assert!(run.stderr.is_empty(), "{run:?}");
}

#[test]
fn move_closure_drops_or_invokes_its_owned_string_capture_once() {
    let run = emit_link_and_run(
        "string-move-closure.ko",
        r#"fun holdCapture(early: Boolean): Unit {
            val text = "captured"
            val action = move { println(text) }
            if (early) return
            val invoked = action()
        }
        fun closureEntry(): Unit {
            val early = holdCapture(true)
            val normal = holdCapture(false)
        }"#,
        "closureEntry",
    );

    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, b"captured\n");
    assert!(run.stderr.is_empty(), "{run:?}");
}

#[test]
fn move_only_rc_payload_borrow_call_links_runs_and_releases_once() {
    let analysis = UnitSource::analyze(
        "borrow-call.ko",
        "class Resource {}\n\
         fun inspect(resource: Resource): Unit {}\n\
         fun borrowEntry(): Unit {\n\
             val owner = Rc(Resource())\n\
             val inspected = inspect(owner.value)\n\
             val retained = owner.share()\n\
         }",
    )
    .expect("original source must pass strict Unit admission");
    analysis.assert_frontend_clean();
    let directory = TestDirectory::create();
    let object = directory.join("borrow-call.o");
    let executable = directory.join("borrow-call");
    analysis
        .emit(
            analysis.declaration("borrowEntry", SymbolKind::Function),
            &object,
        )
        .expect("MoveOnly Rc payload Borrow must emit an object");
    let linked = Command::new(crate::test_support::clang())
        .arg(&object)
        .arg("-o")
        .arg(&executable)
        .output()
        .expect("system clang must launch");
    assert!(linked.status.success(), "{linked:?}");
    let run = Command::new(&executable)
        .output()
        .expect("linked Borrow executable must launch");
    assert!(run.status.success(), "{run:?}");
    assert!(run.stdout.is_empty(), "{run:?}");
    assert!(run.stderr.is_empty(), "{run:?}");
}

#[test]
fn nullable_class_box_and_rc_sources_link_run_and_release() {
    let analysis = UnitSource::analyze(
        "nullable-owners.ko",
        "class Node {}\n\
         value class Token(val item: Int)\n\
         fun observeNode(node: Node): Unit {}\n\
         fun observeBox(boxed: Box<Token>): Unit {}\n\
         fun inspectNode(own node: Node?): Unit {\n\
             if (node != null) { observeNode(node) }\n\
         }\n\
         fun inspectBox(own boxed: Box<Token>?): Unit {\n\
             if (boxed != null) { observeBox(boxed) }\n\
         }\n\
         fun inspectRc(own owner: Rc<Int>?): Unit {\n\
             if (owner != null) {\n\
                 val retained = owner.share()\n\
                 val copied = owner.value\n\
                 if (copied != 41) { error(\"bad nullable Rc payload\") }\n\
             }\n\
         }\n\
         fun nullableEntry(): Unit {\n\
             val node: Node? = Node()\n\
             val observedNode = inspectNode(node)\n\
             val boxed: Box<Token>? = Box(Token(1))\n\
             val observedBox = inspectBox(boxed)\n\
             val owner: Rc<Int>? = Rc(41)\n\
             val observedRc = inspectRc(owner)\n\
             val absent: Rc<Int>? = null\n\
             val observedAbsent = inspectRc(absent)\n\
         }",
    )
    .expect("original source must pass strict Unit admission");
    analysis.assert_frontend_clean();
    let directory = TestDirectory::create();
    let object = directory.join("nullable-owners.o");
    let executable = directory.join("nullable-owners");
    analysis
        .emit(
            analysis.declaration("nullableEntry", SymbolKind::Function),
            &object,
        )
        .expect("nullable class, Box, and Rc source must emit an object");
    let linked = Command::new(crate::test_support::clang())
        .arg(&object)
        .arg("-o")
        .arg(&executable)
        .output()
        .expect("system clang must launch");
    assert!(linked.status.success(), "{linked:?}");
    let run = Command::new(&executable)
        .output()
        .expect("linked nullable owner executable must launch");
    assert!(run.status.success(), "{run:?}");
    assert!(run.stdout.is_empty(), "{run:?}");
    assert!(run.stderr.is_empty(), "{run:?}");
}

#[test]
fn nullable_when_class_box_and_rc_sources_link_run() {
    for (inner, constructor) in [
        ("Node", "Node()"),
        ("Box<Token>", "Box(Token(1))"),
        ("Rc<Int>", "Rc(41)"),
    ] {
        let consume = if inner == "Rc<Int>" {
            r#"val retained = node.share()
val checked = if (retained.value != 41) { error("lost shared payload") } else { 0 }
val printed = println("consume")
return"#
        } else {
            r#"println("consume")"#
        };
        let source = format!(
            r#"
class Node()
value class Token(val item: Int)
fun observe(node: {inner}): Unit {{
val printed = println("view")
return }}
fun consume(own node: {inner}): Unit {{ {consume} }}
fun outer(node: {inner}, own result: Int): Unit {{ error("transfer called outer") }}
fun earlyReturn(own subject: {inner}?): Unit =
    outer({constructor}, when (subject) {{ null -> 0; else -> return }})
fun earlyBreak(own subject: {inner}?): Unit {{
    loop {{ outer({constructor}, when (subject) {{ null -> 0; else -> break }}) }}
}}
fun earlyContinue(own subject: {inner}?): Unit {{
    var count = 0
    while (count < 1) {{
        count = count + 1
        val transferred = outer({constructor}, when (subject) {{ null -> 0; else -> continue }})
    }}
}}
fun make(): {inner}? {{ val printed = println("make")
val result: {inner}? = {constructor}
return result }}
fun inspect(own node: {inner}?): Unit {{
    when (node) {{ null -> {{ println("null") }}; else -> {{ observe(node) }} }}
    var count = 0
    while (count < 2) {{
        when (node) {{ null -> {{}}; else -> {{ observe(node) }} }}
        count = count + 1
    }}
    when (node) {{ null -> {{}}; else -> {{ consume(node) }} }}
}}
fun nullableEntry(): Unit {{
    val input: {inner}? = {constructor}
    val present = inspect(input)
    val absent = inspect(null)
    val returnSubject: {inner}? = {constructor}
    val returned = earlyReturn(returnSubject)
    val breakSubject: {inner}? = {constructor}
    val broken = earlyBreak(breakSubject)
    val continueSubject: {inner}? = {constructor}
    val continued = earlyContinue(continueSubject)
    when (make()) {{ null -> {{}}; else -> {{ println("temporary") }} }}
}}
"#
        );
        let analysis = UnitSource::analyze("nullable-when.ko", &source)
            .expect("original source must pass strict Unit admission");
        analysis.assert_frontend_clean();
        let directory = TestDirectory::create();
        let object = directory.join("nullable-when.o");
        let executable = directory.join("nullable-when");
        analysis
            .emit(
                analysis.declaration("nullableEntry", SymbolKind::Function),
                &object,
            )
            .unwrap_or_else(|error| panic!("{inner}: {error:?}"));
        let linked = Command::new(crate::test_support::clang())
            .arg(&object)
            .arg("-o")
            .arg(&executable)
            .output()
            .expect("system clang must launch");
        assert!(linked.status.success(), "{inner}: {linked:?}");
        let run = Command::new(&executable)
            .output()
            .expect("nullable when executable must launch");
        assert!(run.status.success(), "{inner}: {run:?}");
        assert_eq!(
            run.stdout, b"view\nview\nview\nconsume\nnull\nmake\ntemporary\n",
            "{inner}"
        );
        assert!(run.stderr.is_empty(), "{inner}: {run:?}");

        // 只改测试模块的 allocator 符号，记录 Koven 自身的分配与释放，隔离 libc I/O。
        let (program, entry) = analysis
            .lower_entry(analysis.declaration("nullableEntry", SymbolKind::Function))
            .expect("counted nullable program must verify");
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry)
            .expect("counted nullable LLVM must verify")
            .replace("@malloc(", "@counted_malloc(")
            .replace("@free(", "@counted_free(");
        // Rc runtime 的引用计数加减各只有一个静态站点；计数调用验证动态执行次数。
        let mut instrumented = String::new();
        let mut retain_sites = 0;
        let mut release_sites = 0;
        for line in llvm.lines() {
            instrumented.push_str(line);
            instrumented.push('\n');
            if line.contains(".next = add i64") {
                retain_sites += 1;
                instrumented.push_str("  call void @counted_retain()\n");
            } else if line.contains("%strong.next = sub i64") {
                release_sites += 1;
                instrumented.push_str("  call void @counted_release()\n");
            }
        }
        let shared = usize::from(inner == "Rc<Int>");
        assert_eq!((retain_sites, release_sites), (shared, shared));
        instrumented.push_str("declare void @counted_retain()\ndeclare void @counted_release()\n");
        let ir = directory.join("counted.ll");
        let counter = directory.join("counter.c");
        let counted = directory.join("counted");
        fs::write(&ir, instrumented).expect("write instrumented LLVM");
        fs::write(
            &counter,
            r#"
#include <stdlib.h>
#include <assert.h>
static void *live[16];
static int allocations, releases;
static int retains, shared_releases;
void counted_retain(void) { ++retains; }
void counted_release(void) { ++shared_releases; }
void *counted_malloc(size_t size) {
    assert(allocations < 16);
    void *value = malloc(size);
    assert(value);
    live[allocations++] = value;
    return value;
}
void counted_free(void *value) {
    int index = 0;
    while (index < allocations && live[index] != value) ++index;
    assert(index < allocations && value);
    live[index] = 0;
    ++releases;
    free(value);
}
__attribute__((destructor)) static void verify_counts(void) {
    /* input, three subjects, three Borrow temporaries, and make(): once each. */
    assert(allocations == 8);
    assert(releases == allocations);
    assert(retains == EXPECT_SHARED);
    assert(shared_releases == 9 * EXPECT_SHARED);
}
"#,
        )
        .expect("write allocator counter");
        let linked = Command::new(crate::test_support::ir_clang())
            .arg(&ir)
            .arg(&counter)
            .arg(format!("-DEXPECT_SHARED={shared}"))
            .arg("-o")
            .arg(&counted)
            .output()
            .expect("clang must build counted program");
        assert!(linked.status.success(), "{inner}: {linked:?}");
        let run = Command::new(&counted)
            .output()
            .expect("run counted program");
        assert!(run.status.success(), "{inner}: {run:?}");
        assert_eq!(
            run.stdout,
            b"view\nview\nview\nconsume\nnull\nmake\ntemporary\n"
        );
        assert!(run.stderr.is_empty(), "{inner}: {run:?}");
    }
}

#[test]
fn declarative_roots_emit_with_scalar_entry_while_runtime_globals_stay_unsupported() {
    let directory = TestDirectory::create();
    let declarative = UnitSource::analyze(
        "declarative.ko",
        "object Config { const val UNUSED = 42 }\n\
         const val UNUSED = 7\n\
         value class Pair<A, B>(val first: A, val second: B)\n\
         class Holder(val item: Int)\n\
         interface Marker\n\
         enum class Outcome<T, E> { Ok(item: T), Err(failure: E) }\n\
         fun bootstrap(): Unit {}",
    )
    .expect("original source must pass strict Unit admission");
    declarative.assert_frontend_clean();
    let object = directory.join("declarative.o");
    declarative
        .emit(
            declarative.declaration("bootstrap", SymbolKind::Function),
            &object,
        )
        .expect("pure type declarations must not block the scalar entry object");
    assert!(object.is_file());

    // Guide v0.46 (SPEC-0343): a top-level runtime value stops at Phase 2 with L0167 on
    // its keyword and never reaches native emission.
    let Err(rejection) =
        UnitSource::analyze("global-root.ko", "val state = 1\nfun bootstrap(): Unit {}")
    else {
        panic!("a top-level runtime value must not pass strict Unit admission");
    };
    let report = &rejection.report;
    assert_eq!(report.stages, [("parse", 0), ("names", 0), ("types", 1)]);
    let (stage, diagnostic) = &report.diagnostics[0];
    assert_eq!(*stage, "types");
    assert_eq!(diagnostic.code().to_string(), "L0167");
    let span = diagnostic.primary_span();
    assert_eq!((span.start(), span.end()), (0, 3));
}

#[test]
fn target_layout_failure_bridges_to_l0145_with_use_and_declaration_spans() {
    let source = "value class Huge(val item: Int)\nfun bootstrap(): Unit { Huge(1) }";
    let analysis = UnitSource::analyze("layout-failure.ko", source)
        .expect("original source must pass strict Unit admission");
    analysis.assert_frontend_clean();
    let source_id = analysis
        .declaration_span(analysis.declaration("bootstrap", SymbolKind::Function))
        .source_id();
    let declaration = analysis
        .sources()
        .span(source_id, 12, 16)
        .expect("declaration span must be valid");
    let use_start = source.rfind("Huge(1)").expect("constructor use must exist");
    let primary = analysis
        .sources()
        .span(source_id, use_start, use_start + 7)
        .expect("constructor span must be valid");
    let mut program = Program::default();
    let module_id = program.add_module("layout_bridge");
    let module = program.module_mut(module_id).expect("module must exist");
    let integer = module.intern_type(SsaTypeKind::Integer {
        bits: 64,
        signed: true,
    });
    let aggregate = module
        .add_aggregate_type("Huge", vec![integer])
        .expect("aggregate must be valid");
    module.set_type_origin(
        aggregate,
        TypeOrigin {
            primary,
            declaration,
        },
    );

    let error = map_backend_error(
        analysis.sources(),
        &program,
        LlvmAdapterError::InvalidLayout(TargetLayoutError {
            ty: aggregate,
            quantity: LayoutQuantity::Size,
            failure: LayoutFailure::ExceedsTarget {
                value: u128::MAX,
                maximum: u64::MAX.into(),
            },
        }),
    );

    assert_eq!(error.kind(), NativeObjectErrorKind::TargetLayout);
    assert_eq!(error.span(), Some(primary));
    let diagnostic = error.diagnostic().expect("L0145 diagnostic must exist");
    assert_eq!(diagnostic.code().to_string(), "L0145");
    assert_eq!(diagnostic.primary_span(), primary);
    assert!(diagnostic.details().iter().any(|detail| matches!(
        detail,
        DiagnosticDetail::Label(label) if label.span() == declaration
    )));
}

#[test]
fn comma_when_match_edge_cleanup_links_and_runs() {
    for (flag, expected) in [("true", 7), ("false", 8)] {
        let text = format!(
            "class Node {{}}\nfun probe(own node: Node): Boolean = false\nfun choose(flag: Boolean, own node: Node): Int = when {{ flag, probe(node) -> 7; else -> 8 }}\nfun main(): Unit {{ val result = choose({flag}, Node()); if (result != {expected}) {{ error(\"wrong branch\") }} }}"
        );
        let output = emit_link_and_run("comma-match.ko", &text, "main");
        assert_diagnostic!(output.status.success(), "{output:?}");
    }
}

#[test]
fn nominal_enum_box_source_emits_links_and_runs() {
    let analysis = UnitSource::analyze(
        "nominal-run.ko",
        "value class Wrapped(val item: Int)\n\
         class Holder(val item: Int)\n\
         class Resource {}\n\
         enum class Maybe<T> { Some(item: T), None }\n\
         enum class Owned<T> { Some(item: T), None }\n\
         fun bootstrap(): Unit {\n\
             val wrapped = Wrapped(11)\n\
             val (item) = wrapped\n\
             if (item != 11) { error(\"bad value destructuring\") }\n\
             val holder = Holder(12)\n\
             if (holder.item != 12) { error(\"bad class projection\") }\n\
             val maybe: Maybe<Int> = Maybe.Some(13)\n\
             val selected: Int = when (maybe) {\n\
                 is Maybe.Some<Int> -> maybe.item\n\
                 is Maybe.None<Int> -> 0\n\
             }\n\
             if (selected != 13) { error(\"bad enum tag\") }\n\
             val boxed = Box(Wrapped(14))\n\
             val owned: Owned<Resource> = Owned.Some(Resource())\n\
         }",
    )
    .expect("original source must pass strict Unit admission");
    analysis.assert_frontend_clean();
    let directory = TestDirectory::create();
    let object = directory.join("nominal.o");
    let executable = directory.join("nominal");
    analysis
        .emit(
            analysis.declaration("bootstrap", SymbolKind::Function),
            &object,
        )
        .expect("nominal source must emit an object");
    let linked = Command::new(crate::test_support::clang())
        .arg(&object)
        .arg("-o")
        .arg(&executable)
        .output()
        .expect("system clang must launch");
    assert!(linked.status.success(), "{linked:?}");
    let run = Command::new(&executable)
        .output()
        .expect("linked executable must launch");
    assert!(run.status.success(), "{run:?}");
}

#[test]
fn associated_constants_reach_native_scalar_char_and_string_operations() {
    let run = emit_link_and_run(
        "associated-constants.ko",
        r#"const val BASE = 40
        const val TEXT = "中" + "文"
        object Labels { const val COUNT = BASE + 2 }
        class Tokens { companion { const val LETTER: Char = '文' } }
        fun letter(): Char = Tokens.LETTER
        fun text(): String = TEXT
        fun output(): Unit {
            if (Labels.COUNT == 42 && letter() == Tokens.LETTER) { println(TEXT) }
            val joined = println(TEXT + TEXT)
            if (text() == TEXT) { println("equal") }
        }"#,
        "output",
    );
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, "中文\n中文中文\nequal\n".as_bytes());
    assert!(run.stderr.is_empty(), "{run:?}");
}

#[allow(unused_imports)]
pub(crate) use numeric_literal_tests::bitwise_tests;

#[path = "native_resource_deinit_tests.rs"]
mod resource_deinit_tests;

#[allow(unused_imports)]
pub(crate) use numeric_literal_tests::resource_exchange_tests;

#[allow(unused_imports)]
pub(crate) use numeric_literal_tests::field_resource_replace_tests;

#[cfg(feature = "d10-catalog-experiment")]
#[path = "native_d10_counter_tests.rs"]
mod d10_counter_tests;

#[test]
fn singleton_abandoned_string_arguments_release_in_source_reverse_order() {
    let source = r#"
fun make(label: String): String { println(label); return label.clone() }
fun suffix(): Int { println("suffix"); return 0 }
object Gate {
    fun inspect(first: String, second: String, stop: Int, last: Int): Unit { println("dispatch") }
}
fun exercise(flag: Boolean): Unit {
    loop {
        Gate.inspect(second = make("second"), first = make("first"),
                     stop = if (flag) break else return, last = suffix())
    }
    println("survived-break")
}
fun entry(): Unit { exercise(true); exercise(false) }
"#;
    let analysis = UnitSource::analyze("singleton-string-prefix.ko", source).unwrap();
    analysis.assert_frontend_clean();
    let (program, entry) = analysis
        .lower_entry(analysis.declaration("entry", SymbolKind::Function))
        .expect("the complete String operands and cleanup lower through Unit");
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let run = boxed_enum_tests::run_counted_allocations_in_order(&llvm, &[1, 0, 3, 2]);
    boxed_enum_tests::assert_success(&run, b"second\nfirst\nsurvived-break\nsecond\nfirst\n");
}

#[test]
fn singleton_abandoned_grouped_constant_cleans_up_its_materialized_string() {
    let source = r#"
const val TEXT = "payload"
object Gate { fun inspect(value: String, stop: Int): Unit { println(value) } }
fun main(): Unit {
    loop { Gate.inspect(((TEXT)), break) }
    println("done")
}
"#;
    let run = emit_link_and_run("singleton-grouped-string.ko", source, "main");
    boxed_enum_tests::assert_success(&run, b"done\n");
}

#[test]
fn singleton_abandoned_rc_arguments_release_only_the_callers_ownership() {
    let source = r#"
class Leaf(val label: String) { deinit() { println("destroy"); println(label) } }
object Gate {
    fun inspect(value: Rc<Leaf>, stop: Int): Unit { println("dispatch") }
    fun nullable(value: Rc<Leaf>?, stop: Int): Unit { println("nullable-dispatch") }
}
fun maybe(present: Boolean): Rc<Leaf>? {
    if (present) { return Rc(Leaf("drop-nullable")) }
    return null
}
fun returning(present: Boolean): Unit { Gate.nullable(maybe(present), return) }
fun entry(): Unit {
    loop { Gate.inspect(Rc(Leaf("drop-construction")), break) }
    val source = Rc(Leaf("drop-source"))
    var again = true
    while (again) {
        again = false
        Gate.inspect(source.share(), continue)
    }
    println("held")
    println(source.value.label)
    returning(true)
    returning(false)
    println("done")
}
"#;
    let llvm = boxed_enum_tests::lower_to_llvm("singleton-rc-prefix.ko", source);
    let run = boxed_enum_tests::run_counted_allocations(&llvm, 6);
    boxed_enum_tests::assert_success(
        &run,
        b"destroy\ndrop-construction\nheld\ndrop-source\ndestroy\ndrop-nullable\ndone\ndestroy\ndrop-source\n",
    );
}
